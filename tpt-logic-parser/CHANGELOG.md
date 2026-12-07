# Changelog

All notable changes to `tpt-logic-parser` are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
this crate uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Initial version. Not yet tagged; the `v0.1.0` tag is a maintainer decision.

### Added

- `parse_contract` and `parse_contract_with`: parse a JSON `.contract` document
  into a `tpt_logic_ast::Contract`.
- `parse_natural` and `parse_natural_with`: parse the rule-based
  natural-language grammar (`name [is] <op> number`, clauses separated by `;`,
  newline or ` and `).
- Hand-written, zero-copy JSON tokeniser. Numbers are kept as source text and
  read as exact decimals. No `serde_json`.
- `ParseError` with `Syntax`, `Schema` and `MaliciousPayload` variants.
- `Limits` with `Limits::DEFAULT`: input size, nesting depth, item count, string
  and number length, name length, terms, declared variables and constraints.
- Duplicate-key detection and control-character rejection.
- Deterministic mutation tests (20,000 cases) over malformed and adversarial input.

### Security

- Input that exceeds a structural limit, duplicates a key or declares a variable
  twice is rejected with `MaliciousPayload`, and parsing aborts.
