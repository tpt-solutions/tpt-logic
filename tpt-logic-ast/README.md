# tpt-logic-ast

The symbolic logic abstract syntax tree shared by every `tpt-logic` crate:
variables, exact linear expressions, comparison constraints, contracts, and the
exact arithmetic (`num`) that all of them use.

- **`no_std`** (uses `alloc` only) and `#![forbid(unsafe_code)]`.
- **Zero dependencies.**
- **No floating point.** Every coefficient and constant is an exact `Rational`.

This crate is the foundation of the workspace. It defines the data types; it
does not decide anything about them. Parsing lives in
[`tpt-logic-parser`](../tpt-logic-parser), and deciding whether a contract holds
lives in [`tpt-logic-solver`](../tpt-logic-solver).

## Contents

| Type | Purpose |
|---|---|
| `Domain` | `Real`, `Integer` or `Boolean`. Parsed from `"real"`, `"integer"`, `"boolean"` via `Domain::from_name`. |
| `Variable` | A named variable with a domain. Equality compares both name and domain. |
| `LinearExpression` | `c₁·x₁ + … + cₙ·xₙ + constant`, stored as `(Rational, Variable)` terms. |
| `ComparisonOp` | `LessThan`, `LessEq`, `Equal`, `GreaterEq`, `GreaterThan`. Supports `flipped()` and `symbol()`. |
| `Constraint` | `lhs <op> 0`, with an optional `label` such as `C1` used in counter-examples. |
| `Contract` | `requires` (preconditions) and `ensures` (postconditions), both `Vec<Constraint>`. |
| `num::BigUint`, `num::BigInt`, `num::Rational` | In-house arbitrary-precision arithmetic. Re-exported at the crate root. |

## Installation

The crate is part of this repository and is not yet published. Depend on it by
path from inside the workspace, or by git:

```toml
[dependencies]
tpt-logic-ast = { git = "https://github.com/tpt-solutions/tpt-logic" }
```

Minimum supported Rust version: **1.88**.

## Example

Build the constraint `diagnosis_confidence >= 0.95` and print it:

```rust
use tpt_logic_ast::{ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable};

let conf = Variable::new("diagnosis_confidence", Domain::Real);

// diagnosis_confidence >= 0.95
let c1 = Constraint::compare(
    LinearExpression::var(conf),
    ComparisonOp::GreaterEq,
    LinearExpression::constant(Rational::from_decimal_str("0.95").unwrap()),
)
.labelled("C1");

assert_eq!(c1.to_string(), "diagnosis_confidence >= 0.95 [C1]");

let contract = Contract { requires: vec![], ensures: vec![c1] };
assert_eq!(contract.variables().len(), 1);
```

Expressions can be combined arithmetically:

```rust
use tpt_logic_ast::{LinearExpression, Rational, Variable, Domain};

let x = Variable::new("x", Domain::Real);
let y = Variable::new("y", Domain::Real);

// 2x - y + 3
let e = LinearExpression::var(x.clone())
    .add(&LinearExpression::var(x))            // 2x
    .sub(&LinearExpression::var(y))            // 2x - y
    .add(&LinearExpression::constant(Rational::from_i64(3)));
```

## Exact decimals

`Rational::from_decimal_str` accepts an optionally signed decimal literal and
returns `None` for anything else. It never rounds through a float:

```rust
use tpt_logic_ast::Rational;

let a = Rational::from_decimal_str("0.1").unwrap();
let b = Rational::from_decimal_str("0.2").unwrap();
let c = Rational::from_decimal_str("0.3").unwrap();

assert_eq!(a.add(&b), c);                       // exact, unlike f64
assert_eq!(c.to_decimal_string().unwrap(), "0.3");
assert!(Rational::from_decimal_str("0.9.1").is_none());
```

`Rational` is always stored normalised (lowest terms, positive denominator), so
equality and ordering are reliable. `recip()` and `div()` are available for
exact division; `recip()` returns `None` for zero.

## Relationship to the other crates

```
tpt-logic-ast  ◄── tpt-logic-parser  ◄── tpt-logic-bridge
      ▲                                        ▲
      └────────── tpt-logic-solver ────────────┘
                         ▲
                 tpt-logic-ffi  (also depends on parser and solver)
```

Every other crate depends on this one, and this one depends on nothing.

## Guarantees

- `#![no_std]` with `alloc`. Builds for `thumbv7em-none-eabihf` and
  `x86_64-unknown-none` (checked in CI).
- No `unsafe` code.
- Rational arithmetic is exact for any size of numerator and denominator,
  limited only by memory.

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [MIT](../LICENSE-MIT) or [Apache-2.0](../LICENSE-APACHE)
at your option.
