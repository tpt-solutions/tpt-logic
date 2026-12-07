# tpt-logic v0.1.0 — Task Checklist

Source: spec.txt (v0.1.0). Maintainer: TPT Solutions.
License: dual MIT OR Apache-2.0 (LICENSE-MIT + LICENSE-APACHE).
Dependency rule: no Apache-2.0-only dependencies. Dual MIT OR Apache-2.0 dependencies are allowed (MIT arm). GPL/AGPL banned.
Core crates (ast, solver): zero normal dependencies. Dev-dependencies (e.g. proptest) allowed.
Scope: all five crates, all domains (Real, Integer, Boolean), JSON + natural-language parsing, in v0.1. Phases are ordered by dependency, not by week.

---

## Phase 0 — Foundations & Supply-Chain Policy

- [x] Create Cargo workspace with five member crates: tpt-logic-ast, tpt-logic-parser, tpt-logic-solver, tpt-logic-bridge, tpt-logic-ffi
- [x] Add LICENSE-MIT and LICENSE-APACHE at repo root
- [x] Add `license = "MIT OR Apache-2.0"` to every crate's Cargo.toml
- [x] Write root `deny.toml`:
  - [x] Hard-fail on GPL and AGPL licenses (not in the allow list, so rejected)
  - [x] Hard-fail on Apache-2.0-only licenses (Apache-2.0 not in the allow list; dual crates pass via MIT)
  - [x] Allow dual MIT OR Apache-2.0 (choose MIT arm)
  - [x] Allow MIT, BSD, Zlib, ISC, Unicode licenses
- [x] Update spec.txt §1 and §4 to match the dual-license dependency decision (spec currently says "NO Apache-2.0")
- [x] Set up CI: `cargo deny check`, `cargo test --workspace`, `cargo build` for no_std targets (`.github/workflows/ci.yml`; written, not yet run on GitHub)
- [x] Decide and record the MSRV (minimum supported Rust version) — **1.88**, the minimum required by proptest 1.12 (dev-dependency). Set as `rust-version` in the workspace and checked in CI.
- [x] Decide the placement of the in-house exact-rational / bigint module — **in `tpt-logic-ast::num`**. The AST must hold exact coefficients, and the solver depends on the AST, so placing it in the solver would be circular. It stays `no_std` with no dependencies.

## Phase 1 — AST & Bridge (spec weeks 1-2)

### 1a. tpt-logic-ast (no_std, zero dependencies)
- [x] `#![no_std]` with `alloc`
- [x] `Domain` enum: Real, Integer, Boolean
- [x] `Variable { name, domain }`
- [x] `LinearExpression { terms: Vec<(coeff, Variable)>, constant }` — coefficients are exact `Rational`, not `f64` (deviation from spec §1, required by the no-float rule in §4)
- [x] `ComparisonOp` enum: LessThan, LessEq, Equal, GreaterEq, GreaterThan
- [x] `Constraint { lhs, op }` — plus a `label` field (e.g. `C1`) so counter-examples can name the failing constraint
- [x] `Contract { requires, ensures }`
- [x] Display / debug formatting of the logical representation (needed for the Phase 1 milestone)
- [x] Unit tests for construction and formatting

### 1b. tpt-logic-bridge (depends on upstream crates)
- [ ] Add git dependencies on tpt-uir, tpt-ml-proven and tpt-gpu (or the crates' actual repo locations, to be confirmed) — **blocked**: repo locations not provided (see Open Decisions)
- [ ] Audit licenses and transitive dependencies of tpt-uir, tpt-ml-proven and tpt-gpu against `deny.toml` — **blocked** (depends on the item above)
- [ ] Extract tensor shapes and numerical bounds from tpt-uir — **blocked**; `MlOutput` carries shape and bounds as a mock input in the meantime
- [x] Confidence mapping: convert ML output and confidence interval into QF_LRA constraints (`tpt_logic_bridge::formulate`; threshold comes from the contract, per the resolved decision below)
- [x] Categorical mapping: map string values (e.g. "NZ_SOUTH_ISLAND") to integer codes; emit linear equality constraints (`CategoryMap`)
- [x] Contract loader for `.contract` files (e.g. healthcare_nz_data_sovereignty.contract) (`load_contract`, `load_contract_file`)
  - [x] Define the `.contract` file format (see Open Decisions)
- [x] Mock tensor input for tests (`MlOutput`)
- [x] **Milestone:** print the logical representation of a mock ML output (e.g. the C1 and C2 constraints from spec §3) — `tests/bridge.rs::milestone_prints_the_logical_representation`

## Phase 2 — Solver Core (spec weeks 3-6)

### 2a. Exact arithmetic (no_std, in-house)
- [x] Arbitrary-precision integer type (in-house, no external crates) (`tpt_logic_ast::num::BigUint`, `BigInt`)
- [x] Exact rational type built on the bigint (normalised, no floats) (`tpt_logic_ast::num::Rational`)
- [x] Arithmetic and comparison tests, including large-value cases (`tpt-logic-ast/tests/num.rs`, with random cross-checks against u128)

### 2b. Fourier-Motzkin elimination
- [x] Constraint normalisation (linear form, strict vs non-strict handling)
- [x] Single-variable elimination for 2-variable systems (one general elimination routine; 2-variable cases in `tests/solver.rs`)
- [x] Elimination for 3-variable systems (same routine; `three_variable_entailment` test)
- [x] General n-variable elimination (`fm.rs`; the variable with the smallest `pos * neg` is eliminated first, ties by index, so runs are deterministic)
- [x] Redundancy removal to limit blow-up (duplicates with the same coefficients are merged, keeping the tightest bound)
- [x] Size and step limit; return `SolverLimitExceeded` when hit (never "maybe")
- [x] `Result<Proof, ContractViolation>` with `SolverLimitExceeded` in the error path
- [x] Counter-example output: the specific constraint that failed (e.g. C1). Names the constraint only; a witness point is not yet produced.
- [x] Integer and Boolean domain handling (see Open Decisions)

### 2c. Testing
- [x] Hand-written tests for simple contracts
- [x] proptest property tests (dev-dependency) verifying the solver never returns a false positive (`solver_never_proves_a_refuted_contract`)
- [x] Cross-check against a brute-force evaluator on small random systems (one-sided: grid witnesses vs. `is_satisfiable`)
- [x] **Milestone:** solver proves simple linear contracts; C1 (0.94 >= 0.95) returns a ContractViolation (`milestone_c1_low_confidence_is_a_violation`)

## Phase 3 — Parser (tpt-logic-parser)

- [x] Zero-copy JSON tokeniser and parser (no serde_json)
- [x] JSON payload to tpt-logic-ast mapping
- [x] `ParseError::MaliciousPayload` and abort on injection or bounds-bypass input (depth, size, term, item and string limits; duplicate keys; control characters)
- [x] Fuzz-style tests with malformed and adversarial inputs (deterministic mutation fuzzing, 20k cases)
- [x] Natural-language prompt parsing (design needed; see Open Decisions)
- [x] Parser depends only on tpt-logic-ast

## Phase 4 — Integration & The Wedge (spec weeks 7-8)

- [ ] Wire tpt-logic-bridge into tpt-healthcare-nz — **blocked**: that repository is not available here
- [x] Load healthcare_nz_data_sovereignty.contract and apply it through the bridge (`contracts/healthcare_nz_data_sovereignty.contract`)
- [x] Generate C1 (diagnosis_confidence >= 0.95) and C2 (data_origin == "NZ_SOUTH_ISLAND")
- [x] Verify C1 through tpt-logic-solver; confirm it returns ContractViolation(C1) (`tests/bridge.rs`)
- [ ] Hook the violation into tpt-eve so the inference result is dropped and the fallback (human doctor) is triggered — **blocked**: tpt-eve is not available here. The bridge returns `Decision::Fallback` for this.
- [x] Scenario test: low-confidence ML output is blocked end-to-end (at the bridge level, `low_confidence_output_is_blocked_end_to_end`; not yet through tpt-eve)
- [ ] **Milestone:** the first real-world issue is resolved in production — **not started**: depends on the blocked items above and on deployment

## Phase 5 — FFI (tpt-logic-ffi)

- [x] C-ABI with opaque handles and explicit error codes (no raw pointers across the boundary). Exception: one read-only input buffer per parse call, plus `tpt_input_reserve`/`tpt_input_release` for WASM hosts, which need to write input into module memory.
- [x] C header generation and smoke test from Go (tpt-swarm integration) — header generated with cbindgen (`tpt-logic-ffi/include/tpt_logic.h`). **Executed:** the 5 Go cgo tests pass against the MinGW staticlib (command in Phase 7a). The tpt-swarm integration itself is not in this repository.
- [x] WASM bindings with typed interface (tpt-flight-control integration) (`tpt-logic-ffi/js/tpt_logic.mjs` and `.d.ts`; `js/smoke.mjs` passes under Node 22. The tpt-flight-control integration itself is not in this repository.)
- [x] Memory-safety tests at the FFI boundary (handle create, use, free, double free) (Rust unit tests, JS smoke test, Go tests)

## Phase 6 — Hardening & Release

- [x] Verify no_std builds for tpt-logic-ast and tpt-logic-solver on an embedded target (tpt-crucible-alloy) — built for `thumbv7em-none-eabihf` and `x86_64-unknown-none`. tpt-crucible-alloy itself is not in this repository.
- [ ] Verify determinism: same input gives identical proof bytes across platforms — golden-bytes test added (`proof_bytes_match_golden_value`). It has run on one platform only; the cross-platform check needs the CI matrix to run.
- [x] Confirm zero floating-point operations in solver and AST paths (grep finds no `f32`/`f64` in `tpt-logic-ast/src` or `tpt-logic-solver/src`)
- [x] Documentation: crate-level docs, examples, README
- [x] Final `cargo deny check` pass with no exceptions (advisories, bans, licences and sources all pass; no exceptions listed)
- [ ] Tag v0.1.0 — **not done**: a tag is a release decision, so it is left to the maintainer

---

## Phase 7 — Review round 2 (gaps, adoption tooling, innovation)

### 7a. Stubs and correctness gaps
- [x] Counter-example witness: back-substitute through the Fourier-Motzkin trace to produce a concrete model (exact rationals) for `requires ∧ ¬ensures`. Add `witness: Vec<(String, Rational)>` to `ContractViolation::Violated`. Verify the witness against the original constraints before returning it. — **Done:** back-substitution through the Fourier-Motzkin trace. The model is checked against every inequality before it is returned. An empty witness means the solver could not certify a model, which would be a bug.
- [x] Exact rational division and reciprocal (`Rational::div`, `Rational::recip`), needed for witness midpoints. Tested.
- [x] Reject contradictory `requires` in `verify` with `InvalidContract` ("requires are unsatisfiable"). Today they make every ensures pass vacuously. — **Done:** `verify` returns `InvalidContract` before checking any `ensures`. Note: golden proof bytes changed (`steps` 2 → 3) because this check is a real elimination; the golden value is updated.
- [x] Update the proptest that assumed `requires` are always satisfiable. — **Done:** a contradictory-requires result must agree with the exact `is_satisfiable`. A witness must be a model of `requires ∧ ¬ensures`.
- [x] Parser: accept an optional `"$schema"` key at the top level, so contract files can point at the JSON Schema. — **Done:** `$schema` must be a string and is otherwise ignored.
- [x] Parser: `contract_to_json` serialiser, with a round-trip test (parse → serialise → parse gives an equal contract). — **Done:** writes every variable with its domain. The output is parsed back and must equal the input, otherwise an error is returned. Labels with quotes or backslashes, and coefficients with no finite decimal form, are refused.
- [x] Go cgo smoke test: run it for real using the MSYS2 mingw64 gcc (`C:/msys64/mingw64/bin`) and build the Rust staticlib for `x86_64-pc-windows-gnu`. Record the exact command. — **Done:** run on this machine with MSYS2 gcc and the `x86_64-pc-windows-gnu` staticlib, all 5 tests pass. Command: `cd tpt-logic-ffi/go && PATH="/c/msys64/mingw64/bin:$PATH" CGO_ENABLED=1 CC=gcc CGO_LDFLAGS="-L../../target/x86_64-pc-windows-gnu/release -Wl,-Bstatic -ltpt_logic_ffi -Wl,-Bdynamic -lws2_32 -luserenv -lbcrypt -ladvapi32 -lsynchronization -lntdll" go test ./...` (after `cargo build -p tpt-logic-ffi --release --target x86_64-pc-windows-gnu`). A plain dynamic link fails at run time, so the static flags are needed.
- [x] README example compiled as a doctest (`#![doc = include_str!(...)]` in the bridge crate, or an equivalent check). — **Done:** `ReadmeDoctests` in `tpt-logic-bridge` (`cfg(doctest)`) compiles the README's rust blocks.

### 7b. Adoption tooling
- [x] `tpt-logic` CLI, as a `[[bin]]` in `tpt-logic-bridge` (keeps the five-crate layout): — **Done:** `tpt-logic-bridge/src/bin/tpt-logic.rs`. Decisions: `--nl` clauses are the `ensures`. `--require` adds `requires` in both modes. Clauses take the domain the file declares for the same variable.
  - [x] `tpt-logic check <file.contract> [--require "<clause>"]... [--json]`: prints proof or violation with witness. Exit codes: 0 proven, 1 violated, 2 refused (limit, invalid, parse error).
  - [x] `tpt-logic check --nl "<clauses>"`: check natural-language clauses directly.
  - [x] `tpt-logic to-json "<clauses>"`: convert natural language to a `.contract` document.
  - [x] Integration test that runs the binary via `CARGO_BIN_EXE_tpt-logic` and checks exit codes.
- [x] JSON Schema for `.contract` files at `schemas/contract.schema.json`, for editor validation and autocomplete. Document the editor file association in the README. — **Done:** `schemas/contract.schema.json`, validated against the wedge contract. The README documents the VS Code association.
- [x] Runnable example `tpt-logic-bridge/examples/gate.rs` showing the wedge scenario end to end. — **Done:** `cargo run -p tpt-logic-bridge --example gate`.
- [x] CI: add a job that runs the CLI on the wedge contract and checks the exit code. — **Done:** `cli-wedge` job in `.github/workflows/ci.yml`. Not yet run on GitHub.

### 7c. Innovation (candidates, to decide with maintainer)
- [x] Human-readable explanation for violations: "C1 fails: a model with diagnosis_confidence = 0.94 satisfies every requires clause". — **Done:** `ContractViolation::explanation()`, e.g. "C1 fails: a model with diagnosis_confidence = 0.94 satisfies every requires clause and breaks C1." The CLI prints it.
- [x] Checkable proof certificates: record the Farkas-style combination for each proven ensures, so an independent checker can re-verify a proof without trusting the solver. — **Done:** `verify_certified` returns a `Certificate` per proven `ensures`. `check_certificate` verifies it with no elimination, and tests reject tampered certificates. Refutations that needed branching have no certificate (`CertificateUnavailable`). CLI: `check --cert`.
- [x] Branch-and-bound for Integer and Boolean domains, so integer counter-examples are exact rather than relaxed. — **Done:** integer and Boolean variables are decided exactly by branch-and-bound (depth limit 64, step budget). Counter-examples are exact, so `relaxed` is always false. The requires check is exact too, so integer-infeasible requires are rejected.
- [ ] Python and Node bindings generated from the C ABI, to widen adoption beyond Rust, Go and WASM. — **Partly done:** Python (`tpt-logic-ffi/python/tpt_logic.py`, ctypes, 7 tests pass against the release cdylib). The bindings are hand-written, not generated, and expose only what the C ABI exposes (no witness or explanation). Node: not done here; the existing WASM package already runs under Node.

## Open Decisions (to resolve before the affected phase)

- [x] **Confidence interval semantics:** spec §2 example has interval [0.92, 0.98] generating `diagnosis_confidence >= 0.95`. The threshold must come from the contract, not the interval. Confirm. — **Resolved:** the threshold comes from the contract. The interval becomes two `requires` constraints (`>= lower`, `<= upper`). So [0.92, 0.98] against C1 is a violation, because the model does not guarantee 0.95.
- [x] **`.contract` file format:** not defined in spec. Choose a format before Phase 1b. — **Resolved:** a JSON document with optional `variables`, and `requires`/`ensures` lists. Each constraint is `sum(coeff*var) + constant <op> 0`, with exact decimal numbers. Documented in `tpt-logic-parser`.
- [x] **Integer and Boolean in the solver:** QF_LRA is real-only. Options: real relaxation (sound for proving, may give spurious counter-examples) or branch-and-bound. Choose before Phase 2b. — **Resolved:** real relaxation. Boolean variables get bounds `0 <= x <= 1`. A relaxed counter-example is reported with `relaxed: true`. Branch-and-bound is not implemented.
- [x] **Natural-language parsing:** spec does not say how NL is parsed or what grammar it accepts. Define before Phase 3. — **Resolved:** a rule-based grammar of `name [is] <op> number` clauses, with symbol or English operators, split on `;`, newline or ` and `. Anything else is a syntax error. Grammar is in the `parse_natural` docs.
- [ ] **Upstream crate locations:** confirm GitHub URLs or versions for tpt-uir, tpt-ml-proven and tpt-gpu. — **Open:** needs the maintainer to supply the locations.
- [x] **Parser scope:** confirm NL parser is a rule-based grammar, not an ML model (ML would break the zero-dependency rule). — **Resolved:** rule-based grammar.
