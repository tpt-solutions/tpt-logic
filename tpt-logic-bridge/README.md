# tpt-logic-bridge

The integration layer between the stochastic ML stack and the deterministic
logic stack. It takes what a model produced (a confidence interval, categorical
outputs, a tensor shape), turns it into `QF_LRA` constraints, loads `.contract`
files, and asks the solver whether the contract's `ensures` follow from what the
model actually guaranteed.

If the contract is not proven, the gate returns `Decision::Fallback`. The caller
drops the inference result and falls back, for example to a human.

> **Status:** the crate uses a mock `MlOutput` for model outputs. The
> `tpt-uir`, `tpt-ml-proven` and `tpt-gpu` integrations are not in this
> repository yet.

## Installation

Not yet published. Depend on it by path inside the workspace, or by git:

```toml
[dependencies]
tpt-logic-bridge = { git = "https://github.com/tpt-solutions/tpt-logic" }
```

Minimum supported Rust version: **1.88**. This crate uses `std`.

## Example: the healthcare wedge

The repository ships `contracts/healthcare_nz_data_sovereignty.contract`:

```json
{
  "variables": [
    { "name": "diagnosis_confidence", "domain": "real" },
    { "name": "data_origin", "domain": "integer" }
  ],
  "requires": [],
  "ensures": [
    { "label": "C1", "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
      "constant": "-0.95", "op": ">=" },
    { "label": "C2", "terms": [ { "coeff": "1", "var": "data_origin" } ],
      "constant": "-1", "op": "==" }
  ]
}
```

Gate a model output against it:

```rust
use tpt_logic_ast::Rational;
use tpt_logic_bridge::{gate, load_contract_file, CategoryMap, Decision, MlOutput};

let contract = load_contract_file("contracts/healthcare_nz_data_sovereignty.contract")?;

let mut categories = CategoryMap::new();
categories.insert("data_origin", "NZ_SOUTH_ISLAND", 1);

let output = MlOutput {
    confidence_variable: "diagnosis_confidence".into(),
    confidence_lower: Rational::from_decimal_str("0.92").unwrap(),
    confidence_upper: Rational::from_decimal_str("0.98").unwrap(),
    categorical: vec![("data_origin".into(), "NZ_SOUTH_ISLAND".into())],
    shape: vec![1, 2],
};

match gate(&output, &contract, &categories)? {
    Decision::Accept(proof) => println!("use result: {} constraints proven", proof.proven.len()),
    Decision::Fallback(violation) => println!("drop result, route to human: {violation}"),
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

Here the interval `[0.92, 0.98]` does not guarantee `0.95`, so the result is
`Fallback(ContractViolation(C1))`. Its `explanation()` names the witness, which
is a model that satisfies the observed interval and breaks C1. `data_origin` is an
integer variable, and the solver decides it exactly. Raise the lower bound to
`0.95` and C1 is proven.

## How an output becomes constraints

| Model output | Becomes | Rule |
|---|---|---|
| Confidence interval `[lo, hi]` for variable `v` | `v >= lo` and `v <= hi` in `requires` | The threshold is never taken from the interval. It comes only from the contract. |
| Categorical `(variable, "VALUE")` | `variable == code` in `requires` | The code comes from a `CategoryMap`. An unregistered value is an error. |
| Tensor `shape` | Validated only | Must be non-empty, with every dimension positive. Not yet translated into constraints. |

`formulate` builds these constraints without running the solver. Its `Display`
output is the logical representation, for example:

```text
observed:
  diagnosis_confidence >= 0.92
  diagnosis_confidence <= 0.98
  data_origin == 1
ensures:
  diagnosis_confidence >= 0.95 [C1]
  data_origin == 1 [C2]
```

## API

| Item | Purpose |
|---|---|
| `MlOutput` | One inference: confidence variable, exact interval, categorical pairs, shape. |
| `CategoryMap` | Maps `(variable, value)` strings to integer codes. |
| `formulate(&MlOutput, &Contract, &CategoryMap) -> Result<Formulation, BridgeError>` | Build the logical representation. |
| `gate(&MlOutput, &Contract, &CategoryMap) -> Result<Decision, BridgeError>` | Formulate and verify. |
| `Decision::Accept(Proof)` / `Decision::Fallback(ContractViolation)` | The gate's answer. |
| `load_contract(&str)` / `load_contract_file(path)` | Load a `.contract` document. |
| `BridgeError` | `Parse`, `Io`, `UnknownCategory`, `InvalidOutput`. |

`gate` returns `Err` when the input is wrong, for example an unknown category or
an inverted interval. It returns `Ok(Decision::Fallback(..))` when the input is
fine but the contract is not proven. Those two cases should be handled
differently.

## Guarantees

- The threshold in a contract is never adjusted to match the model's output.
- A category value with no code is an error, not a silent default.
- An inverted interval (`lo > hi`) is rejected before any solving.
- Everything downstream of `gate` is exact and deterministic (see
  [`tpt-logic-solver`](../tpt-logic-solver)).

## Planned

The todo list tracks these, not yet built:

- A `tpt-logic` CLI as a `[[bin]]` in this crate (`check`, `to-json`, with exit
  codes 0 proven, 1 violated, 2 refused).
- A runnable `examples/gate.rs` for the wedge scenario.

## Relationship to the other crates

```
tpt-logic-ast ◄── tpt-logic-parser ◄── tpt-logic-bridge ──► tpt-logic-solver
```

This is the only crate that depends on all three of the others. It is the
recommended entry point for Rust applications.

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [MIT](../LICENSE-MIT) or [Apache-2.0](../LICENSE-APACHE)
at your option.
