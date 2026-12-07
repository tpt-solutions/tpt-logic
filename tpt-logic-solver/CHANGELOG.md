# Changelog

All notable changes to `tpt-logic-solver` are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
this crate uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Initial version. Not yet tagged; the `v0.1.0` tag is a maintainer decision.

### Added
- `verify_certified` and `check_certificate`: Farkas-style certificates for each
  proven `ensures`, checked by adding inequalities with no elimination.
- `ContractViolation::explanation()`: a plain-language account of a violation,
  naming the witness.
- `ContractViolation::CertificateUnavailable`, for proofs that needed branching.
- Exact integer and Boolean decisions by branch-and-bound (depth limit 64).

- `verify` and `verify_with`: decide a `Contract` by checking that
  `requires ∧ ¬ensures[i]` is infeasible for each `i`.
- `is_satisfiable`: check whether a set of constraints has a common solution.
- Exact Fourier-Motzkin elimination over `Rational`, in `fm.rs`.
  - Elimination order: the variable with the smallest `positive × negative`
    count first, ties by index, so runs are deterministic.
  - Duplicate inequalities with the same coefficients are merged, keeping the
    tightest bound.
  - Equality negation becomes the two alternatives `<` and `>`.
- `Config` with `max_constraints` (default 4096) and `max_steps` (default
  1,000,000).
- `Proof` with `proven`, `steps` and `relaxed`, and `Proof::to_bytes`, a
  canonical big-endian encoding (version byte `1`).
- `ContractViolation` with `Violated`, `SolverLimitExceeded` and
  `InvalidContract` variants, and a `Display` implementation.
- Integer and Boolean handling by real relaxation. Boolean variables are bounded
  to `[0, 1]`. Counter-examples from relaxed domains set `relaxed: true`.
- `#![no_std]` with `alloc`, and `#![forbid(unsafe_code)]`.
- Property tests asserting the solver never proves a contract that a witness
  point refutes, and a grid cross-check against a brute-force evaluator.

### Known limits

- Branch-and-bound is not implemented, so integer counter-examples can be
  spurious.
- Violations name the failing constraint but do not yet include a witness point.
- Contradictory `requires` make every `ensures` pass vacuously. Use
  `is_satisfiable` to detect this first.
