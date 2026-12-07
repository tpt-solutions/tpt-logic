# tpt-logic-ffi

C-ABI and WebAssembly exports of the `tpt-logic` verification gate. Callers parse
a contract, verify it, and read the result through **opaque `u64` handles** and
**explicit error codes**. No Rust types or raw pointers cross the boundary,
except one read-only input buffer per parse call.

It is built as `rlib`, `cdylib` and `staticlib`, so it can be linked from C, Go
(via cgo), JavaScript (via WebAssembly), or any language with a C FFI.

## Boundary rules

- **Opaque handles.** A handle encodes a slot index and a generation. A stale or
  double-freed handle is detected and refused, not used on the wrong object.
- **Explicit errors.** Functions return `0` (the invalid handle) on failure.
  `tpt_last_error()` gives the reason for the calling thread.
- **One input pointer.** The parse functions take a `(ptr, len)` buffer. It is
  null-checked, read for `len` bytes, and copied before the call returns. No
  pointer is ever returned.
- **Thread safety.** Handles live in a process-global table protected by a mutex.
  Any thread may use a handle.

## Build

```sh
cargo build -p tpt-logic-ffi --release                             # native: cdylib + staticlib
cargo build -p tpt-logic-ffi --release --target wasm32-unknown-unknown   # WASM
```

The C header is `include/tpt_logic.h`. It is generated with cbindgen from
`cbindgen.toml`:

```sh
cbindgen --config tpt-logic-ffi/cbindgen.toml --crate tpt-logic-ffi \
         --output tpt-logic-ffi/include/tpt_logic.h
```

Minimum supported Rust version: **1.88**.

## C ABI

ABI version: **1**.

| Function | Returns |
|---|---|
| `tpt_logic_abi_version()` | ABI version (`1`). |
| `tpt_contract_parse_json(ptr, len)` | Contract handle, or `0`. |
| `tpt_contract_parse_natural(ptr, len)` | Contract handle with `ensures` only, or `0`. |
| `tpt_contract_free(h)` | `0` ok, `-1` invalid or already-freed handle. |
| `tpt_verify(contract)` | Proof handle, or `0`. See `tpt_last_error`. |
| `tpt_last_violation_index()` | Index of the failing `ensures`, or `-1`. |
| `tpt_proof_proven_count(p)` | Number of proven `ensures`, or `-1`. |
| `tpt_proof_steps(p)` | Elimination steps, or `-1`. |
| `tpt_proof_free(p)` | `0` ok, `-1` invalid handle. |
| `tpt_last_error()` | One of the `TPT_ERR_*` codes. |
| `tpt_input_reserve(len)` / `tpt_input_release(ptr, len)` | Allocate and free a buffer in module memory, for WASM hosts that must write input there. |

### Error codes

| Constant | Value | Meaning |
|---|---|---|
| `TPT_ERR_OK` | 0 | Success. |
| `TPT_ERR_SYNTAX` | 1 | Input is not well-formed JSON or natural language. |
| `TPT_ERR_SCHEMA` | 2 | Input is well-formed but not a valid contract. |
| `TPT_ERR_MALICIOUS` | 3 | A structural limit was exceeded, or the input looks adversarial. |
| `TPT_ERR_VIOLATED` | 4 | A contract `ensures` is not proven. Use `tpt_last_violation_index`. |
| `TPT_ERR_SOLVER_LIMIT` | 5 | A solver bound was hit. The solver did not decide. |
| `TPT_ERR_INVALID_CONTRACT` | 6 | The contract is inconsistent for the solver. |
| `TPT_ERR_INVALID_HANDLE` | 7 | Handle is invalid or already freed. |
| `TPT_ERR_NULL_INPUT` | 8 | A null input pointer was passed. |

### C example

```c
#include "tpt_logic.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    const char *src =
        "{ \"requires\": [ { \"terms\": [ { \"coeff\": \"1\", \"var\": \"x\" } ],"
        "                    \"constant\": \"-0.94\", \"op\": \"==\" } ],"
        "  \"ensures\":  [ { \"label\": \"C1\","
        "                    \"terms\": [ { \"coeff\": \"1\", \"var\": \"x\" } ],"
        "                    \"constant\": \"-0.95\", \"op\": \">=\" } ] }";

    uint64_t c = tpt_contract_parse_json((const uint8_t *)src, strlen(src));
    if (c == 0) {
        fprintf(stderr, "parse failed: %d\n", tpt_last_error());
        return 1;
    }

    uint64_t p = tpt_verify(c);
    if (p == 0) {
        if (tpt_last_error() == TPT_ERR_VIOLATED) {
            printf("blocked: ensures[%lld] not proven\n",
                   (long long)tpt_last_violation_index());
        }
    } else {
        printf("accepted: %lld proven\n", (long long)tpt_proof_proven_count(p));
        tpt_proof_free(p);
    }

    tpt_contract_free(c);
    return 0;
}
```

## JavaScript / WebAssembly

The wrapper in `js/tpt_logic.mjs` (with types in `js/tpt_logic.d.ts`) loads the
WASM module and exposes a typed interface:

```js
import { readFileSync } from "node:fs";
import { TptLogic } from "./tpt_logic.mjs";

const wasm = readFileSync("target/wasm32-unknown-unknown/release/tpt_logic_ffi.wasm");
const gate = await TptLogic.load(wasm);

const contract = gate.parseContract(`{
  "requires": [],
  "ensures": [ { "label": "C1",
    "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
    "constant": "-0.95", "op": ">=" } ]
}`);

const result = gate.verify(contract);
if (result.ok) {
  console.log(`accepted: ${result.provenCount} proven`);
  gate.freeProof(result.proof);
} else {
  console.log(`blocked at ensures[${result.violatedIndex}]`);
}
gate.freeContract(contract);
```

`js/smoke.mjs` runs an end-to-end check under Node 22. It is run in CI.

## Go (cgo)

The Go binding in `go/` wraps the same functions:

```go
c, err := tptlogic.ParseJSON(src)
if err != nil { /* syntax, schema or malicious payload */ }
defer c.Free()

p, err := tptlogic.Verify(c)
if err != nil {
    var v *tptlogic.Violation
    if errors.As(err, &v) { /* blocked: fall back to a human */ }
    return err
}
defer p.Free()
fmt.Println("proven:", p.ProvenCount())
```

The Go tests are in `go/tptlogic_test.go`. They need cgo and a C compiler, so
they run in the CI job `go-cgo`.

## Testing

- Rust unit tests cover handle creation, use, free, and double free.
- `js/smoke.mjs` covers the WASM path.
- `go/tptlogic_test.go` covers the cgo path.

## Relationship to the other crates

```
tpt-logic-ast ◄── tpt-logic-parser ◄── tpt-logic-ffi ──► tpt-logic-solver
```

This crate re-exposes parsing and verification only. It does not expose the
bridge's `gate` function, so model outputs are not yet part of the ABI.

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [MIT](../LICENSE-MIT) or [Apache-2.0](../LICENSE-APACHE)
at your option.
