"""Python binding for the tpt-logic C ABI, using ctypes.

It wraps the exported functions of the `tpt-logic-ffi` cdylib. No compiled
extension is needed beyond that library.

    from tpt_logic import Contract, ContractViolation

    with Contract.from_natural("diagnosis_confidence >= 0.95") as c:
        try:
            proof = c.verify()
        except ContractViolation as v:
            print("blocked at ensures", v.index)

The C ABI reports a violation's index but not its witness or explanation.
Those are available from the Rust API and the `tpt-logic` CLI.

Library lookup: the `TPT_LOGIC_LIB` environment variable if set, otherwise the
release build under the repository's `target/` directory.
"""

from __future__ import annotations

import ctypes
import os
import sys
from dataclasses import dataclass
from pathlib import Path

ABI_VERSION = 1

# Values from tpt-logic-ffi (TPT_ERR_*).
ERR_OK = 0
ERR_SYNTAX = 1
ERR_SCHEMA = 2
ERR_MALICIOUS = 3
ERR_VIOLATED = 4
ERR_SOLVER_LIMIT = 5
ERR_INVALID_CONTRACT = 6
ERR_INVALID_HANDLE = 7
ERR_NULL_INPUT = 8

_ERROR_NAMES = {
    ERR_OK: "ok",
    ERR_SYNTAX: "syntax error",
    ERR_SCHEMA: "schema error",
    ERR_MALICIOUS: "malicious payload",
    ERR_VIOLATED: "contract violated",
    ERR_SOLVER_LIMIT: "solver limit exceeded",
    ERR_INVALID_CONTRACT: "invalid contract",
    ERR_INVALID_HANDLE: "invalid handle",
    ERR_NULL_INPUT: "null input",
}


class TptLogicError(Exception):
    """A call failed. `code` is one of the `ERR_*` values."""

    def __init__(self, code: int, detail: str = ""):
        self.code = code
        name = _ERROR_NAMES.get(code, f"error {code}")
        super().__init__(f"{name}{': ' + detail if detail else ''}")


class ContractViolation(TptLogicError):
    """An `ensures` constraint is not entailed. `index` is its position."""

    def __init__(self, index: int):
        self.index = index
        super().__init__(ERR_VIOLATED, f"ensures[{index}] is not entailed")


@dataclass(frozen=True)
class Proof:
    """A successful verification."""

    proven: int
    """Number of `ensures` constraints proven."""
    steps: int
    """Elimination and branch steps performed."""


def _library_path() -> Path:
    override = os.environ.get("TPT_LOGIC_LIB")
    if override:
        return Path(override)
    if sys.platform == "win32":
        name = "tpt_logic_ffi.dll"
    elif sys.platform == "darwin":
        name = "libtpt_logic_ffi.dylib"
    else:
        name = "libtpt_logic_ffi.so"
    repo = Path(__file__).resolve().parents[2]
    for directory in ("release", "debug"):
        candidate = repo / "target" / directory / name
        if candidate.exists():
            return candidate
    raise OSError(
        f"{name} not found; run `cargo build -p tpt-logic-ffi --release` "
        "or set TPT_LOGIC_LIB"
    )


def _load() -> ctypes.CDLL:
    lib = ctypes.CDLL(str(_library_path()))
    lib.tpt_logic_abi_version.restype = ctypes.c_uint32
    lib.tpt_contract_parse_json.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
    lib.tpt_contract_parse_json.restype = ctypes.c_uint64
    lib.tpt_contract_parse_natural.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
    lib.tpt_contract_parse_natural.restype = ctypes.c_uint64
    lib.tpt_contract_free.argtypes = [ctypes.c_uint64]
    lib.tpt_contract_free.restype = ctypes.c_int32
    lib.tpt_verify.argtypes = [ctypes.c_uint64]
    lib.tpt_verify.restype = ctypes.c_uint64
    lib.tpt_last_violation_index.restype = ctypes.c_int64
    lib.tpt_proof_proven_count.argtypes = [ctypes.c_uint64]
    lib.tpt_proof_proven_count.restype = ctypes.c_int64
    lib.tpt_proof_steps.argtypes = [ctypes.c_uint64]
    lib.tpt_proof_steps.restype = ctypes.c_int64
    lib.tpt_proof_free.argtypes = [ctypes.c_uint64]
    lib.tpt_proof_free.restype = ctypes.c_int32
    lib.tpt_last_error.restype = ctypes.c_int32

    found = lib.tpt_logic_abi_version()
    if found != ABI_VERSION:
        raise OSError(f"tpt-logic ABI version {found} is not supported (expected {ABI_VERSION})")
    return lib


_lib = None


def _get_lib() -> ctypes.CDLL:
    global _lib
    if _lib is None:
        _lib = _load()
    return _lib


def abi_version() -> int:
    """The C ABI version of the loaded library."""
    return _get_lib().tpt_logic_abi_version()


class Contract:
    """A parsed contract. Use as a context manager, or call `close()`."""

    def __init__(self, handle: int):
        self._handle = handle

    @classmethod
    def from_json(cls, text: str) -> "Contract":
        """Parses a `.contract` JSON document."""
        data = text.encode("utf-8")
        handle = _get_lib().tpt_contract_parse_json(data, len(data))
        return cls._checked(handle)

    @classmethod
    def from_natural(cls, text: str) -> "Contract":
        """Parses natural-language clauses. They become the `ensures`."""
        data = text.encode("utf-8")
        handle = _get_lib().tpt_contract_parse_natural(data, len(data))
        return cls._checked(handle)

    @classmethod
    def _checked(cls, handle: int) -> "Contract":
        if handle == 0:
            raise TptLogicError(_get_lib().tpt_last_error())
        return cls(handle)

    def verify(self) -> Proof:
        """Verifies the contract. Raises `ContractViolation` if an `ensures` fails."""
        lib = _get_lib()
        if self._handle == 0:
            raise TptLogicError(ERR_INVALID_HANDLE, "contract is closed")
        proof = lib.tpt_verify(self._handle)
        if proof == 0:
            code = lib.tpt_last_error()
            if code == ERR_VIOLATED:
                raise ContractViolation(lib.tpt_last_violation_index())
            raise TptLogicError(code)
        try:
            return Proof(
                proven=lib.tpt_proof_proven_count(proof),
                steps=lib.tpt_proof_steps(proof),
            )
        finally:
            lib.tpt_proof_free(proof)

    def close(self) -> None:
        """Frees the native contract. Safe to call more than once."""
        if self._handle:
            _get_lib().tpt_contract_free(self._handle)
            self._handle = 0

    def __enter__(self) -> "Contract":
        return self

    def __exit__(self, *exc) -> None:
        self.close()

    def __del__(self) -> None:
        try:
            self.close()
        except Exception:  # interpreter shutdown: the library may already be gone
            pass
