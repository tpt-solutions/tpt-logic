# Changelog

All notable changes to `tpt-logic-bridge` are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
this crate uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Initial version. Not yet tagged; the `v0.1.0` tag is a maintainer decision.

### Added

- `MlOutput`: a mock model output, with a confidence variable, an exact
  confidence interval, categorical pairs and a tensor shape.
- `CategoryMap`: maps `(variable, value)` strings to integer codes.
- `formulate`: builds the logical representation of an output against a
  contract. The interval becomes `requires` constraints `v >= lo` and `v <= hi`.
  Categorical values become `variable == code` constraints.
- `gate`: formulates and verifies, returning `Decision::Accept(Proof)` or
  `Decision::Fallback(ContractViolation)`.
- `Formulation`, with a `Display` implementation that prints the observed and
  ensured constraints.
- `load_contract` and `load_contract_file` for `.contract` documents.
- `BridgeError` with `Parse`, `Io`, `UnknownCategory` and `InvalidOutput`.
- The healthcare data-sovereignty wedge, verified end to end at the bridge
  level (`low_confidence_output_is_blocked_end_to_end`).

### Changed

- Thresholds come only from the contract, never from the confidence interval.

### Not yet included

- The `tpt-uir`, `tpt-ml-proven` and `tpt-gpu` integrations. The crate takes
  mock outputs until those upstream locations are confirmed.
- Tensor shapes are validated but not yet converted into constraints.
