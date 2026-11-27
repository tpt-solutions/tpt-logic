# tpt-logic v0.1.0 — Task Checklist

Source: spec.txt (v0.1.0). Maintainer: TPT Solutions.
License: dual MIT OR Apache-2.0 (LICENSE-MIT + LICENSE-APACHE).
Dependency rule: no Apache-2.0-only dependencies. Dual MIT OR Apache-2.0 dependencies are allowed (MIT arm). GPL/AGPL banned.
Core crates (ast, solver): zero normal dependencies. Dev-dependencies (e.g. proptest) allowed.
Scope: all five crates, all domains (Real, Integer, Boolean), JSON + natural-language parsing, in v0.1. Phases are ordered by dependency, not by week.

---

## Phase 0 — Foundations & Supply-Chain Policy

- [ ] Create Cargo workspace with five member crates: tpt-logic-ast, tpt-logic-parser, tpt-logic-solver, tpt-logic-bridge, tpt-logic-ffi
- [ ] Add LICENSE-MIT and LICENSE-APACHE at repo root
- [ ] Add `license = "MIT OR Apache-2.0"` to every crate's Cargo.toml
- [ ] Write root `deny.toml`:
  - [ ] Hard-fail on GPL and AGPL licenses
  - [ ] Hard-fail on Apache-2.0-only licenses
  - [ ] Allow dual MIT OR Apache-2.0 (choose MIT arm)
  - [ ] Allow MIT, BSD, Zlib, ISC, Unicode licenses
- [ ] Update spec.txt §1 and §4 to match the dual-license dependency decision (spec currently says "NO Apache-2.0")
- [ ] Set up CI: `cargo deny check`, `cargo test --workspace`, `cargo build` for no_std targets
- [ ] Decide and record the MSRV (minimum supported Rust version)
- [ ] Decide the placement of the in-house exact-rational / bigint module (inside tpt-logic-solver or a no_std internal module)

## Phase 1 — AST & Bridge (spec weeks 1-2)

### 1a. tpt-logic-ast (no_std, zero dependencies)
- [ ] `#![no_std]` with `alloc`
- [ ] `Domain` enum: Real, Integer, Boolean
- [ ] `Variable { name, domain }`
- [ ] `LinearExpression { terms: Vec<(coeff, Variable)>, constant }`
- [ ] `ComparisonOp` enum: LessThan, LessEq, Equal, GreaterEq, GreaterThan
- [ ] `Constraint { lhs, op }`
- [ ] `Contract { requires, ensures }`
- [ ] Display / debug formatting of the logical representation (needed for the Phase 1 milestone)
- [ ] Unit tests for construction and formatting

### 1b. tpt-logic-bridge (depends on upstream crates)
- [ ] Add git dependencies on tpt-uir, tpt-ml-proven and tpt-gpu (or the crates' actual repo locations, to be confirmed)
- [ ] Audit licenses and transitive dependencies of tpt-uir, tpt-ml-proven and tpt-gpu against `deny.toml`
- [ ] Extract tensor shapes and numerical bounds from tpt-uir
- [ ] Confidence mapping: convert ML output and confidence interval into QF_LRA constraints
- [ ] Categorical mapping: map string values (e.g. "NZ_SOUTH_ISLAND") to integer codes; emit linear equality constraints
- [ ] Contract loader for `.contract` files (e.g. healthcare_nz_data_sovereignty.contract)
  - [ ] Define the `.contract` file format (see Open Decisions)
- [ ] Mock tensor input for tests
- [ ] **Milestone:** print the logical representation of a mock ML output (e.g. the C1 and C2 constraints from spec §3)

## Phase 2 — Solver Core (spec weeks 3-6)

### 2a. Exact arithmetic (no_std, in-house)
- [ ] Arbitrary-precision integer type (in-house, no external crates)
- [ ] Exact rational type built on the bigint (normalised, no floats)
- [ ] Arithmetic and comparison tests, including large-value cases

### 2b. Fourier-Motzkin elimination
- [ ] Constraint normalisation (linear form, strict vs non-strict handling)
- [ ] Single-variable elimination for 2-variable systems
- [ ] Elimination for 3-variable systems
- [ ] General n-variable elimination
- [ ] Redundancy removal to limit blow-up
- [ ] Size and step limit; return `SolverLimitExceeded` when hit (never "maybe")
- [ ] `Result<Proof, ContractViolation>` with `SolverLimitExceeded` in the error path
- [ ] Counter-example output: the specific constraint that failed (e.g. C1)
- [ ] Integer and Boolean domain handling (see Open Decisions)

### 2c. Testing
- [ ] Hand-written tests for simple contracts
- [ ] proptest property tests (dev-dependency) verifying the solver never returns a false positive
- [ ] Cross-check against a brute-force evaluator on small random systems
- [ ] **Milestone:** solver proves simple linear contracts; C1 (0.94 >= 0.95) returns a ContractViolation

## Phase 3 — Parser (tpt-logic-parser)

- [ ] Zero-copy JSON tokeniser and parser (no serde_json)
- [ ] JSON payload to tpt-logic-ast mapping
- [ ] `ParseError::MaliciousPayload` and abort on injection or bounds-bypass input
- [ ] Fuzz-style tests with malformed and adversarial inputs
- [ ] Natural-language prompt parsing (design needed; see Open Decisions)
- [ ] Parser depends only on tpt-logic-ast

## Phase 4 — Integration & The Wedge (spec weeks 7-8)

- [ ] Wire tpt-logic-bridge into tpt-healthcare-nz
- [ ] Load healthcare_nz_data_sovereignty.contract and apply it through the bridge
- [ ] Generate C1 (diagnosis_confidence >= 0.95) and C2 (data_origin == "NZ_SOUTH_ISLAND")
- [ ] Verify C1 through tpt-logic-solver; confirm it returns ContractViolation(C1)
- [ ] Hook the violation into tpt-eve so the inference result is dropped and the fallback (human doctor) is triggered
- [ ] Scenario test: low-confidence ML output is blocked end-to-end
- [ ] **Milestone:** the first real-world issue is resolved in production

## Phase 5 — FFI (tpt-logic-ffi)

- [ ] C-ABI with opaque handles and explicit error codes (no raw pointers across the boundary)
- [ ] C header generation and smoke test from Go (tpt-swarm integration)
- [ ] WASM bindings with typed interface (tpt-flight-control integration)
- [ ] Memory-safety tests at the FFI boundary (handle create, use, free, double free)

## Phase 6 — Hardening & Release

- [ ] Verify no_std builds for tpt-logic-ast and tpt-logic-solver on an embedded target (tpt-crucible-alloy)
- [ ] Verify determinism: same input gives identical proof bytes across platforms
- [ ] Confirm zero floating-point operations in solver and AST paths
- [ ] Documentation: crate-level docs, examples, README
- [ ] Final `cargo deny check` pass with no exceptions
- [ ] Tag v0.1.0

---

## Open Decisions (to resolve before the affected phase)

- [ ] **Confidence interval semantics:** spec §2 example has interval [0.92, 0.98] generating `diagnosis_confidence >= 0.95`. The threshold must come from the contract, not the interval. Confirm.
- [ ] **`.contract` file format:** not defined in spec. Choose a format before Phase 1b.
- [ ] **Integer and Boolean in the solver:** QF_LRA is real-only. Options: real relaxation (sound for proving, may give spurious counter-examples) or branch-and-bound. Choose before Phase 2b.
- [ ] **Natural-language parsing:** spec does not say how NL is parsed or what grammar it accepts. Define before Phase 3.
- [ ] **Upstream crate locations:** confirm GitHub URLs or versions for tpt-uir, tpt-ml-proven and tpt-gpu.
- [ ] **Parser scope:** confirm NL parser is a rule-based grammar, not an ML model (ML would break the zero-dependency rule).
