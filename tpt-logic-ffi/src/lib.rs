//! # tpt-logic-ffi
//!
//! A C-ABI (and WASM) export of the verification gate.
//!
//! ## Boundary rules
//!
//! * Parsed contracts and proofs live inside the library. Callers only ever
//!   hold **opaque `u64` handles**. A handle encodes a slot index and a
//!   generation, so a stale or double-freed handle is detected and refused
//!   instead of touching the wrong object.
//! * Errors are **explicit codes**. Functions return `0` (the invalid handle)
//!   on failure, and [`tpt_last_error`] gives the reason for the calling thread.
//! * The one pointer that crosses the boundary is the read-only input buffer
//!   of the parse functions. It is checked for null and used only for `len`
//!   bytes, and it is copied before the call returns. No pointer is returned.
//! * Handles are process-global and protected by a mutex. Handles are not
//!   shared across threads implicitly, but any thread may use a handle.
//!
//! ## ABI
//!
//! | function | returns |
//! |---|---|
//! | `tpt_logic_abi_version()` | ABI version (`1`) |
//! | `tpt_contract_parse_json(ptr, len)` | contract handle, or `0` |
//! | `tpt_contract_parse_natural(ptr, len)` | contract handle (ensures only), or `0` |
//! | `tpt_contract_free(h)` | `0` ok, `-1` invalid or already freed handle |
//! | `tpt_verify(contract)` | proof handle, or `0`; see `tpt_last_error` |
//! | `tpt_last_violation_index()` | index of the failing `ensures`, or `-1` |
//! | `tpt_proof_proven_count(p)` | number of proven ensures, or `-1` |
//! | `tpt_proof_steps(p)` | elimination steps, or `-1` |
//! | `tpt_proof_free(p)` | `0` ok, `-1` invalid handle |
//! | `tpt_last_error()` | one of the `TPT_ERR_*` codes |

#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

use std::cell::Cell;
use std::sync::Mutex;

use tpt_logic_ast::Contract;
use tpt_logic_solver::{verify_with, Config, ContractViolation, Proof};

/// ABI version. Increment on any incompatible change.
pub const TPT_LOGIC_ABI_VERSION: u32 = 1;

/// No error.
pub const TPT_ERR_OK: i32 = 0;
/// Input was not well-formed.
pub const TPT_ERR_SYNTAX: i32 = 1;
/// Input was well-formed but did not match the contract schema.
pub const TPT_ERR_SCHEMA: i32 = 2;
/// Input tried to bypass a structural bound.
pub const TPT_ERR_MALICIOUS: i32 = 3;
/// The contract was not proven. See [`tpt_last_violation_index`].
pub const TPT_ERR_VIOLATED: i32 = 4;
/// The solver hit a resource bound and did not decide.
pub const TPT_ERR_SOLVER_LIMIT: i32 = 5;
/// The contract is inconsistent for the solver.
pub const TPT_ERR_INVALID_CONTRACT: i32 = 6;
/// A handle is unknown, stale, or already freed.
pub const TPT_ERR_INVALID_HANDLE: i32 = 7;
/// A required input pointer was null.
pub const TPT_ERR_NULL_INPUT: i32 = 8;

/// Opaque handle value that never refers to an object.
const INVALID_HANDLE: u64 = 0;

struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// A generation-checked table of live objects.
struct Table<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

impl<T> Table<T> {
    const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }

    fn insert(&mut self, value: T) -> u64 {
        let index = match self.free.pop() {
            Some(i) => i,
            None => {
                self.slots.push(Slot {
                    generation: 1,
                    value: None,
                });
                (self.slots.len() - 1) as u32
            }
        };
        let slot = &mut self.slots[index as usize];
        slot.value = Some(value);
        encode(index, slot.generation)
    }

    fn get(&self, handle: u64) -> Option<&T> {
        let (index, generation) = decode(handle)?;
        let slot = self.slots.get(index as usize)?;
        if slot.generation == generation {
            slot.value.as_ref()
        } else {
            None
        }
    }

    fn remove(&mut self, handle: u64) -> bool {
        let Some((index, generation)) = decode(handle) else {
            return false;
        };
        let Some(slot) = self.slots.get_mut(index as usize) else {
            return false;
        };
        if slot.generation != generation || slot.value.is_none() {
            return false;
        }
        slot.value = None;
        // Bump the generation so that stale copies of the handle no longer match.
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.free.push(index);
        true
    }
}

/// Packs `(index, generation)` into a handle. Index 0 with generation 0 is
/// never produced because generations start at 1.
fn encode(index: u32, generation: u32) -> u64 {
    ((generation as u64) << 32) | index as u64
}

fn decode(handle: u64) -> Option<(u32, u32)> {
    if handle == INVALID_HANDLE {
        return None;
    }
    let generation = (handle >> 32) as u32;
    if generation == 0 {
        return None;
    }
    Some((handle as u32, generation))
}

static CONTRACTS: Mutex<Table<Contract>> = Mutex::new(Table::new());
static PROOFS: Mutex<Table<Proof>> = Mutex::new(Table::new());

thread_local! {
    static LAST_ERROR: Cell<i32> = const { Cell::new(TPT_ERR_OK) };
    static LAST_VIOLATION: Cell<i64> = const { Cell::new(-1) };
}

fn set_error(code: i32) {
    LAST_ERROR.with(|c| c.set(code));
}

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    // A panic while holding the lock cannot leave the table in an unusable state,
    // so recover the guard rather than propagating poison across the boundary.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Copies caller bytes into an owned string. Returns `None` for a null pointer.
///
/// # Safety
///
/// If `ptr` is non-null it must be valid for reads of `len` bytes for the
/// duration of this call.
unsafe fn read_input<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees `ptr` is valid for `len` bytes, per this function's contract.
    Some(unsafe { std::slice::from_raw_parts(ptr, len) })
}

fn parse_error_code(e: &tpt_logic_parser::ParseError) -> i32 {
    use tpt_logic_parser::ParseError;
    match e {
        ParseError::Syntax { .. } => TPT_ERR_SYNTAX,
        ParseError::Schema { .. } => TPT_ERR_SCHEMA,
        ParseError::MaliciousPayload { .. } => TPT_ERR_MALICIOUS,
    }
}

fn store_contract(result: Result<Contract, tpt_logic_parser::ParseError>) -> u64 {
    match result {
        Ok(contract) => {
            set_error(TPT_ERR_OK);
            lock(&CONTRACTS).insert(contract)
        }
        Err(e) => {
            set_error(parse_error_code(&e));
            INVALID_HANDLE
        }
    }
}

/// Reserves a zeroed input buffer of `len` bytes in this module's memory and
/// returns its address, or null if `len` is zero or allocation fails. Hosts
/// without shared memory access (WASM) write the input here, call a parse
/// function, then release it with [`tpt_input_release`].
#[no_mangle]
pub extern "C" fn tpt_input_reserve(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let mut buf = vec![0u8; len].into_boxed_slice();
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Releases a buffer returned by [`tpt_input_reserve`]. Passing any other
/// pointer or length is undefined behaviour, as with `free`.
///
/// # Safety
///
/// `ptr` and `len` must be exactly the values returned by one earlier call to
/// [`tpt_input_reserve`], and the buffer must not have been released already.
#[no_mangle]
pub unsafe extern "C" fn tpt_input_release(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    // SAFETY: per this function's contract, ptr/len came from tpt_input_reserve,
    // i.e. from a boxed slice of exactly `len` bytes that has not been freed.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
}

/// ABI version of this library.
#[no_mangle]
pub extern "C" fn tpt_logic_abi_version() -> u32 {
    TPT_LOGIC_ABI_VERSION
}

/// Parses a JSON contract from `len` bytes at `ptr`. Returns a contract handle or `0`.
///
/// # Safety
///
/// `ptr` must be valid for reads of `len` bytes, or null (which is reported as `TPT_ERR_NULL_INPUT`).
#[no_mangle]
pub unsafe extern "C" fn tpt_contract_parse_json(ptr: *const u8, len: usize) -> u64 {
    // SAFETY: forwarded to the caller's contract on this function.
    let Some(bytes) = (unsafe { read_input(ptr, len) }) else {
        set_error(TPT_ERR_NULL_INPUT);
        return INVALID_HANDLE;
    };
    match std::str::from_utf8(bytes) {
        Ok(text) => store_contract(tpt_logic_parser::parse_contract(text)),
        Err(_) => {
            set_error(TPT_ERR_SYNTAX);
            INVALID_HANDLE
        }
    }
}

/// Parses natural-language bounds from `len` bytes at `ptr`. Returns a contract handle
/// whose `ensures` are the parsed clauses, or `0`.
///
/// # Safety
///
/// `ptr` must be valid for reads of `len` bytes, or null.
#[no_mangle]
pub unsafe extern "C" fn tpt_contract_parse_natural(ptr: *const u8, len: usize) -> u64 {
    // SAFETY: forwarded to the caller's contract on this function.
    let Some(bytes) = (unsafe { read_input(ptr, len) }) else {
        set_error(TPT_ERR_NULL_INPUT);
        return INVALID_HANDLE;
    };
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t,
        Err(_) => {
            set_error(TPT_ERR_SYNTAX);
            return INVALID_HANDLE;
        }
    };
    store_contract(
        tpt_logic_parser::parse_natural(text).map(|ensures| Contract {
            requires: Vec::new(),
            ensures,
        }),
    )
}

/// Frees a contract handle. Returns `0` on success, `-1` if the handle is invalid or already freed.
#[no_mangle]
pub extern "C" fn tpt_contract_free(handle: u64) -> i32 {
    if lock(&CONTRACTS).remove(handle) {
        set_error(TPT_ERR_OK);
        0
    } else {
        set_error(TPT_ERR_INVALID_HANDLE);
        -1
    }
}

/// Verifies a contract handle with default solver bounds. Returns a proof handle, or `0`.
/// On `0`, [`tpt_last_error`] gives the reason, and for `TPT_ERR_VIOLATED`
/// [`tpt_last_violation_index`] gives the failing constraint.
#[no_mangle]
pub extern "C" fn tpt_verify(contract: u64) -> u64 {
    LAST_VIOLATION.with(|c| c.set(-1));
    let result = {
        let table = lock(&CONTRACTS);
        match table.get(contract) {
            None => {
                set_error(TPT_ERR_INVALID_HANDLE);
                return INVALID_HANDLE;
            }
            Some(c) => verify_with(c, &Config::default()),
        }
    };
    match result {
        Ok(proof) => {
            set_error(TPT_ERR_OK);
            lock(&PROOFS).insert(proof)
        }
        Err(ContractViolation::Violated { index, .. }) => {
            LAST_VIOLATION.with(|c| c.set(index as i64));
            set_error(TPT_ERR_VIOLATED);
            INVALID_HANDLE
        }
        Err(ContractViolation::SolverLimitExceeded { .. }) => {
            set_error(TPT_ERR_SOLVER_LIMIT);
            INVALID_HANDLE
        }
        // `verify_with` never produces this; it is reported as a refusal for completeness.
        Err(ContractViolation::CertificateUnavailable { .. }) => {
            set_error(TPT_ERR_SOLVER_LIMIT);
            INVALID_HANDLE
        }
        Err(ContractViolation::InvalidContract { .. }) => {
            set_error(TPT_ERR_INVALID_CONTRACT);
            INVALID_HANDLE
        }
    }
}

/// Index in `ensures` of the constraint that failed in the last `tpt_verify` call on this thread, or `-1`.
#[no_mangle]
pub extern "C" fn tpt_last_violation_index() -> i64 {
    LAST_VIOLATION.with(|c| c.get())
}

/// Number of ensures constraints proven by a proof handle, or `-1` if invalid.
#[no_mangle]
pub extern "C" fn tpt_proof_proven_count(proof: u64) -> i64 {
    match lock(&PROOFS).get(proof) {
        Some(p) => p.proven.len() as i64,
        None => -1,
    }
}

/// Elimination steps recorded in a proof handle, or `-1` if invalid.
#[no_mangle]
pub extern "C" fn tpt_proof_steps(proof: u64) -> i64 {
    match lock(&PROOFS).get(proof) {
        Some(p) => p.steps as i64,
        None => -1,
    }
}

/// Frees a proof handle. Returns `0` on success, `-1` if invalid or already freed.
#[no_mangle]
pub extern "C" fn tpt_proof_free(proof: u64) -> i32 {
    if lock(&PROOFS).remove(proof) {
        0
    } else {
        set_error(TPT_ERR_INVALID_HANDLE);
        -1
    }
}

/// Error code of the last failed call on this thread (one of the `TPT_ERR_*` values).
#[no_mangle]
pub extern "C" fn tpt_last_error() -> i32 {
    LAST_ERROR.with(|c| c.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> u64 {
        unsafe { tpt_contract_parse_json(src.as_ptr(), src.len()) }
    }

    #[test]
    fn handles_round_trip_and_detect_double_free() {
        let h = parse("{}");
        assert_ne!(h, INVALID_HANDLE);
        assert_eq!(tpt_contract_free(h), 0);
        assert_eq!(tpt_contract_free(h), -1, "double free must be refused");
        assert_eq!(tpt_last_error(), TPT_ERR_INVALID_HANDLE);
        assert_eq!(
            tpt_verify(h),
            INVALID_HANDLE,
            "use after free must be refused"
        );
    }

    #[test]
    fn stale_handle_does_not_alias_a_reused_slot() {
        let old = parse("{}");
        tpt_contract_free(old);
        let new = parse("{}");
        assert_ne!(old, new);
        assert_eq!(tpt_contract_free(old), -1);
        assert_eq!(tpt_contract_free(new), 0);
    }

    #[test]
    fn invalid_handles_are_refused() {
        assert_eq!(tpt_contract_free(0), -1);
        assert_eq!(tpt_contract_free(u64::MAX), -1);
        assert_eq!(tpt_proof_proven_count(0), -1);
        assert_eq!(tpt_proof_free(12345), -1);
    }

    #[test]
    fn null_and_malformed_input_return_codes() {
        let h = unsafe { tpt_contract_parse_json(std::ptr::null(), 0) };
        assert_eq!(h, INVALID_HANDLE);
        assert_eq!(tpt_last_error(), TPT_ERR_NULL_INPUT);
        let h = parse("{\"ensures\": [");
        assert_eq!(h, INVALID_HANDLE);
        assert_eq!(tpt_last_error(), TPT_ERR_SYNTAX);
        let h = parse("{\"ensures\": [], \"ensures\": []}");
        assert_eq!(h, INVALID_HANDLE);
        assert_eq!(tpt_last_error(), TPT_ERR_MALICIOUS);
    }

    #[test]
    fn verify_reports_the_failing_constraint() {
        let src = r#"{"requires":[{"terms":[{"coeff":"1","var":"c"}],"constant":"-0.94","op":"=="}],
                      "ensures":[{"label":"C1","terms":[{"coeff":"1","var":"c"}],"constant":"-0.95","op":">="}]}"#;
        let h = parse(src);
        assert_ne!(h, INVALID_HANDLE);
        assert_eq!(tpt_verify(h), INVALID_HANDLE);
        assert_eq!(tpt_last_error(), TPT_ERR_VIOLATED);
        assert_eq!(tpt_last_violation_index(), 0);
        tpt_contract_free(h);
    }

    #[test]
    fn reserved_input_buffers_round_trip() {
        let src = b"{}";
        let ptr = tpt_input_reserve(src.len());
        assert!(!ptr.is_null());
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), ptr, src.len());
            let h = tpt_contract_parse_json(ptr, src.len());
            assert_ne!(h, INVALID_HANDLE);
            assert_eq!(tpt_contract_free(h), 0);
            tpt_input_release(ptr, src.len());
        }
        assert!(tpt_input_reserve(0).is_null());
    }

    #[test]
    fn verify_proves_and_proof_handles_work() {
        let src = r#"{"requires":[{"terms":[{"coeff":"1","var":"c"}],"constant":"-0.96","op":"=="}],
                      "ensures":[{"terms":[{"coeff":"1","var":"c"}],"constant":"-0.95","op":">="}]}"#;
        let h = parse(src);
        let p = tpt_verify(h);
        assert_ne!(p, INVALID_HANDLE);
        assert_eq!(tpt_proof_proven_count(p), 1);
        assert!(tpt_proof_steps(p) >= 0);
        assert_eq!(tpt_proof_free(p), 0);
        assert_eq!(tpt_proof_free(p), -1);
        tpt_contract_free(h);
    }
}
