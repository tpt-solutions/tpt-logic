# Changelog

All notable changes to `tpt-logic-ffi` are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
this crate uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html). The
C ABI has its own version, reported by `tpt_logic_abi_version()`. A change to that
ABI is a breaking change even if the crate version does not change.

## [Unreleased]

Initial version. Not yet tagged; the `v0.1.0` tag is a maintainer decision.

ABI version: **1**.

### Added

- C ABI with opaque `u64` handles for contracts and proofs. Each handle carries a
  slot index and a generation, so stale and double-freed handles are refused.
- Functions: `tpt_logic_abi_version`, `tpt_contract_parse_json`,
  `tpt_contract_parse_natural`, `tpt_contract_free`, `tpt_verify`,
  `tpt_last_violation_index`, `tpt_proof_proven_count`, `tpt_proof_steps`,
  `tpt_proof_free` and `tpt_last_error`.
- `TPT_ERR_*` error codes, from `TPT_ERR_OK` to `TPT_ERR_NULL_INPUT`.
- `tpt_input_reserve` and `tpt_input_release`, so WASM hosts can write input into
  module memory.
- Generated C header `include/tpt_logic.h`, and `cbindgen.toml` to regenerate it.
- WebAssembly build for `wasm32-unknown-unknown`, with a typed JavaScript wrapper
  (`js/tpt_logic.mjs`, `js/tpt_logic.d.ts`) and a Node 22 smoke test.
- Go cgo binding (`go/`) with `ParseJSON`, `Verify`, `Free`, and typed `Error`
  and `Violation` values.
- Memory-safety tests at the boundary: create, use, free, and double free.

### Security

- No raw pointers are returned. The one input pointer is null-checked, read for
  `len` bytes only, and copied before the call returns.

### Known limits

- The Go binding is written and its tests are in place, but they have not been
  run on a machine with a C compiler. They run in the `go-cgo` CI job.
- The ABI does not yet expose the bridge's `gate` function, so model outputs are
  not part of the boundary.
