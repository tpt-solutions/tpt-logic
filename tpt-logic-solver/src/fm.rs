//! Exact Fourier-Motzkin elimination over linear inequalities with rational
//! coefficients, with provenance for certificates and an integer search.
//!
//! An [`Ineq`] means `sum(coeffs[i] * x_i) + constant < 0` when `strict`, and
//! `<= 0` otherwise. Coefficients are kept non-zero and keyed by variable index,
//! so every step is deterministic.
//!
//! Each inequality also carries a provenance: a sparse, non-negative combination
//! of the input inequalities that yields it exactly. A contradiction therefore
//! comes with a Farkas-style certificate.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use tpt_logic_ast::{BigInt, BigUint, Rational};

/// Sparse non-negative combination of sealed input inequalities, sorted by index.
pub(crate) type Prov = Vec<(usize, Rational)>;

/// A linear inequality `sum(c_i x_i) + constant (< | <=) 0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ineq {
    pub coeffs: BTreeMap<usize, Rational>,
    pub constant: Rational,
    pub strict: bool,
    /// How this inequality is derived from the sealed input system.
    pub prov: Prov,
}

impl Ineq {
    /// A new input inequality. Call [`seal`] on the full system before solving.
    pub fn new(coeffs: BTreeMap<usize, Rational>, constant: Rational, strict: bool) -> Self {
        Self {
            coeffs,
            constant,
            strict,
            prov: Vec::new(),
        }
    }
}

/// Gives each input inequality of `system` its own index as provenance.
pub(crate) fn seal(system: &mut [Ineq]) {
    for (i, ineq) in system.iter_mut().enumerate() {
        ineq.prov = alloc::vec![(i, Rational::one())];
    }
}

/// Work budget shared across one verification run.
#[derive(Debug)]
pub(crate) struct Budget {
    pub steps: u64,
    pub max_steps: u64,
    pub max_constraints: usize,
}

/// Returned when the budget is exhausted; the caller reports it as
/// `SolverLimitExceeded`. The solver never answers "maybe".
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LimitHit(pub &'static str);

/// Deepest integer branching the search will explore.
pub(crate) const MAX_BRANCH_DEPTH: u32 = 64;

/// True when a constant-only inequality `c (< | <=) 0` holds.
fn holds(constant: &Rational, strict: bool) -> bool {
    let s = constant.signum();
    s < 0 || (s == 0 && !strict)
}

/// The system in force just before each elimination, with the variable eliminated.
type Trace = Vec<(usize, Vec<Ineq>)>;

/// Returns a certificate of infeasibility, or `None` if the system is feasible.
pub(crate) fn refute(system: Vec<Ineq>, budget: &mut Budget) -> Result<Option<Prov>, LimitHit> {
    run(system, budget, None)
}

/// Result of [`feasible_model`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Model {
    /// The system has no real solution.
    Infeasible,
    /// The system is feasible, but the model built from the trace failed its
    /// own check. This is a solver bug.
    Uncertified,
    /// A model: an exact value for each variable index that the trace mentions.
    /// Indices absent from the map are unconstrained and may take any value.
    /// Checked against every input inequality.
    Certified(BTreeMap<usize, Rational>),
}

/// Decides feasibility and, when feasible, builds a model by back-substitution
/// through the elimination trace.
pub(crate) fn feasible_model(system: &[Ineq], budget: &mut Budget) -> Result<Model, LimitHit> {
    let mut trace = Trace::new();
    if run(system.to_vec(), budget, Some(&mut trace))?.is_some() {
        return Ok(Model::Infeasible);
    }
    let mut values: BTreeMap<usize, Rational> = BTreeMap::new();
    // Variables are assigned in reverse elimination order, so every variable
    // that appears in a stage is already fixed when that stage is solved.
    for (var, stage) in trace.iter().rev() {
        match pick_value(*var, stage, &values) {
            Some(v) => {
                values.insert(*var, v);
            }
            None => return Ok(Model::Uncertified),
        }
    }
    if system.iter().all(|i| holds_at(i, &values)) {
        Ok(Model::Certified(values))
    } else {
        Ok(Model::Uncertified)
    }
}

/// Searches for an integer model of `system`. Variables in `ints` (Integer and
/// Boolean) must take integer values. Each fractional value is split into
/// `x <= floor` and `x >= ceil`.
///
/// * `Ok(None)`: no integer model exists.
/// * `Ok(Some(values))`: an integer model, certified against `system`.
pub(crate) fn int_model(
    system: &[Ineq],
    ints: &[usize],
    budget: &mut Budget,
    depth: u32,
) -> Result<Option<BTreeMap<usize, Rational>>, LimitHit> {
    let values = match feasible_model(system, budget)? {
        Model::Infeasible => return Ok(None),
        Model::Uncertified => return Err(LimitHit("internal: model could not be certified")),
        Model::Certified(values) => values,
    };
    let fractional = ints.iter().find_map(|&v| {
        let q = values.get(&v).cloned().unwrap_or_else(Rational::zero);
        if q.denominator().is_one() {
            None
        } else {
            Some((v, q))
        }
    });
    let Some((var, q)) = fractional else {
        return Ok(Some(values));
    };
    if depth >= MAX_BRANCH_DEPTH {
        return Err(LimitHit("branch-and-bound depth limit exceeded"));
    }
    // Each branch child counts as one step; the root call does not.
    for _ in 0..2 {
        budget.steps += 1;
        if budget.steps > budget.max_steps {
            return Err(LimitHit("step count exceeded the configured limit"));
        }
    }
    // x - floor(q) <= 0
    let mut below = system.to_vec();
    below.push(Ineq::new(
        [(var, Rational::one())].into_iter().collect(),
        floor(&q).neg(),
        false,
    ));
    if let Some(found) = int_model(&below, ints, budget, depth + 1)? {
        return Ok(Some(found));
    }
    // ceil(q) - x <= 0
    let mut above = system.to_vec();
    above.push(Ineq::new(
        [(var, Rational::from_i64(-1))].into_iter().collect(),
        ceil(&q),
        false,
    ));
    int_model(&above, ints, budget, depth + 1)
}

/// Greatest integer not above `q`.
fn floor(q: &Rational) -> Rational {
    let (qt, r) = q.numerator().magnitude().divrem(q.denominator());
    let magnitude = if q.numerator().is_negative() && !r.is_zero() {
        // Rounding towards minus infinity for a negative value.
        qt.add(&BigUint::one())
    } else {
        qt
    };
    integer(magnitude, q.numerator().is_negative())
}

/// Least integer not below `q`.
fn ceil(q: &Rational) -> Rational {
    let (qt, r) = q.numerator().magnitude().divrem(q.denominator());
    let magnitude = if !q.numerator().is_negative() && !r.is_zero() {
        qt.add(&BigUint::one())
    } else {
        qt
    };
    integer(magnitude, q.numerator().is_negative())
}

fn integer(magnitude: BigUint, negative: bool) -> Rational {
    let mag = BigInt::from_biguint(magnitude);
    let num = if negative { mag.neg() } else { mag };
    Rational::new(num, BigUint::one())
}

/// Runs elimination. Returns `Some(certificate)` if infeasible.
fn run(
    mut system: Vec<Ineq>,
    budget: &mut Budget,
    mut trace: Option<&mut Trace>,
) -> Result<Option<Prov>, LimitHit> {
    loop {
        if let Err(certificate) = simplify(&mut system) {
            return Ok(Some(certificate));
        }
        if system.len() > budget.max_constraints {
            return Err(LimitHit("constraint count exceeded the configured limit"));
        }
        let Some(var) = choose_variable(&system) else {
            // Only constant inequalities remain, and all of them hold.
            return Ok(None);
        };
        if let Some(t) = &mut trace {
            t.push((var, system.clone()));
        }
        system = eliminate(system, var, budget)?;
    }
}

/// Chooses a value for `var` that satisfies every inequality of one stage,
/// given the values already chosen for the later-eliminated variables.
///
/// A variable absent from `values` appears in no later stage. Its value does
/// not matter for the projection, so it counts as zero here; the final check
/// in [`feasible_model`] catches any mistake.
fn pick_value(var: usize, stage: &[Ineq], values: &BTreeMap<usize, Rational>) -> Option<Rational> {
    let mut lower: Option<(Rational, bool)> = None;
    let mut upper: Option<(Rational, bool)> = None;
    for ineq in stage {
        let Some(a) = ineq.coeffs.get(&var) else {
            continue;
        };
        // a*x + rest (< | <=) 0, so x is bounded by -rest / a.
        let mut rest = ineq.constant.clone();
        for (k, c) in &ineq.coeffs {
            if *k != var {
                let v = values.get(k).cloned().unwrap_or_else(Rational::zero);
                rest = rest.add(&c.mul(&v));
            }
        }
        let bound = rest.neg().div(a);
        if a.signum() > 0 {
            tighten(&mut upper, (bound, ineq.strict), true);
        } else {
            tighten(&mut lower, (bound, ineq.strict), false);
        }
    }
    let one = Rational::one();
    match (lower, upper) {
        (None, None) => Some(Rational::zero()),
        (Some((l, strict)), None) => Some(if strict { l.add(&one) } else { l }),
        (None, Some((u, strict))) => Some(if strict { u.sub(&one) } else { u }),
        (Some((l, ls)), Some((u, us))) => {
            if l < u {
                // The midpoint lies strictly inside, so both strictness flags hold.
                Some(l.add(&u).div(&Rational::from_i64(2)))
            } else if l == u && !ls && !us {
                Some(l)
            } else {
                None
            }
        }
    }
}

/// Keeps the tightest bound: the smallest upper bound, or the largest lower
/// bound. At equal values a strict bound is tighter.
fn tighten(slot: &mut Option<(Rational, bool)>, (v, strict): (Rational, bool), upper: bool) {
    match slot {
        None => *slot = Some((v, strict)),
        Some((cur, cur_strict)) => {
            let better = if upper { v < *cur } else { v > *cur };
            if better {
                *cur = v;
                *cur_strict = strict;
            } else if v == *cur {
                *cur_strict |= strict;
            }
        }
    }
}

/// Evaluates one inequality at a model. Missing variables count as zero.
fn holds_at(ineq: &Ineq, values: &BTreeMap<usize, Rational>) -> bool {
    let mut sum = ineq.constant.clone();
    for (k, c) in &ineq.coeffs {
        let v = values.get(k).cloned().unwrap_or_else(Rational::zero);
        sum = sum.add(&c.mul(&v));
    }
    holds(&sum, ineq.strict)
}

/// Drops trivially true inequalities, removes duplicates keeping the tightest
/// bound per coefficient vector, and reports constant contradictions.
/// On a contradiction, returns the provenance of the contradictory inequality.
fn simplify(system: &mut Vec<Ineq>) -> Result<(), Prov> {
    let mut tightest: BTreeMap<Vec<(usize, Rational)>, (Rational, bool, Prov)> = BTreeMap::new();
    for ineq in system.drain(..) {
        if ineq.coeffs.is_empty() {
            if !holds(&ineq.constant, ineq.strict) {
                return Err(ineq.prov);
            }
            continue;
        }
        let strict = ineq.strict;
        let constant = ineq.constant;
        let prov = ineq.prov;
        let key: Vec<(usize, Rational)> = ineq.coeffs.into_iter().collect();
        match tightest.get_mut(&key) {
            None => {
                tightest.insert(key, (constant, strict, prov));
            }
            Some((c, cur_strict, cur_prov)) => {
                // sum(a x) + c < 0  is tighter when c is larger; at equal c, strict is tighter.
                if constant > *c || (constant == *c && strict && !*cur_strict) {
                    *c = constant;
                    *cur_strict = strict;
                    *cur_prov = prov;
                }
            }
        }
    }
    system.extend(
        tightest
            .into_iter()
            .map(|(key, (constant, strict, prov))| Ineq {
                coeffs: key.into_iter().collect(),
                constant,
                strict,
                prov,
            }),
    );
    Ok(())
}

/// Chooses the variable whose elimination creates the fewest new inequalities
/// (`#positive * #negative`), breaking ties by the smallest index.
fn choose_variable(system: &[Ineq]) -> Option<usize> {
    let mut counts: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    for ineq in system {
        for (&v, c) in &ineq.coeffs {
            let e = counts.entry(v).or_insert((0, 0));
            if c.signum() > 0 {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        }
    }
    counts
        .into_iter()
        .min_by_key(|&(v, (p, n))| (p * n, v))
        .map(|(v, _)| v)
}

/// Eliminates `var` by pairing every lower bound with every upper bound.
fn eliminate(system: Vec<Ineq>, var: usize, budget: &mut Budget) -> Result<Vec<Ineq>, LimitHit> {
    let mut pos = Vec::new();
    let mut neg = Vec::new();
    let mut out = Vec::new();
    for ineq in system {
        match ineq.coeffs.get(&var).map(|c| c.signum()) {
            Some(s) if s > 0 => pos.push(ineq),
            Some(_) => neg.push(ineq),
            None => out.push(ineq),
        }
    }
    for p in &pos {
        for n in &neg {
            budget.steps += 1;
            if budget.steps > budget.max_steps {
                return Err(LimitHit("step count exceeded the configured limit"));
            }
            // Both multipliers are positive, so the inequality directions are kept.
            let a = n.coeffs[&var].neg(); // > 0
            let b = p.coeffs[&var].clone(); // > 0
            let mut coeffs: BTreeMap<usize, Rational> = BTreeMap::new();
            for (&k, c) in &p.coeffs {
                if k != var {
                    add_term(&mut coeffs, k, &a.mul(c));
                }
            }
            for (&k, c) in &n.coeffs {
                if k != var {
                    add_term(&mut coeffs, k, &b.mul(c));
                }
            }
            out.push(Ineq {
                coeffs,
                constant: a.mul(&p.constant).add(&b.mul(&n.constant)),
                strict: p.strict || n.strict,
                prov: combine(&p.prov, &a, &n.prov, &b),
            });
        }
    }
    Ok(out)
}

/// `a * left + b * right` for provenance vectors, dropping zero multipliers.
fn combine(left: &Prov, a: &Rational, right: &Prov, b: &Rational) -> Prov {
    let mut sum: BTreeMap<usize, Rational> = BTreeMap::new();
    for (i, l) in left {
        add_term(&mut sum, *i, &a.mul(l));
    }
    for (i, l) in right {
        add_term(&mut sum, *i, &b.mul(l));
    }
    sum.into_iter().collect()
}

fn add_term(coeffs: &mut BTreeMap<usize, Rational>, k: usize, c: &Rational) {
    let sum = match coeffs.get(&k) {
        Some(existing) => existing.add(c),
        None => c.clone(),
    };
    if sum.is_zero() {
        coeffs.remove(&k);
    } else {
        coeffs.insert(k, sum);
    }
}
