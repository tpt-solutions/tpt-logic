//! # tpt-logic-bridge
//!
//! The glue between the stochastic ML stack and the deterministic logic stack.
//!
//! The bridge takes what an inference produced (a tensor shape, a confidence
//! interval, categorical outputs), turns it into QF_LRA constraints, loads a
//! `.contract` file, and asks [`tpt_logic_solver`] whether the contract's
//! `ensures` follow from what the model actually guaranteed.
//!
//! ## Confidence mapping
//!
//! The observed interval `[lower, upper]` becomes two `requires` constraints,
//! `output >= lower` and `output <= upper`. The threshold comes only from the
//! contract. For example, an interval of `[0.92, 0.98]` against `C1:
//! diagnosis_confidence >= 0.95` is a violation, because the model does not
//! guarantee 0.95.
//!
//! ## Categorical mapping
//!
//! String outputs are mapped to integer codes through a [`CategoryMap`] and
//! become equality `requires` constraints, e.g. `data_origin == 1`.
//!
//! ## Not yet connected
//!
//! The tpt-uir, tpt-ml-proven and tpt-gpu integrations are not in this crate.
//! Tensor metadata enters through [`MlOutput`], which is the mock input the
//! tests use.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use tpt_logic_ast::{
    ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable,
};
use tpt_logic_parser::ParseError;
use tpt_logic_solver::{verify, ContractViolation, Proof};

/// Shape and numerical bounds of one model output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MlOutput {
    /// Name of the variable the confidence refers to, e.g. `diagnosis_confidence`.
    pub confidence_variable: String,
    /// Lower end of the confidence interval, exact.
    pub confidence_lower: Rational,
    /// Upper end of the confidence interval, exact.
    pub confidence_upper: Rational,
    /// Categorical outputs, `(variable, value)`, e.g. `("data_origin", "NZ_SOUTH_ISLAND")`.
    pub categorical: Vec<(String, String)>,
    /// Tensor shape of the output that produced these values. Every dimension must be positive.
    pub shape: Vec<usize>,
}

/// Maps categorical string values to integer codes, per variable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CategoryMap {
    codes: BTreeMap<String, BTreeMap<String, i64>>,
}

impl CategoryMap {
    /// Creates an empty map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `value` as `code` for `variable`.
    pub fn insert(&mut self, variable: &str, value: &str, code: i64) -> &mut Self {
        self.codes
            .entry(variable.to_string())
            .or_default()
            .insert(value.to_string(), code);
        self
    }

    /// The integer code for a value, if registered.
    pub fn code(&self, variable: &str, value: &str) -> Option<i64> {
        self.codes.get(variable)?.get(value).copied()
    }
}

/// Errors raised while building constraints or loading contracts.
#[derive(Debug)]
pub enum BridgeError {
    /// A `.contract` document failed to parse.
    Parse(ParseError),
    /// Reading a `.contract` file failed.
    Io(std::io::Error),
    /// A categorical value has no code in the [`CategoryMap`].
    UnknownCategory {
        /// The variable the value was given for.
        variable: String,
        /// The value that is not registered.
        value: String,
    },
    /// The tensor shape or confidence interval is not usable.
    InvalidOutput(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BridgeError::Parse(e) => write!(f, "contract parse failed: {e}"),
            BridgeError::Io(e) => write!(f, "contract read failed: {e}"),
            BridgeError::UnknownCategory { variable, value } => {
                write!(f, "no code registered for {variable} = {value:?}")
            }
            BridgeError::InvalidOutput(msg) => write!(f, "invalid model output: {msg}"),
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<ParseError> for BridgeError {
    fn from(e: ParseError) -> Self {
        BridgeError::Parse(e)
    }
}

/// The logical representation of one inference, ready for verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formulation {
    /// Constraints the model output guarantees. These are used as `requires`.
    pub observed: Vec<Constraint>,
    /// The contract's `ensures`, checked against `observed`.
    pub contract: Contract,
}

impl fmt::Display for Formulation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "observed:")?;
        for c in &self.observed {
            writeln!(f, "  {c}")?;
        }
        writeln!(f, "ensures:")?;
        for c in &self.contract.ensures {
            writeln!(f, "  {c}")?;
        }
        Ok(())
    }
}

/// The gate's decision for one inference.
#[derive(Debug)]
pub enum Decision {
    /// The contract is proven; the inference result may be used.
    Accept(Proof),
    /// The contract is not proven; drop the result and fall back (e.g. to a human).
    Fallback(ContractViolation),
}

/// Builds the logical representation of a model output against a contract.
pub fn formulate(
    output: &MlOutput,
    contract: &Contract,
    categories: &CategoryMap,
) -> Result<Formulation, BridgeError> {
    if output.shape.is_empty() || output.shape.contains(&0) {
        return Err(BridgeError::InvalidOutput(
            "tensor shape must be non-empty with positive dimensions".to_string(),
        ));
    }
    if output.confidence_lower > output.confidence_upper {
        return Err(BridgeError::InvalidOutput(
            "confidence interval lower bound exceeds upper bound".to_string(),
        ));
    }

    let conf = Variable::new(output.confidence_variable.clone(), Domain::Real);
    let mut observed = vec![
        Constraint::compare(
            LinearExpression::var(conf.clone()),
            ComparisonOp::GreaterEq,
            LinearExpression::constant(output.confidence_lower.clone()),
        ),
        Constraint::compare(
            LinearExpression::var(conf),
            ComparisonOp::LessEq,
            LinearExpression::constant(output.confidence_upper.clone()),
        ),
    ];

    for (variable, value) in &output.categorical {
        let code =
            categories
                .code(variable, value)
                .ok_or_else(|| BridgeError::UnknownCategory {
                    variable: variable.clone(),
                    value: value.clone(),
                })?;
        observed.push(Constraint::compare(
            LinearExpression::var(Variable::new(variable.clone(), Domain::Integer)),
            ComparisonOp::Equal,
            LinearExpression::constant(Rational::from_i64(code)),
        ));
    }

    Ok(Formulation {
        observed,
        contract: contract.clone(),
    })
}

/// The gate: accept the inference only if the contract is proven.
pub fn gate(
    output: &MlOutput,
    contract: &Contract,
    categories: &CategoryMap,
) -> Result<Decision, BridgeError> {
    let f = formulate(output, contract, categories)?;
    let full = Contract {
        requires: f.observed,
        ensures: f.contract.ensures,
    };
    Ok(match verify(&full) {
        Ok(proof) => Decision::Accept(proof),
        Err(violation) => Decision::Fallback(violation),
    })
}

/// Parses a `.contract` document.
pub fn load_contract(src: &str) -> Result<Contract, BridgeError> {
    Ok(tpt_logic_parser::parse_contract(src)?)
}

/// Reads and parses a `.contract` file.
pub fn load_contract_file(path: impl AsRef<Path>) -> Result<Contract, BridgeError> {
    let text = std::fs::read_to_string(path).map_err(BridgeError::Io)?;
    load_contract(&text)
}

/// The README, compiled as doctests so its examples cannot drift from the API.
/// Only built when running `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../README.md")]
pub struct ReadmeDoctests;
