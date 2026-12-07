//! # tpt-logic-solver
//!
//! The verification engine. [`verify`] decides whether a [`Contract`] holds:
//! for every `ensures` constraint `c`, the system `requires ∧ ¬c` must have no
//! solution. Each check is an exact Fourier-Motzkin elimination over rationals,
//! so there is no floating point and no randomness.
//!
//! The answer is always one of these:
//!
//! * `Ok(Proof)`: every ensures constraint is entailed by the requires constraints.
//! * `Err(ContractViolation::Violated { .. })`: a specific constraint fails, with
//!   an exact witness and a plain-language [`ContractViolation::explanation`].
//! * `Err(SolverLimitExceeded)`, `InvalidContract` or `CertificateUnavailable`:
//!   the solver refused to decide. It never returns "maybe".
//!
//! ## Certificates
//!
//! [`verify_certified`] also returns a [`Certificate`] for each proven `ensures`.
//! A certificate is a list of non-negative multipliers over the input
//! inequalities whose sum is a contradiction. [`check_certificate`] verifies it
//! by adding those inequalities up, without running elimination. A proof is
//! then trusted only as far as that small checker is.
//!
//! ## Integer and Boolean domains
//!
//! Integer and Boolean variables are decided exactly by branch-and-bound. The
//! real relaxation is solved first, and fractional values are split with
//! `x <= floor` and `x >= ceil`. Boolean variables are constrained to `[0, 1]`.
//! The search is bounded by a depth limit and the step budget, so it reports
//! `SolverLimitExceeded` rather than guessing.
//!
//! ## Contradictory requires
//!
//! If the `requires` constraints have no solution (over integers where
//! relevant), [`verify`] returns `InvalidContract`. It never proves `ensures`
//! vacuously.
//!
//! ## Counter-example witnesses
//!
//! A violation carries a witness: an exact assignment to every variable of the
//! contract that satisfies `requires ∧ ¬ensures`, with integer and Boolean
//! variables taking integer values. The witness is checked against the original
//! inequalities before it is returned.

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

mod fm;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use fm::{feasible_model, int_model, refute, seal, Budget, Ineq, LimitHit, Model, Prov};
use tpt_logic_ast::{ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational};

/// Resource bounds for one verification run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Maximum number of inequalities alive at once.
    pub max_constraints: usize,
    /// Maximum number of elimination steps and branch nodes across the whole run.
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
    /// Number of elimination steps and branch nodes performed.
    pub steps: u64,
    /// True if the contract has integer or Boolean variables. Those are decided
    /// exactly by branch-and-bound.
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

/// A checkable proof that one `ensures` constraint is entailed.
///
/// `refutations` has one entry for each way `¬ensures` can hold (two for `==`).
/// Each entry lists `(input, multiplier)` pairs with multiplier `> 0`. The input
/// index is a position in this system, in order: the requires inequalities (in
/// contract order), then the domain bounds of Boolean variables, then the
/// inequalities of the negated alternative. Adding the listed inequalities with
/// those multipliers cancels every variable and leaves a contradiction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// Index into `contract.ensures`.
    pub ensures: usize,
    /// One refutation per negation alternative.
    pub refutations: Vec<Vec<(usize, Rational)>>,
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
        /// Always `false`. Counter-examples come from exact search over integer
        /// and Boolean variables. The field is kept for compatibility.
        relaxed: bool,
        /// A model of `requires ∧ ¬ensures[index]`: one exact value per
        /// contract variable, in first-appearance order. Empty only if the
        /// model could not be certified (a solver bug).
        witness: Vec<(String, Rational)>,
    },
    /// The configured size or step bound was reached. The solver did not decide.
    SolverLimitExceeded {
        /// Which bound was hit.
        reason: String,
        /// Steps performed before the bound was hit.
        steps: u64,
    },
    /// The contract is malformed for the solver, or its requires have no solution.
    InvalidContract {
        /// What is wrong.
        reason: String,
    },
    /// The proof holds, but no certificate can be produced for it. This happens
    /// when a refutation needed integer branching, which certificates do not cover.
    CertificateUnavailable {
        /// Why no certificate exists.
        reason: String,
    },
}

impl ContractViolation {
    /// A plain-language account of the outcome. For a violation, it names the
    /// failing constraint and gives the witness that breaks it.
    pub fn explanation(&self) -> String {
        match self {
            ContractViolation::Violated { label, witness, .. } => {
                if witness.is_empty() {
                    return format!("{label} fails: no model could be certified.");
                }
                let assignments: Vec<String> = witness
                    .iter()
                    .map(|(name, value)| format!("{name} = {}", show(value)))
                    .collect();
                format!(
                    "{label} fails: a model with {} satisfies every requires clause and breaks {label}.",
                    assignments.join(", ")
                )
            }
            ContractViolation::SolverLimitExceeded { reason, .. } => {
                format!("undecided: {reason}.")
            }
            ContractViolation::InvalidContract { reason } => format!("rejected: {reason}."),
            ContractViolation::CertificateUnavailable { reason } => {
                format!("proven, but no certificate: {reason}.")
            }
        }
    }
}

impl fmt::Display for ContractViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContractViolation::Violated { label, .. } => write!(f, "ContractViolation({label})"),
            ContractViolation::SolverLimitExceeded { reason, steps } => {
                write!(f, "SolverLimitExceeded after {steps} steps: {reason}")
            }
            ContractViolation::InvalidContract { reason } => {
                write!(f, "InvalidContract: {reason}")
            }
            ContractViolation::CertificateUnavailable { reason } => {
                write!(f, "CertificateUnavailable: {reason}")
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
    run_verification(contract, config, false).map(|(proof, _)| proof)
}

/// Verifies a contract and returns a [`Certificate`] for each proven `ensures`.
pub fn verify_certified(
    contract: &Contract,
) -> Result<(Proof, Vec<Certificate>), ContractViolation> {
    run_verification(contract, &Config::default(), true)
}

/// Checks a certificate against a contract. Only the certificate's arithmetic
/// is trusted: no elimination is run. Returns `true` if every refutation is a
/// valid contradiction.
pub fn check_certificate(contract: &Contract, cert: &Certificate) -> bool {
    let Ok(vars) = VarTable::build(contract.requires.iter().chain(contract.ensures.iter())) else {
        return false;
    };
    let Some(ensure) = contract.ensures.get(cert.ensures) else {
        return false;
    };
    let Ok(base) = base_system(contract, &vars) else {
        return false;
    };
    let Ok(alternatives) = negation_alternatives(ensure, &vars) else {
        return false;
    };
    if cert.refutations.len() != alternatives.len() {
        return false;
    }
    alternatives
        .into_iter()
        .zip(&cert.refutations)
        .all(|(alternative, refutation)| {
            let mut system = base.clone();
            system.extend(alternative);
            refutes(&system, refutation)
        })
}

/// True if the multipliers in `refutation` sum to a contradiction over `system`.
fn refutes(system: &[Ineq], refutation: &[(usize, Rational)]) -> bool {
    let mut seen = BTreeSet::new();
    let mut coeffs: BTreeMap<usize, Rational> = BTreeMap::new();
    let mut constant = Rational::zero();
    let mut strict = false;
    for (index, multiplier) in refutation {
        if multiplier.signum() <= 0 || !seen.insert(*index) {
            return false;
        }
        let Some(ineq) = system.get(*index) else {
            return false;
        };
        for (k, c) in &ineq.coeffs {
            let sum = match coeffs.get(k) {
                Some(existing) => existing.add(&multiplier.mul(c)),
                None => multiplier.mul(c),
            };
            if sum.is_zero() {
                coeffs.remove(k);
            } else {
                coeffs.insert(*k, sum);
            }
        }
        constant = constant.add(&multiplier.mul(&ineq.constant));
        strict |= ineq.strict;
    }
    if !coeffs.is_empty() {
        return false;
    }
    let s = constant.signum();
    s > 0 || (s == 0 && strict)
}

/// Outcome of checking one negation alternative.
enum Alternative {
    /// No solution. The certificate is present when one was requested and exists.
    Refuted(Option<Prov>),
    /// A solution, which is a counter-example.
    Model(BTreeMap<usize, Rational>),
}

fn run_verification(
    contract: &Contract,
    config: &Config,
    certify: bool,
) -> Result<(Proof, Vec<Certificate>), ContractViolation> {
    let vars = VarTable::build(contract.requires.iter().chain(contract.ensures.iter()))?;
    let ints = vars.integral();
    let mut base = base_system(contract, &vars)?;
    seal(&mut base);

    let mut budget = Budget {
        steps: 0,
        max_steps: config.max_steps,
        max_constraints: config.max_constraints,
    };
    match int_model(&base, &ints, &mut budget, 0) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err(ContractViolation::InvalidContract {
                reason: "requires are unsatisfiable".into(),
            })
        }
        Err(hit) => return Err(limit_violation(hit, &budget)),
    }

    let mut proven = Vec::new();
    let mut certificates = Vec::new();
    for (index, ensure) in contract.ensures.iter().enumerate() {
        let mut refutations: Vec<Option<Prov>> = Vec::new();
        let mut counter_model = None;
        for alternative in negation_alternatives(ensure, &vars)? {
            let mut system = base.clone();
            system.extend(alternative);
            seal(&mut system);
            match check_alternative(&system, &ints, &mut budget, certify) {
                Ok(Alternative::Refuted(certificate)) => refutations.push(certificate),
                Ok(Alternative::Model(model)) => {
                    counter_model = Some(model);
                    break;
                }
                Err(hit) => return Err(limit_violation(hit, &budget)),
            }
        }
        if let Some(model) = counter_model {
            return Err(ContractViolation::Violated {
                index,
                label: label_of(ensure, index),
                relaxed: false,
                witness: vars.named(&model),
            });
        }
        if certify {
            let mut certified = Vec::new();
            for refutation in refutations {
                match refutation {
                    Some(prov) => certified.push(prov),
                    None => {
                        return Err(ContractViolation::CertificateUnavailable {
                            reason: format!(
                                "refuting {} needed integer branching",
                                label_of(ensure, index)
                            ),
                        })
                    }
                }
            }
            certificates.push(Certificate {
                ensures: index,
                refutations: certified,
            });
        }
        proven.push(index);
    }
    Ok((
        Proof {
            proven,
            steps: budget.steps,
            relaxed: vars.relaxed(),
        },
        certificates,
    ))
}

/// Decides one negation alternative. The system must already be sealed.
fn check_alternative(
    system: &[Ineq],
    ints: &[usize],
    budget: &mut Budget,
    certify: bool,
) -> Result<Alternative, LimitHit> {
    if certify || !ints.is_empty() {
        if let Some(prov) = refute(system.to_vec(), budget)? {
            return Ok(Alternative::Refuted(Some(prov)));
        }
    }
    if ints.is_empty() {
        return match feasible_model(system, budget)? {
            Model::Infeasible => Ok(Alternative::Refuted(None)),
            Model::Uncertified => Err(LimitHit("internal: model could not be certified")),
            Model::Certified(model) => Ok(Alternative::Model(model)),
        };
    }
    match int_model(system, ints, budget, 0)? {
        None => Ok(Alternative::Refuted(None)),
        Some(model) => Ok(Alternative::Model(model)),
    }
}

fn base_system(contract: &Contract, vars: &VarTable) -> Result<Vec<Ineq>, ContractViolation> {
    let mut base = Vec::new();
    for c in &contract.requires {
        base.extend(to_ineqs(&c.lhs, c.op, vars)?);
    }
    base.extend(vars.domain_bounds());
    Ok(base)
}

fn limit_violation(hit: LimitHit, budget: &Budget) -> ContractViolation {
    ContractViolation::SolverLimitExceeded {
        reason: hit.0.into(),
        steps: budget.steps,
    }
}

/// Decides whether a set of constraints has a common solution, with integer and
/// Boolean variables decided exactly.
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
    seal(&mut system);
    let mut budget = Budget {
        steps: 0,
        max_steps: config.max_steps,
        max_constraints: config.max_constraints,
    };
    int_model(&system, &vars.integral(), &mut budget, 0)
        .map(|model| model.is_some())
        .map_err(|hit| limit_violation(hit, &budget))
}

fn label_of(c: &Constraint, index: usize) -> String {
    if c.label.is_empty() {
        format!("ensures[{index}]")
    } else {
        c.label.clone()
    }
}

/// Formats a value as a decimal when it has one, otherwise as a fraction.
fn show(r: &Rational) -> String {
    r.to_decimal_string().unwrap_or_else(|| r.to_string())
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

    /// Indices of the variables that must take integer values.
    fn integral(&self) -> Vec<usize> {
        self.order
            .iter()
            .enumerate()
            .filter(|(_, d)| matches!(d, Domain::Integer | Domain::Boolean))
            .map(|(i, _)| i)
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
        !self.integral().is_empty()
    }

    fn domain_bounds(&self) -> Vec<Ineq> {
        let mut out = Vec::new();
        for (i, d) in self.order.iter().enumerate() {
            if *d == Domain::Boolean {
                // -x <= 0 and x - 1 <= 0
                out.push(Ineq::new(
                    [(i, Rational::from_i64(-1))].into_iter().collect(),
                    Rational::zero(),
                    false,
                ));
                out.push(Ineq::new(
                    [(i, Rational::one())].into_iter().collect(),
                    Rational::from_i64(-1),
                    false,
                ));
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
    let base = Ineq::new(coeffs, norm.constant.clone(), false);
    let negated = |i: &Ineq| {
        Ineq::new(
            i.coeffs.iter().map(|(k, c)| (*k, c.neg())).collect(),
            i.constant.neg(),
            i.strict,
        )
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
