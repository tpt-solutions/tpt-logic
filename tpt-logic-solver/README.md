# tpt-logic-solver

The verification engine of `tpt-logic`. Given a `Contract`, it decides whether
every `ensures` constraint follows from the `requires` constraints, using exact
Fourier-Motzkin elimination over rationals.

For each `ensures` constraint `c`, the solver checks whether `requires ∧ ¬c` has
a solution. If it has none, `c` is **proven**. If it has one, `c` is **violated**.

- **`no_std`** (uses `alloc`) and `#![forbid(unsafe_code)]`.
- **Zero runtime dependencies.** Only `tpt-logic-ast` and, for tests, `proptest`.
- **No floating point, no randomness.** The same contract always produces the
  same steps and the same proof bytes.
- **Never "maybe".** The answer is a proof, a named violation, a limit exceeded,
  or an invalid contract.

## Installation

Not yet published. Depend on it by path inside the workspace, or by git:

```toml
[dependencies]
tpt-logic-solver = { git = "https://github.com/tpt-solutions/tpt-logic" }
```

Minimum supported Rust version: **1.88**.

## Example

```rust
use tpt_logic_ast::{ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable};
use tpt_logic_solver::{verify, ContractViolation};

let conf = Variable::new("diagnosis_confidence", Domain::Real);
let bound = |v: &str| LinearExpression::constant(Rational::from_decimal_str(v).unwrap());

// requires: diagnosis_confidence == 0.94   (what the model guarantees)
// ensures:  C1: diagnosis_confidence >= 0.95
let contract = Contract {
    requires: vec![Constraint::compare(
        LinearExpression::var(conf.clone()),
        ComparisonOp::Equal,
        bound("0.94"),
    )],
    ensures: vec![Constraint::compare(
        LinearExpression::var(conf),
        ComparisonOp::GreaterEq,
        bound("0.95"),
    )
    .labelled("C1")],
};

match verify(&contract) {
    Ok(proof) => println!("accepted: {} constraints proven", proof.proven.len()),
    Err(ContractViolation::Violated { label, .. }) => println!("blocked: {label}"),
    Err(other) => println!("refused: {other}"),
}
```

Here the model is known to output exactly `0.94`, and the contract needs at least
`0.95`. The result is `blocked: C1`. To load the same contract from a `.contract`
file instead, use `tpt-logic-parser`.

## API

| Item | Purpose |
|---|---|
| `verify(&Contract) -> Result<Proof, ContractViolation>` | Verify with `Config::default()`. |
| `verify_with(&Contract, &Config)` | Verify with explicit limits. |
| `is_satisfiable(&[Constraint], &Config) -> Result<bool, ContractViolation>` | Check whether a set of constraints has a common solution. Use it to detect contradictory `requires`. |
| `Config { max_constraints, max_steps }` | Resource bounds. Defaults: 4096 live inequalities, 1,000,000 pairwise combinations. |
| `Proof { proven, steps, relaxed }` | Indices of the proven `ensures`, the number of elimination steps, and whether relaxation was used. |
| `Proof::to_bytes()` | Canonical big-endian encoding, identical on every platform. |
| `ContractViolation::Violated { index, label, relaxed }` | A specific `ensures` constraint is not entailed. |
| `ContractViolation::SolverLimitExceeded { reason, steps }` | A bound was hit. The solver did not decide. |
| `ContractViolation::InvalidContract { reason }` | The contract is malformed for the solver, e.g. one name with two domains. |

## How the answer is produced

1. Each `requires` constraint is turned into one or more inequalities.
2. Domain bounds are added. Boolean variables get `0 ≤ x ≤ 1`.
3. For each `ensures` constraint, the negation is added, and the system is
   checked for feasibility by Fourier-Motzkin elimination.
   - An equality `=` negates to two alternatives, `<` and `>`. Both must be
     infeasible for the constraint to be proven.
4. The variable with the smallest `positive × negative` count is eliminated
   first. Ties go to the lower index, so runs are deterministic.
5. Duplicate inequalities with the same coefficients are merged, keeping the
   tightest bound, to limit growth.

## Integer and Boolean domains

The solver decides QF_LRA, which is real-only. Integer variables are handled by
a **real relaxation**:

- A **proof** is sound. If the relaxed system is infeasible, so is the integer
  one.
- A **counter-example** may be spurious. It is reported with `relaxed: true`,
  both in `Proof::relaxed` and in `Violated::relaxed`.

Branch-and-bound is not implemented.

## Vacuous truth

If the `requires` constraints are themselves unsatisfiable, every `ensures`
constraint is proven, because nothing is possible. To reject such contracts, call
`is_satisfiable` on the `requires` first:

```rust
use tpt_logic_ast::{ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable};
use tpt_logic_solver::{is_satisfiable, verify, Config};

let x = Variable::new("x", Domain::Real);
let le = |v: i64| LinearExpression::constant(Rational::from_i64(v));

// requires: x >= 5 and x <= 1  -- impossible
let requires = vec![
    Constraint::compare(LinearExpression::var(x.clone()), ComparisonOp::GreaterEq, le(5)),
    Constraint::compare(LinearExpression::var(x.clone()), ComparisonOp::LessEq, le(1)),
];

assert_eq!(is_satisfiable(&requires, &Config::default()), Ok(false));

// verify would say the ensures holds vacuously, so check first.
let _ = verify(&Contract { requires, ensures: vec![] });
```

## Limits

When a bound is reached, `verify_with` returns
`SolverLimitExceeded { reason, steps }`. It does not guess. Tune the bounds in
`Config` for larger systems.

Witnesses are not yet produced. A violation names the failing constraint but does
not give a concrete point that breaks it.

## Relationship to the other crates

```
tpt-logic-ast ◄── tpt-logic-solver ◄── tpt-logic-bridge
```

The solver depends only on `tpt-logic-ast`. It does not depend on the parser.

## Guarantees

- **No false proofs.** Property tests (`proptest`) check that the solver never
  proves a contract that a concrete witness point refutes. A grid cross-check
  against a brute-force evaluator covers small random systems.
- **Deterministic.** Same input gives the same steps and the same `to_bytes()`.
- **Bounded.** Constraint count and step count are capped.
- Builds for `thumbv7em-none-eabihf` and `x86_64-unknown-none` (checked in CI).

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [MIT](../LICENSE-MIT) or [Apache-2.0](../LICENSE-APACHE)
at your option.
