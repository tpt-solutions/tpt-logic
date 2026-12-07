# tpt-logic-parser

Security-first ingestion for `tpt-logic`. It turns untrusted text into
[`tpt-logic-ast`](../tpt-logic-ast) values, from one of two front ends:

- **JSON contract documents** (the `.contract` format) via `parse_contract`.
- **Natural-language bounds** via `parse_natural`, for short clauses such as
  `diagnosis_confidence >= 0.95; data_origin == 1`.

The parser is built to reject hostile input rather than tolerate it. Anything
that tries to exceed a structural bound, or that smuggles in duplicate keys, is
reported as `ParseError::MaliciousPayload` and parsing stops.

- **Zero dependencies beyond `tpt-logic-ast`.** No `serde_json`, no parser
  generator. The JSON tokeniser is hand-written and zero-copy.
- **No floating point.** Numbers stay as their source text and are read as exact
  decimals.
- **Rule-based natural language.** There is no ML model here, because one would
  break the zero-dependency rule.

## Installation

Not yet published. Depend on it by path inside the workspace, or by git:

```toml
[dependencies]
tpt-logic-parser = { git = "https://github.com/tpt-solutions/tpt-logic" }
```

Minimum supported Rust version: **1.88**. This crate uses `std`.

## Example

```rust
use tpt_logic_parser::{parse_contract, parse_natural};

let contract = parse_contract(r#"{
  "variables": [ { "name": "diagnosis_confidence", "domain": "real" } ],
  "requires":  [ ],
  "ensures": [
    { "label": "C1",
      "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
      "constant": "-0.95",
      "op": ">=" }
  ]
}"#).unwrap();

assert_eq!(contract.ensures.len(), 1);

let clauses = parse_natural("diagnosis_confidence >= 0.95; data_origin == 1").unwrap();
assert_eq!(clauses.len(), 2);
```

## Contract JSON format

```json
{
  "variables": [ { "name": "diagnosis_confidence", "domain": "real" } ],
  "requires":  [ ],
  "ensures": [
    { "label": "C1",
      "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
      "constant": "-0.95",
      "op": ">=" }
  ]
}
```

| Key | Required | Meaning |
|---|---|---|
| `variables` | no | Array of `{ "name", "domain" }`. `domain` is `real`, `integer` or `boolean`. |
| `requires` | no | Constraints the model output is known to satisfy. Defaults to none. |
| `ensures` | no | Constraints that must be proven. Defaults to none. |

Each constraint means **`sum(coeff × var) + constant <op> 0`**.

- `terms`: list of `{ "coeff", "var" }`. A variable not declared in `variables`
  defaults to `real`.
- `constant`: a decimal literal. Omit it or use `"0"` for none.
- `op`: one of `<`, `<=`, `==`, `>=`, `>`.
- `label`: optional. Shown in counter-examples.
- `coeff` and `constant` may be JSON numbers or strings. Both are read as exact
  decimals.

Unknown keys are a schema error. Duplicate keys are a malicious-payload error.

## Natural-language grammar

`parse_natural` accepts clauses separated by `;`, a newline, or ` and `. Keywords
are case-insensitive.

```text
clause := name ["is"] op number
op     := ">=" | "<=" | "==" | "=" | ">" | "<"
        | "at least" | "at most" | "equal to"
        | "greater than" | "greater than or equal to"
        | "less than" | "less than or equal to"
name   := [A-Za-z_][A-Za-z0-9_]*
number := decimal literal, optionally signed
```

Every variable is `real`. Anything outside this grammar is a `Syntax` error. The
parser never guesses what a sentence meant.

```rust
use tpt_logic_parser::parse_natural;

let clauses = parse_natural("diagnosis_confidence is at least 0.95 and data_origin equal to 1").unwrap();
assert_eq!(clauses.len(), 2);
```

## Errors

`ParseError` has three variants:

| Variant | When |
|---|---|
| `Syntax { offset, message }` | Not well-formed JSON, or not in the natural-language grammar. `offset` is a byte position. |
| `Schema { message }` | Well-formed, but not a valid contract, e.g. an unknown `op` or domain. |
| `MaliciousPayload { reason }` | A structural limit was exceeded, a key was duplicated, or the input looks adversarial. Parsing aborts. |

## Limits

Every limit is in `Limits::DEFAULT` and can be tightened with
`parse_contract_with` or `parse_natural_with`.

| Limit | Default |
|---|---|
| `max_input_bytes` | 64 KiB |
| `max_depth` (nesting of arrays and objects) | 16 |
| `max_items` (array items or object members) | 1024 |
| `max_string_bytes` | 256 |
| `max_number_bytes` | 1100 |
| `max_name_bytes` | 64 |
| `max_terms` (per linear expression) | 256 |
| `max_variables` (declared) | 256 |
| `max_constraints` (per section or prompt) | 1024 |

```rust
use tpt_logic_parser::{parse_contract_with, Limits};

let strict = Limits { max_constraints: 8, ..Limits::DEFAULT };
let result = parse_contract_with(r#"{"requires": [], "ensures": []}"#, &strict);
assert!(result.is_ok());
```

## Relationship to the other crates

`tpt-logic-parser` depends only on `tpt-logic-ast`. The solver does not depend on
the parser. The bridge and the FFI crate use the parser to load contracts.

## Guarantees

- Input is never executed or interpreted beyond the grammar above.
- Strings and numbers borrow from the input. They are not unescaped or converted
  until they are needed.
- Deterministic mutation tests (20,000 cases) run over malformed and adversarial
  inputs.

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [MIT](../LICENSE-MIT) or [Apache-2.0](../LICENSE-APACHE)
at your option.
