//! # tpt-logic-solver
//!
//! The verification engine. [`verify`] decides whether a [`Contract`] holds:
//! for every `ensures` constraint `c`, the system `requires ∧ ¬c` must be
//! unsatisfiable. Each check is an exact Fourier-Motzkin elimination over
//! rationals, so there is no floating point and no randomness.
//!
//! The answer is always one of three things:
//!
//! * `Ok(Proof)`: every ensures constraint is entailed by the requires constraints.
//! * `Err(ContractViolation::Violated { .. })`: a specific constraint fails.
//! * `Err(ContractViolation::SolverLimitExceeded { .. })` or `InvalidContract`:
//!   the solver refused to decide. It never returns "maybe".
//!
//! ## Integer and Boolean domains
//!
//! The engine decides QF_LRA. Integer variables are handled by a real
//! relaxation, and Boolean variables are constrained to `[0, 1]`. A relaxation
//! proof is sound: if the relaxed system is infeasible, so is the integer one.
//! A relaxed counter-example may be spurious, so it is reported with
//! `relaxed: true`. Branch-and-bound is not implemented.
//!
//! ## Contradictory requires
//!
//! If the `requires` constraints are themselves unsatisfiable, [`verify`]
//! returns `InvalidContract`. It never proves `ensures` vacuously.
//!
//! ## Counter-example witnesses
//!
//! A violation carries a witness: an exact rational assignment to every
//! variable of the contract that satisfies `requires ∧ ¬ensures`. The witness
//! is checked against the original inequalities before it is returned. For a
//! relaxed contract the witness is a real model, which is not necessarily an
//! integer or Boolean one.

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

mod fm;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use fm::{feasible, feasible_model, Budget, Ineq, LimitHit, Model};
use tpt_logic_ast::{ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational};

/// Resource bounds for one verification run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Maximum number of inequalities alive at once.
    pub max_constraints: usize,
    /// Maximum number of pairwise combinations across the whole run.
    pub max_steps: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_constraints: 4096,
            max_steps: 1_000_000,
        }
    }
}

/// A successful verification. Contains no floating-point data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    /// Indices into `contract.ensures` that were proven, in order.
    pub proven: Vec<usize>,
    /// Number of elimination steps performed.
    pub steps: u64,
    /// True if an integer or Boolean variable was handled by real relaxation.
    pub relaxed: bool,
}

impl Proof {
    /// Canonical big-endian encoding. Equal inputs give equal bytes on every platform.
    ///
    /// Layout: version `1` (u8), relaxed flag (u8), steps (u64), count (u32),
    /// then each proven index (u32).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(14 + 4 * self.proven.len());
        out.push(1);
        out.push(self.relaxed as u8);
        out.extend_from_slice(&self.steps.to_be_bytes());
        out.extend_from_slice(&(self.proven.len() as u32).to_be_bytes());
        for &i in &self.proven {
            out.extend_from_slice(&(i as u32).to_be_bytes());
        }
        out
    }
}

/// Why verification did not succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContractViolation {
    /// A specific `ensures` constraint is not entailed. `index` is its position
    /// in `contract.ensures`; `label` is its label (or `ensures[i]`).
    Violated {
        /// Position of the failing constraint in `ensures`.
        index: usize,
        /// Label of the failing constraint, e.g. `C1`.
        label: String,
        /// True if the counter-example came from a real relaxation of integer or Boolean variables.
        relaxed: bool,
        /// A model of `requires ∧ ¬ensures[index]`: one exact value per
        /// contract variable, in first-appearance order. Empty if the model
        /// could not be certified (this indicates a solver bug).
        witness: Vec<(String, Rational)>,
    },
    /// The configured size or step bound was reached. The solver did not decide.
    SolverLimitExceeded {
        /// Which bound was hit.
        reason: String,
        /// Steps performed before the bound was hit.
        steps: u64,
    },
    /// The contract is malformed for the solver, e.g. one name with two domains.
    InvalidContract {
        /// What is wrong.
        reason: String,
    },
}

impl fmt::Display for ContractViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContractViolation::Violated { label, relaxed, .. } => {
                write!(f, "ContractViolation({label})")?;
                if *relaxed {
                    write!(f, " [relaxed integer/boolean domain]")?;
                }
                Ok(())
            }
            ContractViolation::SolverLimitExceeded { reason, steps } => {
                write!(f, "SolverLimitExceeded after {steps} steps: {reason}")
            }
            ContractViolation::InvalidContract { reason } => {
                write!(f, "InvalidContract: {reason}")
            }
        }
    }
}

/// Verifies a contract with the default [`Config`].
pub fn verify(contract: &Contract) -> Result<Proof, ContractViolation> {
    verify_with(contract, &Config::default())
}

/// Verifies a contract with explicit bounds.
pub fn verify_with(contract: &Contract, config: &Config) -> Result<Proof, ContractViolation> {
    let vars = VarTable::build(contract.requires.iter().chain(contract.ensures.iter()))?;
    let mut base = Vec::new();
    for c in &contract.requires {
        base.extend(to_ineqs(&c.lhs, c.op, &vars)?);
    }
    base.extend(vars.domain_bounds());

    let mut budget = Budget {
        steps: 0,
        max_steps: config.max_steps,
        max_constraints: config.max_constraints,
    };
    match feasible(base.clone(), &mut budget) {
        Ok(true) => {}
        Ok(false) => {
            return Err(ContractViolation::InvalidContract {
                reason: "requires are unsatisfiable".into(),
            })
        }
        Err(hit) => return Err(limit_violation(hit, &budget)),
    }

    let mut proven = Vec::new();
    for (index, ensure) in contract.ensures.iter().enumerate() {
        let mut witness = None;
        for alternative in negation_alternatives(ensure, &vars)? {
            let mut system = base.clone();
            system.extend(alternative);
            match feasible_model(&system, &mut budget) {
                Ok(Model::Certified(model)) => {
                    witness = Some(vars.named(&model));
                    break;
                }
                Ok(Model::Uncertified) => {
                    witness = Some(Vec::new());
                    break;
                }
                Ok(Model::Infeasible) => {}
                Err(hit) => return Err(limit_violation(hit, &budget)),
            }
        }
        if let Some(witness) = witness {
            return Err(ContractViolation::Violated {
                index,
                label: label_of(ensure, index),
                relaxed: vars.relaxed(),
                witness,
            });
        }
        proven.push(index);
    }
    Ok(Proof {
        proven,
        steps: budget.steps,
        relaxed: vars.relaxed(),
    })
}

fn limit_violation(hit: LimitHit, budget: &Budget) -> ContractViolation {
    ContractViolation::SolverLimitExceeded {
        reason: hit.0.into(),
        steps: budget.steps,
    }
}

/// Decides whether a set of constraints has a common real solution (with the
/// same integer/Boolean handling as [`verify`]).
pub fn is_satisfiable(
    constraints: &[Constraint],
    config: &Config,
) -> Result<bool, ContractViolation> {
    let vars = VarTable::build(constraints.iter())?;
    let mut system = Vec::new();
    for c in constraints {
        system.extend(to_ineqs(&c.lhs, c.op, &vars)?);
    }
    system.extend(vars.domain_bounds());
    let mut budget = Budget {
        steps: 0,
        max_steps: config.max_steps,
        max_constraints: config.max_constraints,
    };
    feasible(system, &mut budget).map_err(|hit| limit_violation(hit, &budget))
}

fn label_of(c: &Constraint, index: usize) -> String {
    if c.label.is_empty() {
        format!("ensures[{index}]")
    } else {
        c.label.clone()
    }
}

/// Variable names mapped to solver indices, with their domains.
struct VarTable {
    index: BTreeMap<String, (usize, Domain)>,
    names: Vec<String>,
    order: Vec<Domain>,
}

impl VarTable {
    fn build<'a>(
        constraints: impl Iterator<Item = &'a Constraint>,
    ) -> Result<Self, ContractViolation> {
        let mut index: BTreeMap<String, (usize, Domain)> = BTreeMap::new();
        let mut names = Vec::new();
        let mut order = Vec::new();
        for c in constraints {
            for (_, v) in &c.lhs.terms {
                match index.get(&v.name) {
                    Some((_, d)) if *d != v.domain => {
                        return Err(ContractViolation::InvalidContract {
                            reason: format!(
                                "variable {:?} used with domains {} and {}",
                                v.name,
                                d.as_str(),
                                v.domain.as_str()
                            ),
                        })
                    }
                    Some(_) => {}
                    None => {
                        index.insert(v.name.clone(), (order.len(), v.domain));
                        names.push(v.name.clone());
                        order.push(v.domain);
                    }
                }
            }
        }
        Ok(Self {
            index,
            names,
            order,
        })
    }

    /// Pairs a model with variable names. Variables missing from the model
    /// are unconstrained and take the value zero.
    fn named(&self, model: &BTreeMap<usize, Rational>) -> Vec<(String, Rational)> {
        self.names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let value = model.get(&i).cloned().unwrap_or_else(Rational::zero);
                (name.clone(), value)
            })
            .collect()
    }

    fn lookup(&self, name: &str) -> Result<usize, ContractViolation> {
        self.index
            .get(name)
            .map(|(i, _)| *i)
            .ok_or_else(|| ContractViolation::InvalidContract {
                reason: format!("unknown variable {name:?}"),
            })
    }

    fn relaxed(&self) -> bool {
        self.order
            .iter()
            .any(|d| matches!(d, Domain::Integer | Domain::Boolean))
    }

    fn domain_bounds(&self) -> Vec<Ineq> {
        let mut out = Vec::new();
        for (i, d) in self.order.iter().enumerate() {
            if *d == Domain::Boolean {
                // -x <= 0 and x - 1 <= 0
                out.push(Ineq {
                    coeffs: [(i, Rational::from_i64(-1))].into_iter().collect(),
                    constant: Rational::zero(),
                    strict: false,
                });
                out.push(Ineq {
                    coeffs: [(i, Rational::one())].into_iter().collect(),
                    constant: Rational::from_i64(-1),
                    strict: false,
                });
            }
        }
        out
    }
}

/// Converts `expr op 0` into inequalities.
fn to_ineqs(
    expr: &LinearExpression,
    op: ComparisonOp,
    vars: &VarTable,
) -> Result<Vec<Ineq>, ContractViolation> {
    let norm = expr.normalized();
    let mut coeffs: BTreeMap<usize, Rational> = BTreeMap::new();
    for (c, v) in &norm.terms {
        coeffs.insert(vars.lookup(&v.name)?, c.clone());
    }
    let base = Ineq {
        coeffs,
        constant: norm.constant.clone(),
        strict: false,
    };
    let negated = |i: &Ineq| Ineq {
        coeffs: i.coeffs.iter().map(|(k, c)| (*k, c.neg())).collect(),
        constant: i.constant.neg(),
        strict: i.strict,
    };
    Ok(match op {
        ComparisonOp::LessEq => alloc::vec![base],
        ComparisonOp::LessThan => alloc::vec![Ineq {
            strict: true,
            ..base
        }],
        ComparisonOp::GreaterEq => alloc::vec![negated(&base)],
        ComparisonOp::GreaterThan => alloc::vec![Ineq {
            strict: true,
            ..negated(&base)
        }],
        ComparisonOp::Equal => alloc::vec![negated(&base), base],
    })
}

/// The ways `¬c` can hold: one alternative for each strict/non-strict flip,
/// and two for `==` (`<` or `>`).
fn negation_alternatives(
    c: &Constraint,
    vars: &VarTable,
) -> Result<Vec<Vec<Ineq>>, ContractViolation> {
    let alternatives: &[ComparisonOp] = match c.op {
        ComparisonOp::LessThan => &[ComparisonOp::GreaterEq],
        ComparisonOp::LessEq => &[ComparisonOp::GreaterThan],
        ComparisonOp::GreaterEq => &[ComparisonOp::LessThan],
        ComparisonOp::GreaterThan => &[ComparisonOp::LessEq],
        ComparisonOp::Equal => &[ComparisonOp::LessThan, ComparisonOp::GreaterThan],
    };
    alternatives
        .iter()
        .map(|op| to_ineqs(&c.lhs, *op, vars))
        .collect()
}
