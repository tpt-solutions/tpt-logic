//! # tpt-logic-ast
//!
//! The symbolic logic abstract syntax tree shared by every tpt-logic crate:
//! variables, exact linear expressions, comparison constraints and contracts.
//!
//! The crate is `no_std` (it uses `alloc`) and has zero dependencies. All
//! coefficients and constants are exact [`Rational`] values, so the AST never
//! touches floating point. The exact arithmetic lives in [`num`] and is public
//! so that the parser, solver and bridge share one number type.
//!
//! ```
//! use tpt_logic_ast::{Constraint, ComparisonOp, Contract, Domain, LinearExpression, Rational, Variable};
//!
//! let conf = Variable::new("diagnosis_confidence", Domain::Real);
//! // diagnosis_confidence >= 0.95
//! let c1 = Constraint::compare(
//!     LinearExpression::var(conf),
//!     ComparisonOp::GreaterEq,
//!     LinearExpression::constant(Rational::from_decimal_str("0.95").unwrap()),
//! )
//! .labelled("C1");
//! assert_eq!(c1.to_string(), "diagnosis_confidence >= 0.95 [C1]");
//!
//! let contract = Contract { requires: vec![], ensures: vec![c1] };
//! assert_eq!(contract.ensures.len(), 1);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

pub mod num;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

pub use num::{BigInt, BigUint, Rational};

/// The domain a variable ranges over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Domain {
    /// Real numbers (QF_LRA native).
    Real,
    /// Integers. The solver decides them exactly by branch-and-bound; see `tpt-logic-solver`.
    Integer,
    /// Booleans, encoded as the integers 0 and 1.
    Boolean,
}

impl Domain {
    /// Lower-case name used in JSON payloads and `.contract` files.
    pub fn as_str(&self) -> &'static str {
        match self {
            Domain::Real => "real",
            Domain::Integer => "integer",
            Domain::Boolean => "boolean",
        }
    }

    /// Inverse of [`Domain::as_str`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "real" => Some(Domain::Real),
            "integer" => Some(Domain::Integer),
            "boolean" => Some(Domain::Boolean),
            _ => None,
        }
    }
}

/// A variable in the logical space, e.g. `patient_age`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Variable {
    /// Variable name. Two variables are the same variable iff their names match.
    pub name: String,
    /// Domain of the variable.
    pub domain: Domain,
}

impl Variable {
    /// Creates a variable.
    pub fn new(name: impl Into<String>, domain: Domain) -> Self {
        Self {
            name: name.into(),
            domain,
        }
    }
}

/// A linear expression `c1*x1 + ... + cn*xn + constant`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LinearExpression {
    /// Coefficient/variable pairs. Duplicates are allowed until [`LinearExpression::normalized`].
    pub terms: Vec<(Rational, Variable)>,
    /// Constant offset.
    pub constant: Rational,
}

impl LinearExpression {
    /// The constant expression `c`.
    pub fn constant(c: Rational) -> Self {
        Self {
            terms: Vec::new(),
            constant: c,
        }
    }

    /// The expression `1*v`.
    pub fn var(v: Variable) -> Self {
        Self {
            terms: alloc::vec![(Rational::one(), v)],
            constant: Rational::zero(),
        }
    }

    /// Appends the term `coeff * var`.
    pub fn with_term(mut self, coeff: Rational, var: Variable) -> Self {
        self.terms.push((coeff, var));
        self
    }

    /// Sum of two expressions.
    pub fn add(&self, other: &Self) -> Self {
        let mut terms = self.terms.clone();
        terms.extend(other.terms.iter().cloned());
        Self {
            terms,
            constant: self.constant.add(&other.constant),
        }
    }

    /// Difference of two expressions.
    pub fn sub(&self, other: &Self) -> Self {
        let mut terms = self.terms.clone();
        terms.extend(other.terms.iter().map(|(c, v)| (c.neg(), v.clone())));
        Self {
            terms,
            constant: self.constant.sub(&other.constant),
        }
    }

    /// Merges duplicate variables, drops zero coefficients and sorts terms by
    /// variable. The result is canonical for equal linear forms.
    pub fn normalized(&self) -> Self {
        let mut merged: Vec<(Rational, Variable)> = Vec::new();
        let mut sorted = self.terms.clone();
        sorted.sort_by(|a, b| a.1.cmp(&b.1));
        for (coeff, var) in sorted {
            match merged.last_mut() {
                Some((c, v)) if *v == var => *c = c.add(&coeff),
                _ => merged.push((coeff, var)),
            }
        }
        merged.retain(|(c, _)| !c.is_zero());
        Self {
            terms: merged,
            constant: self.constant.clone(),
        }
    }
}

impl fmt::Display for LinearExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let norm = self.normalized();
        let mut first = true;
        for (coeff, var) in &norm.terms {
            let neg = coeff.signum() < 0;
            let mag = if neg { coeff.neg() } else { coeff.clone() };
            if first {
                if neg {
                    write!(f, "-")?;
                }
            } else {
                write!(f, " {} ", if neg { "-" } else { "+" })?;
            }
            if mag.is_one() {
                write!(f, "{}", var.name)?;
            } else {
                write!(f, "{}*{}", fmt_rational(&mag), var.name)?;
            }
            first = false;
        }
        if first {
            write!(f, "{}", fmt_rational(&norm.constant))
        } else if !norm.constant.is_zero() {
            let neg = norm.constant.signum() < 0;
            let mag = if neg {
                norm.constant.neg()
            } else {
                norm.constant.clone()
            };
            write!(f, " {} {}", if neg { "-" } else { "+" }, fmt_rational(&mag))
        } else {
            Ok(())
        }
    }
}

/// Comparison of an expression against zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComparisonOp {
    /// `<`
    LessThan,
    /// `<=`
    LessEq,
    /// `==`
    Equal,
    /// `>=`
    GreaterEq,
    /// `>`
    GreaterThan,
}

impl ComparisonOp {
    /// The operator obtained by multiplying both sides by -1.
    pub fn flipped(self) -> Self {
        match self {
            ComparisonOp::LessThan => ComparisonOp::GreaterThan,
            ComparisonOp::LessEq => ComparisonOp::GreaterEq,
            ComparisonOp::Equal => ComparisonOp::Equal,
            ComparisonOp::GreaterEq => ComparisonOp::LessEq,
            ComparisonOp::GreaterThan => ComparisonOp::LessThan,
        }
    }

    /// Symbol used in display output.
    pub fn symbol(self) -> &'static str {
        match self {
            ComparisonOp::LessThan => "<",
            ComparisonOp::LessEq => "<=",
            ComparisonOp::Equal => "==",
            ComparisonOp::GreaterEq => ">=",
            ComparisonOp::GreaterThan => ">",
        }
    }
}

/// A single constraint `lhs op 0`, with an optional label such as `C1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constraint {
    /// Label used in counter-examples. Empty if unlabelled.
    pub label: String,
    /// Left-hand side, compared against zero.
    pub lhs: LinearExpression,
    /// Comparison operator.
    pub op: ComparisonOp,
}

impl Constraint {
    /// Creates the constraint `lhs op 0`.
    pub fn new(lhs: LinearExpression, op: ComparisonOp) -> Self {
        Self {
            label: String::new(),
            lhs,
            op,
        }
    }

    /// Creates the constraint `left op right`, stored as `(left - right) op 0`.
    pub fn compare(left: LinearExpression, op: ComparisonOp, right: LinearExpression) -> Self {
        Self::new(left.sub(&right), op)
    }

    /// Returns the constraint with the given label.
    pub fn labelled(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
}

impl fmt::Display for Constraint {
    /// Renders as `terms op -constant`, flipping the sign so the leading
    /// coefficient is positive, e.g. `diagnosis_confidence >= 0.95`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let norm = self.lhs.normalized();
        let flip = norm.terms.first().is_some_and(|(c, _)| c.signum() < 0);
        let (expr, op) = if flip {
            (
                LinearExpression {
                    terms: norm
                        .terms
                        .iter()
                        .map(|(c, v)| (c.neg(), v.clone()))
                        .collect(),
                    constant: norm.constant.neg(),
                },
                self.op.flipped(),
            )
        } else {
            (norm, self.op)
        };
        let body = LinearExpression {
            terms: expr.terms.clone(),
            constant: Rational::zero(),
        };
        let rhs = expr.constant.neg();
        write!(f, "{} {} {}", body, op.symbol(), fmt_rational(&rhs))?;
        if !self.label.is_empty() {
            write!(f, " [{}]", self.label)?;
        }
        Ok(())
    }
}

/// The ultimate gate: constraints that must hold before (`requires`) and
/// after (`ensures`) an action.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Contract {
    /// Pre-conditions, e.g. input bounds.
    pub requires: Vec<Constraint>,
    /// Post-conditions, e.g. output confidence threshold.
    pub ensures: Vec<Constraint>,
}

impl Contract {
    /// Every distinct variable mentioned by the contract, in first-seen order.
    pub fn variables(&self) -> Vec<Variable> {
        let mut out: Vec<Variable> = Vec::new();
        for c in self.requires.iter().chain(self.ensures.iter()) {
            for (_, v) in &c.lhs.terms {
                if !out.contains(v) {
                    out.push(v.clone());
                }
            }
        }
        out
    }
}

fn fmt_rational(r: &Rational) -> String {
    match r.to_decimal_string() {
        Some(s) => s,
        None => r.to_string(),
    }
}
