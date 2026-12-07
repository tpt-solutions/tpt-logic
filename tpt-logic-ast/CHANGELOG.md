# Changelog

All notable changes to `tpt-logic-ast` are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
this crate uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Initial version. Not yet tagged; the `v0.1.0` tag is a maintainer decision.

### Added

- `Domain` enum (`Real`, `Integer`, `Boolean`) with `as_str` and `from_name`.
- `Variable`, with a name and a domain.
- `LinearExpression`: exact linear combination of variables plus a constant.
  Supports `constant`, `var`, `with_term`, `add`, `sub` and `normalized`.
- `ComparisonOp` (`LessThan`, `LessEq`, `Equal`, `GreaterEq`, `GreaterThan`)
  with `flipped` and `symbol`.
- `Constraint`, built with `new` or `compare`, with an optional label via
  `labelled`. Implements `Display`, for example `diagnosis_confidence >= 0.95 [C1]`.
- `Contract` with `requires` and `ensures`, and a `variables` accessor.
- `num` module with exact arithmetic written in-house:
  - `BigUint` and `BigInt`: arbitrary precision, with add, sub, mul, divrem,
    gcd, and conversion to `u64`.
  - `Rational`: always normalised. Supports `from_decimal_str`,
    `to_decimal_string`, add, sub, mul, `recip`, `div`, `signum`, and
    comparisons.
- Re-exports of `BigInt`, `BigUint` and `Rational` at the crate root.
- `#![no_std]` with `alloc`, and `#![forbid(unsafe_code)]`.
- Unit tests for construction and formatting, and arithmetic tests with random
  cross-checks against `u128`.
