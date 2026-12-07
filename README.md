# tpt-logic

A zero-dependency neuro-symbolic verification engine. It turns probabilistic
ML outputs into exact QF_LRA constraints and proves, with a self-contained
Fourier-Motzkin solver, whether those outputs satisfy a domain contract. If the
proof fails, the action is dropped.

Maintained by TPT Solutions. Licensed under MIT OR Apache-2.0.

## Crates

| Crate | Purpose | Dependencies |
|---|---|---|
| `tpt-logic-ast` | Variables, exact linear expressions, constraints, contracts, and the in-house bigint/rational arithmetic (`num`). `no_std`. | none |
| `tpt-logic-parser` | Zero-copy JSON contract parser and rule-based natural-language parser, with hard structural limits. | `ast` |
| `tpt-logic-solver` | Exact Fourier-Motzkin elimination. Returns `Result<Proof, ContractViolation>`. `no_std`. | `ast` |
| `tpt-logic-bridge` | Maps ML output (confidence intervals, categorical values) to constraints and loads `.contract` files. | `ast`, `parser`, `solver` |
| `tpt-logic-ffi` | C-ABI and WASM exports using opaque handles and explicit error codes. | `ast`, `parser`, `solver` |

## Example

```rust
use tpt_logic_parser::parse_contract;
use tpt_logic_solver::{verify, ContractViolation};

let contract = parse_contract(r#"{
  "requires": [ { "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
                  "constant": "-0.94", "op": "==" } ],
  "ensures":  [ { "label": "C1",
                  "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
                  "constant": "-0.95", "op": ">=" } ]
}"#).unwrap();

match verify(&contract) {
    Ok(proof) => println!("accepted: {} constraints proven", proof.proven.len()),
    Err(ContractViolation::Violated { label, .. }) => println!("blocked: {label}"),
    Err(other) => println!("refused: {other}"),
}
```

The contract format is documented in the `tpt-logic-parser` crate docs. The
healthcare example is in [`contracts/healthcare_nz_data_sovereignty.contract`](contracts/healthcare_nz_data_sovereignty.contract).

## Command line

The `tpt-logic` binary is built from `tpt-logic-bridge`:

```sh
tpt-logic check contracts/healthcare_nz_data_sovereignty.contract \
    --require "diagnosis_confidence >= 0.96" --require "data_origin == 1"
tpt-logic check --nl "diagnosis_confidence >= 0.95" --require "diagnosis_confidence == 0.94"
tpt-logic check <file.contract> --json
tpt-logic to-json "diagnosis_confidence >= 0.95; data_origin == 1" > check.contract
```

* `check <file>` verifies the file's `ensures` under its `requires`, plus any
  `--require` clauses. `check --nl` treats the clauses as the `ensures`.
* `--require` and `--nl` take natural-language clauses. A variable takes the domain
  the file declares for it.
* Exit codes: `0` proven, `1` violated (a witness is printed), `2` refused (solver
  limit, invalid contract, parse error, or bad usage).

## Editor support

[`schemas/contract.schema.json`](schemas/contract.schema.json) is the JSON Schema
for `.contract` files. In VS Code, associate it with the `*.contract` extension in
`settings.json`:

```json
"json.schemas": [
  { "fileMatch": ["*.contract"], "url": "./schemas/contract.schema.json" }
]
```

A `.contract` file can also set `"$schema"` to the schema path. The parser ignores that key.

## Guarantees

* **No floating point** in the AST and solver. All coefficients are exact decimals.
* **No false proofs.** The solver answers `Proof`, `Violated`, `SolverLimitExceeded`
  or `InvalidContract`. It never answers "maybe". Property tests check this against
  concrete witness points.
* **Deterministic.** Given the same contract, the solver makes the same steps and
  `Proof::to_bytes()` produces the same bytes.
* **Bounded.** Parsing has hard limits on size, depth, and term count. Solving has
  constraint-count and step limits.
* **Supply chain.** `cargo deny check` enforces the licence policy in `deny.toml`.
  Apache-2.0-only, GPL, and AGPL crates fail the build.

## Limits of this version

* Integer and Boolean variables are decided exactly by branch-and-bound, bounded by
  a depth limit and the step budget. Certificates do not cover refutations that needed
  branching.
* A violation names the failing constraint and carries a witness: exact values for
  every variable that satisfy the `requires` and break the `ensures`. The witness is
  checked against the original inequalities before it is returned.
* The tpt-uir, tpt-ml-proven and tpt-gpu integrations are not in this repository.
  The bridge takes mock ML outputs (`MlOutput`).

## Build and test

```sh
cargo test --workspace
cargo deny check
cargo build -p tpt-logic-ast -p tpt-logic-solver --target thumbv7em-none-eabihf   # no_std
cargo build -p tpt-logic-ffi --release                                             # C ABI
cargo build -p tpt-logic-ffi --release --target wasm32-unknown-unknown             # WASM
node tpt-logic-ffi/js/smoke.mjs                                                    # WASM smoke test
```

The C header is `tpt-logic-ffi/include/tpt_logic.h`. It is generated with
`cbindgen --config tpt-logic-ffi/cbindgen.toml --crate tpt-logic-ffi --output tpt-logic-ffi/include/tpt_logic.h`.
The Go cgo binding is in `tpt-logic-ffi/go`. On Windows with MSYS2 MinGW, build the
GNU staticlib and link it statically (run from the repository root, then the Go directory):

```sh
cargo build -p tpt-logic-ffi --release --target x86_64-pc-windows-gnu
cd tpt-logic-ffi/go
PATH="/c/msys64/mingw64/bin:$PATH" CGO_ENABLED=1 CC=gcc \
  CGO_LDFLAGS="-L../../target/x86_64-pc-windows-gnu/release -Wl,-Bstatic -ltpt_logic_ffi -Wl,-Bdynamic -lws2_32 -luserenv -lbcrypt -ladvapi32 -lsynchronization -lntdll" \
  go test ./...
```

Minimum supported Rust version: 1.88.

## Documents

* [spec.txt](spec.txt): design specification.
* [todo.md](todo.md): task checklist and resolved open decisions.
