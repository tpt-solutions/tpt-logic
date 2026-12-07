use proptest::prelude::*;
use tpt_logic_ast::{
    ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable,
};
use tpt_logic_solver::{is_satisfiable, verify, verify_with, Config, ContractViolation};

fn r(s: &str) -> Rational {
    Rational::from_decimal_str(s).unwrap()
}

fn real(name: &str) -> Variable {
    Variable::new(name, Domain::Real)
}

/// `var op value`
fn bound(var: Variable, op: ComparisonOp, value: &str) -> Constraint {
    Constraint::compare(
        LinearExpression::var(var),
        op,
        LinearExpression::constant(r(value)),
    )
}

fn labelled(c: Constraint, label: &str) -> Constraint {
    c.labelled(label)
}

fn contract(requires: Vec<Constraint>, ensures: Vec<Constraint>) -> Contract {
    Contract { requires, ensures }
}

#[test]
fn milestone_c1_low_confidence_is_a_violation() {
    // The ML output is 0.94; C1 demands at least 0.95.
    let conf = real("diagnosis_confidence");
    let c = contract(
        vec![bound(conf.clone(), ComparisonOp::Equal, "0.94")],
        vec![labelled(bound(conf, ComparisonOp::GreaterEq, "0.95"), "C1")],
    );
    match verify(&c) {
        Err(ContractViolation::Violated {
            index,
            label,
            relaxed,
            witness,
        }) => {
            assert_eq!(index, 0);
            assert_eq!(label, "C1");
            assert!(!relaxed);
            // The only model of requires ∧ ¬C1 that the solver can pick here is diagnosis_confidence = 0.94.
            assert_eq!(
                witness,
                vec![("diagnosis_confidence".to_string(), r("0.94"))]
            );
        }
        other => panic!("expected ContractViolation(C1), got {other:?}"),
    }
}

#[test]
fn milestone_c1_passes_at_threshold() {
    let conf = real("diagnosis_confidence");
    let c = contract(
        vec![bound(conf.clone(), ComparisonOp::Equal, "0.95")],
        vec![labelled(bound(conf, ComparisonOp::GreaterEq, "0.95"), "C1")],
    );
    let proof = verify(&c).unwrap();
    assert_eq!(proof.proven, vec![0]);
}

#[test]
fn categorical_equality_c2() {
    let origin = Variable::new("data_origin", Domain::Integer);
    let c2 = labelled(bound(origin.clone(), ComparisonOp::Equal, "1"), "C2");
    let bad = contract(
        vec![bound(origin.clone(), ComparisonOp::Equal, "2")],
        vec![c2.clone()],
    );
    assert!(matches!(
        verify(&bad),
        Err(ContractViolation::Violated { ref label, .. }) if label == "C2"
    ));
    let good = contract(vec![bound(origin, ComparisonOp::Equal, "1")], vec![c2]);
    assert!(verify(&good).is_ok());
}

#[test]
fn strict_and_non_strict_inequalities() {
    let x = real("x");
    // x <= 1 does not entail x < 1 (x = 1 is a counter-example).
    let c = contract(
        vec![bound(x.clone(), ComparisonOp::LessEq, "1")],
        vec![bound(x.clone(), ComparisonOp::LessThan, "1")],
    );
    assert!(matches!(
        verify(&c),
        Err(ContractViolation::Violated { .. })
    ));
    // x < 1 entails x <= 1.
    let c = contract(
        vec![bound(x.clone(), ComparisonOp::LessThan, "1")],
        vec![bound(x, ComparisonOp::LessEq, "1")],
    );
    assert!(verify(&c).is_ok());
}

#[test]
fn multi_variable_entailment() {
    let x = real("x");
    let y = real("y");
    // x + y <= 2, x >= 0, y >= 0  entails  x <= 2 but not x <= 1.9
    let sum = Constraint::compare(
        LinearExpression::var(x.clone()).with_term(Rational::one(), y.clone()),
        ComparisonOp::LessEq,
        LinearExpression::constant(r("2")),
    )
    .labelled("budget");
    let requires = vec![
        sum,
        bound(x.clone(), ComparisonOp::GreaterEq, "0"),
        bound(y, ComparisonOp::GreaterEq, "0"),
    ];
    assert!(verify(&contract(
        requires.clone(),
        vec![bound(x.clone(), ComparisonOp::LessEq, "2")]
    ))
    .is_ok());
    assert!(matches!(
        verify(&contract(
            requires,
            vec![bound(x, ComparisonOp::LessEq, "1.9")]
        )),
        Err(ContractViolation::Violated { .. })
    ));
}

#[test]
fn equality_negation_checks_both_sides() {
    let x = real("x");
    let c = contract(
        vec![bound(x.clone(), ComparisonOp::Equal, "3")],
        vec![bound(x.clone(), ComparisonOp::GreaterEq, "3")],
    );
    assert!(verify(&c).is_ok());
    let c = contract(
        vec![bound(x.clone(), ComparisonOp::Equal, "3")],
        vec![bound(x.clone(), ComparisonOp::GreaterThan, "3")],
    );
    assert!(matches!(
        verify(&c),
        Err(ContractViolation::Violated { .. })
    ));
    // x in [1,2] does not entail x == 1.
    let c = contract(
        vec![
            bound(x.clone(), ComparisonOp::GreaterEq, "1"),
            bound(x.clone(), ComparisonOp::LessEq, "2"),
        ],
        vec![bound(x, ComparisonOp::Equal, "1")],
    );
    assert!(matches!(
        verify(&c),
        Err(ContractViolation::Violated { .. })
    ));
}

#[test]
fn boolean_domain_is_bounded() {
    let b = Variable::new("flag", Domain::Boolean);
    let c = contract(vec![], vec![bound(b.clone(), ComparisonOp::LessEq, "1")]);
    assert!(verify(&c).is_ok());
    // flag >= 1 is refuted by the Boolean model flag = 0.
    let c = contract(vec![], vec![bound(b.clone(), ComparisonOp::GreaterEq, "1")]);
    match verify(&c) {
        Err(ContractViolation::Violated {
            relaxed, witness, ..
        }) => {
            assert!(!relaxed);
            assert_eq!(witness, vec![("flag".to_string(), r("0"))]);
        }
        other => panic!("expected violation, got {other:?}"),
    }
}

#[test]
fn integer_requires_are_decided_exactly() {
    let i = Variable::new("i", Domain::Integer);
    // i = 1/2 has no integer solution, so the requires are contradictory over the integers.
    // The real relaxation alone would accept them; branch-and-bound rejects them.
    let c = contract(
        vec![bound(i.clone(), ComparisonOp::Equal, "0.5")],
        vec![bound(i.clone(), ComparisonOp::Equal, "0")],
    );
    match verify(&c) {
        Err(ContractViolation::InvalidContract { reason }) => {
            assert_eq!(reason, "requires are unsatisfiable")
        }
        other => panic!("expected InvalidContract, got {other:?}"),
    }
    // A fractional counter-example is split until an integer one remains:
    // i in [0.5, 1.5] over the integers is only i = 1, so i == 0 is refuted by i = 1.
    let c = contract(
        vec![
            bound(i.clone(), ComparisonOp::GreaterEq, "0.5"),
            bound(i.clone(), ComparisonOp::LessEq, "1.5"),
        ],
        vec![bound(i.clone(), ComparisonOp::LessEq, "0")],
    );
    match verify(&c) {
        Err(ContractViolation::Violated {
            witness, relaxed, ..
        }) => {
            assert!(!relaxed);
            assert_eq!(witness, vec![("i".to_string(), r("1"))]);
        }
        other => panic!("expected exact violation, got {other:?}"),
    }
    // i in [0.2, 0.8] has no integer point, so the requires are contradictory over the integers
    // even though the real relaxation accepts them.
    let c = contract(
        vec![
            bound(i.clone(), ComparisonOp::GreaterEq, "0.2"),
            bound(i.clone(), ComparisonOp::LessEq, "0.8"),
        ],
        vec![bound(i.clone(), ComparisonOp::Equal, "5")],
    );
    assert!(matches!(
        verify(&c),
        Err(ContractViolation::InvalidContract { .. })
    ));
    // A relaxation proof is sound: i >= 1 and i <= 1 entails i == 1 over the integers too.
    let c = contract(
        vec![
            bound(i.clone(), ComparisonOp::GreaterEq, "1"),
            bound(i.clone(), ComparisonOp::LessEq, "1"),
        ],
        vec![bound(i, ComparisonOp::Equal, "1")],
    );
    let proof = verify(&c).unwrap();
    assert!(proof.relaxed);
}

#[test]
fn step_limit_is_reported_never_maybe() {
    let vars: Vec<Variable> = (0..4).map(|k| real(&format!("v{k}"))).collect();
    let mut requires = Vec::new();
    for a in &vars {
        for b in &vars {
            if a != b {
                requires.push(Constraint::compare(
                    LinearExpression::var(a.clone()),
                    ComparisonOp::LessEq,
                    LinearExpression::var(b.clone()).add(&LinearExpression::constant(r("1"))),
                ));
            }
        }
    }
    let ensures = vec![bound(vars[0].clone(), ComparisonOp::LessEq, "100")];
    let tiny = Config {
        max_constraints: 4096,
        max_steps: 3,
    };
    assert!(matches!(
        verify_with(&contract(requires, ensures), &tiny),
        Err(ContractViolation::SolverLimitExceeded { .. })
    ));
}

#[test]
fn conflicting_domains_are_invalid() {
    let c = contract(
        vec![bound(
            Variable::new("x", Domain::Real),
            ComparisonOp::LessEq,
            "1",
        )],
        vec![bound(
            Variable::new("x", Domain::Integer),
            ComparisonOp::LessEq,
            "1",
        )],
    );
    assert!(matches!(
        verify(&c),
        Err(ContractViolation::InvalidContract { .. })
    ));
}

#[test]
fn proof_bytes_are_deterministic() {
    let x = real("x");
    let c = contract(
        vec![bound(x.clone(), ComparisonOp::GreaterEq, "1")],
        vec![
            bound(x.clone(), ComparisonOp::GreaterEq, "0"),
            bound(x, ComparisonOp::GreaterEq, "1"),
        ],
    );
    let a = verify(&c).unwrap().to_bytes();
    let b = verify(&c).unwrap().to_bytes();
    assert_eq!(a, b);
    assert_eq!(a[0], 1);
    assert_eq!(&a[a.len() - 4..], &1u32.to_be_bytes());
}

#[test]
fn satisfiability_of_simple_sets() {
    let x = real("x");
    let cfg = Config::default();
    let ok = [
        bound(x.clone(), ComparisonOp::GreaterEq, "0"),
        bound(x.clone(), ComparisonOp::LessEq, "0"),
    ];
    assert_eq!(is_satisfiable(&ok, &cfg), Ok(true));
    let bad = [
        bound(x.clone(), ComparisonOp::GreaterThan, "0"),
        bound(x, ComparisonOp::LessEq, "0"),
    ];
    assert_eq!(is_satisfiable(&bad, &cfg), Ok(false));
}

// ---------------------------------------------------------------------------
// Property tests: the solver must never claim a proof that a concrete point refutes,
// and must never call a system infeasible when a concrete point satisfies it.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct RawConstraint {
    a: i64,
    b: i64,
    c: i64,
    op: u8,
}

fn raw_constraint() -> impl Strategy<Value = RawConstraint> {
    (-3i64..=3, -3i64..=3, -4i64..=4, 0u8..5).prop_map(|(a, b, c, op)| RawConstraint {
        a,
        b,
        c,
        op,
    })
}

fn build(raw: &RawConstraint, x: &Variable, y: &Variable) -> Constraint {
    let op = match raw.op {
        0 => ComparisonOp::LessThan,
        1 => ComparisonOp::LessEq,
        2 => ComparisonOp::Equal,
        3 => ComparisonOp::GreaterEq,
        _ => ComparisonOp::GreaterThan,
    };
    let expr = LinearExpression::var(x.clone())
        .with_term(Rational::from_i64(raw.a), x.clone())
        .with_term(Rational::from_i64(raw.b), y.clone())
        .with_term(Rational::from_i64(raw.c), x.clone());
    Constraint::new(expr.normalized(), op)
}

/// Exact evaluation of `constraint` at the point (px, py).
fn holds_at(c: &Constraint, px: &Rational, py: &Rational) -> bool {
    let mut value = c.lhs.constant.clone();
    for (coeff, var) in &c.lhs.terms {
        let v = if var.name == "x" { px } else { py };
        value = value.add(&coeff.mul(v));
    }
    let s = value.signum();
    match c.op {
        ComparisonOp::LessThan => s < 0,
        ComparisonOp::LessEq => s <= 0,
        ComparisonOp::Equal => s == 0,
        ComparisonOp::GreaterEq => s >= 0,
        ComparisonOp::GreaterThan => s > 0,
    }
}

/// Grid of points with step 1/2 over [-4, 4]^2.
fn grid() -> Vec<Rational> {
    (-8i64..=8)
        .map(|k| {
            Rational::new(
                tpt_logic_ast::BigInt::from_i64(k),
                tpt_logic_ast::BigUint::from_u64(2),
            )
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn solver_never_proves_a_refuted_contract(
        requires in prop::collection::vec(raw_constraint(), 0..4),
        ensures in prop::collection::vec(raw_constraint(), 1..3),
    ) {
        let x = real("x");
        let y = real("y");
        let req: Vec<Constraint> = requires.iter().map(|r| build(r, &x, &y)).collect();
        let ens: Vec<Constraint> = ensures.iter().map(|r| build(r, &x, &y)).collect();
        let c = contract(req.clone(), ens.clone());
        let grid = grid();
        match verify(&c) {
            Ok(_) => {
                for px in &grid {
                    for py in &grid {
                        if req.iter().all(|k| holds_at(k, px, py)) {
                            for e in &ens {
                                prop_assert!(holds_at(e, px, py),
                                    "proof accepted, but point ({px}, {py}) satisfies requires and violates {e}");
                            }
                        }
                    }
                }
            }
            Err(ContractViolation::Violated { witness, .. }) => {
                // The witness is a model of requires ∧ ¬ensures, checked exactly.
                let at = |name: &str| witness.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_else(|| r("0"));
                let (px, py) = (at("x"), at("y"));
                prop_assert!(req.iter().all(|k| holds_at(k, &px, &py)), "witness violates requires");
                prop_assert!(ens.iter().any(|e| !holds_at(e, &px, &py)), "witness satisfies every ensures");
            }
            Err(ContractViolation::InvalidContract { reason }) => {
                // Contradictory requires are rejected, never proven. The exact check must agree.
                prop_assert_eq!(reason.as_str(), "requires are unsatisfiable");
                prop_assert_eq!(is_satisfiable(&req, &Config::default()), Ok(false));
            }
            Err(other) => prop_assert!(false, "unexpected error {other:?}"),
        }
    }

    #[test]
    fn satisfiability_agrees_with_grid_witnesses(
        system in prop::collection::vec(raw_constraint(), 1..5),
    ) {
        let x = real("x");
        let y = real("y");
        let cs: Vec<Constraint> = system.iter().map(|r| build(r, &x, &y)).collect();
        let answer = is_satisfiable(&cs, &Config::default()).unwrap();
        let grid = grid();
        for px in &grid {
            for py in &grid {
                if cs.iter().all(|k| holds_at(k, px, py)) {
                    prop_assert!(answer, "solver says infeasible, but ({px}, {py}) is a witness");
                }
            }
        }
    }
}

#[test]
fn contradictory_requires_are_rejected_not_proven() {
    let x = real("x");
    // x > 1 and x < 0 cannot both hold, so the old vacuous proof is now an error.
    let c = contract(
        vec![
            bound(x.clone(), ComparisonOp::GreaterThan, "1"),
            bound(x.clone(), ComparisonOp::LessThan, "0"),
        ],
        vec![bound(x, ComparisonOp::Equal, "42")],
    );
    match verify(&c) {
        Err(ContractViolation::InvalidContract { reason }) => {
            assert_eq!(reason, "requires are unsatisfiable")
        }
        other => panic!("expected InvalidContract, got {other:?}"),
    }
}

/// Checks a witness against the original contract with exact arithmetic.
fn witness_refutes(c: &Contract, witness: &[(String, Rational)], index: usize) {
    let value = |name: &str| {
        witness
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| r("0"))
    };
    let eval = |k: &Constraint| {
        let mut sum = k.lhs.constant.clone();
        for (coeff, var) in &k.lhs.terms {
            sum = sum.add(&coeff.mul(&value(&var.name)));
        }
        sum.signum()
    };
    let holds = |k: &Constraint| {
        let s = eval(k);
        match k.op {
            ComparisonOp::LessThan => s < 0,
            ComparisonOp::LessEq => s <= 0,
            ComparisonOp::Equal => s == 0,
            ComparisonOp::GreaterEq => s >= 0,
            ComparisonOp::GreaterThan => s > 0,
        }
    };
    assert!(c.requires.iter().all(&holds), "witness violates requires");
    assert!(
        !holds(&c.ensures[index]),
        "witness satisfies the failing ensures"
    );
}

#[test]
fn witness_is_an_exact_counterexample_for_multi_variable_contracts() {
    let x = real("x");
    let y = real("y");
    let z = real("z");
    // x + y <= 2, x >= 0, y >= 0, z = x - y. Ensures x <= 1.9 is refuted by many points.
    let c = contract(
        vec![
            Constraint::compare(
                LinearExpression::var(x.clone()).with_term(Rational::one(), y.clone()),
                ComparisonOp::LessEq,
                LinearExpression::constant(r("2")),
            ),
            bound(x.clone(), ComparisonOp::GreaterEq, "0"),
            bound(y.clone(), ComparisonOp::GreaterEq, "0"),
            Constraint::compare(
                LinearExpression::var(z.clone()),
                ComparisonOp::Equal,
                LinearExpression::var(x.clone()).with_term(r("-1"), y.clone()),
            ),
        ],
        vec![
            bound(z.clone(), ComparisonOp::LessEq, "100"),
            bound(x.clone(), ComparisonOp::LessEq, "1.9").labelled("tight"),
        ],
    );
    match verify(&c) {
        Err(ContractViolation::Violated { index, witness, .. }) => {
            assert_eq!(index, 1);
            assert_eq!(witness.len(), 3);
            witness_refutes(&c, &witness, 1);
        }
        other => panic!("expected violation, got {other:?}"),
    }
}

#[test]
fn witness_respects_strict_bounds() {
    let x = real("x");
    // x < 1 does not entail x < 0.5; the witness must be strictly below 1 and at least 0.5.
    let c = contract(
        vec![bound(x.clone(), ComparisonOp::LessThan, "1")],
        vec![bound(x, ComparisonOp::LessThan, "0.5")],
    );
    match verify(&c) {
        Err(ContractViolation::Violated { witness, .. }) => {
            witness_refutes(&c, &witness, 0);
        }
        other => panic!("expected violation, got {other:?}"),
    }
}

#[test]
fn boolean_witness_is_exact() {
    let b = Variable::new("flag", Domain::Boolean);
    let c = contract(vec![], vec![bound(b.clone(), ComparisonOp::GreaterEq, "1")]);
    match verify(&c) {
        Err(ContractViolation::Violated {
            relaxed, witness, ..
        }) => {
            assert!(!relaxed);
            witness_refutes(&c, &witness, 0);
        }
        other => panic!("expected violation, got {other:?}"),
    }
}

#[test]
fn three_variable_entailment() {
    let x = real("x");
    let y = real("y");
    let z = real("z");
    // x + y + z <= 3 with x, y, z >= 1 forces x == 1.
    let sum = Constraint::compare(
        LinearExpression::var(x.clone())
            .with_term(r("1"), y.clone())
            .with_term(r("1"), z.clone()),
        ComparisonOp::LessEq,
        LinearExpression::constant(r("3")),
    );
    let requires = vec![
        sum,
        bound(x.clone(), ComparisonOp::GreaterEq, "1"),
        bound(y, ComparisonOp::GreaterEq, "1"),
        bound(z, ComparisonOp::GreaterEq, "1"),
    ];
    let proven = contract(
        requires.clone(),
        vec![bound(x.clone(), ComparisonOp::LessEq, "1")],
    );
    assert!(verify(&proven).is_ok());
    let refuted = contract(requires, vec![bound(x, ComparisonOp::LessEq, "0.9")]);
    assert!(matches!(
        verify(&refuted),
        Err(ContractViolation::Violated { .. })
    ));
}

/// Golden proof bytes. The encoding must not change across platforms or releases.
#[test]
fn proof_bytes_match_golden_value() {
    let x = real("x");
    let c = contract(
        vec![
            bound(x.clone(), ComparisonOp::GreaterEq, "0"),
            bound(x.clone(), ComparisonOp::LessEq, "1"),
        ],
        vec![
            bound(x.clone(), ComparisonOp::LessEq, "1"),
            bound(x, ComparisonOp::GreaterEq, "0"),
        ],
    );
    let bytes = verify(&c).unwrap().to_bytes();
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, GOLDEN);
}

const GOLDEN: &str = "01000000000000000003000000020000000000000001";

// ---------------------------------------------------------------------------
// Certificates, explanations and exact integer search
// ---------------------------------------------------------------------------

use tpt_logic_solver::{check_certificate, verify_certified, Certificate};

#[test]
fn proofs_come_with_checkable_certificates() {
    let x = real("x");
    let y = real("y");
    let c = contract(
        vec![
            Constraint::compare(
                LinearExpression::var(x.clone()).with_term(Rational::one(), y.clone()),
                ComparisonOp::LessEq,
                LinearExpression::constant(r("2")),
            ),
            bound(x.clone(), ComparisonOp::GreaterEq, "0"),
            bound(y, ComparisonOp::GreaterEq, "0"),
        ],
        vec![bound(x, ComparisonOp::LessEq, "2")],
    );
    let (proof, certs) = verify_certified(&c).unwrap();
    assert_eq!(proof.proven, vec![0]);
    assert_eq!(certs.len(), 1);
    assert!(check_certificate(&c, &certs[0]));

    // Equality is refuted from both sides, so the certificate has two refutations.
    let eq = contract(
        vec![bound(real("x"), ComparisonOp::Equal, "3")],
        vec![bound(real("x"), ComparisonOp::Equal, "3")],
    );
    let (_, certs) = verify_certified(&eq).unwrap();
    assert_eq!(certs[0].refutations.len(), 2);
    assert!(check_certificate(&eq, &certs[0]));
}

#[test]
fn tampered_certificates_are_rejected() {
    let x = real("x");
    let c = contract(
        vec![bound(x.clone(), ComparisonOp::GreaterEq, "1")],
        vec![bound(x, ComparisonOp::GreaterEq, "0")],
    );
    let (_, certs) = verify_certified(&c).unwrap();
    let good = certs[0].clone();
    assert!(check_certificate(&c, &good));

    // Scaling a multiplier keeps the contradiction, so it should still pass.
    let mut scaled = good.clone();
    for (_, m) in &mut scaled.refutations[0] {
        *m = m.mul(&r("3"));
    }
    assert!(check_certificate(&c, &scaled));

    // Dropping the only multiplier leaves nothing to contradict.
    let empty = Certificate {
        ensures: 0,
        refutations: vec![vec![]],
    };
    assert!(!check_certificate(&c, &empty));

    // A negative multiplier is not a valid certificate.
    let mut negative = good.clone();
    for (_, m) in &mut negative.refutations[0] {
        *m = m.neg();
    }
    assert!(!check_certificate(&c, &negative));

    // A certificate for a different contract is rejected.
    let other = contract(vec![], vec![bound(real("x"), ComparisonOp::GreaterEq, "0")]);
    assert!(!check_certificate(&other, &good));
}

#[test]
fn integer_refutations_have_no_certificate() {
    let i = Variable::new("i", Domain::Integer);
    // Over the reals, i in [0.5, 1.5] and i > 1 is feasible (e.g. i = 1.2), so the
    // relaxation cannot refute it. Over the integers the only point is i = 1, which
    // satisfies i <= 1. Proving that needs branching, so no certificate exists.
    let c = contract(
        vec![
            bound(i.clone(), ComparisonOp::GreaterEq, "0.5"),
            bound(i.clone(), ComparisonOp::LessEq, "1.5"),
        ],
        vec![bound(i, ComparisonOp::LessEq, "1")],
    );
    match verify_certified(&c) {
        Err(ContractViolation::CertificateUnavailable { .. }) => {}
        other => panic!("expected CertificateUnavailable, got {other:?}"),
    }
}

#[test]
fn explanations_name_the_failing_constraint_and_witness() {
    let conf = real("diagnosis_confidence");
    let c = contract(
        vec![bound(conf.clone(), ComparisonOp::Equal, "0.94")],
        vec![labelled(bound(conf, ComparisonOp::GreaterEq, "0.95"), "C1")],
    );
    let err = verify(&c).unwrap_err();
    assert_eq!(
        err.explanation(),
        "C1 fails: a model with diagnosis_confidence = 0.94 satisfies every requires clause and breaks C1."
    );
    let contradictory = contract(
        vec![
            bound(real("x"), ComparisonOp::GreaterThan, "1"),
            bound(real("x"), ComparisonOp::LessThan, "0"),
        ],
        vec![],
    );
    assert_eq!(
        verify(&contradictory).unwrap_err().explanation(),
        "rejected: requires are unsatisfiable."
    );
}

#[test]
fn negative_fractional_bounds_round_towards_the_right_integers() {
    let i = Variable::new("i", Domain::Integer);
    // Integers in [-1.5, -0.5] are just {-1}. So i >= 0 is refuted by i = -1.
    let c = contract(
        vec![
            bound(i.clone(), ComparisonOp::GreaterEq, "-1.5"),
            bound(i.clone(), ComparisonOp::LessEq, "-0.5"),
        ],
        vec![bound(i, ComparisonOp::GreaterEq, "0")],
    );
    match verify(&c) {
        Err(ContractViolation::Violated { witness, .. }) => {
            assert_eq!(witness, vec![("i".to_string(), r("-1"))]);
        }
        other => panic!("expected violation, got {other:?}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn every_issued_certificate_checks(
        requires in prop::collection::vec(raw_constraint(), 0..4),
        ensures in prop::collection::vec(raw_constraint(), 1..3),
    ) {
        let x = real("x");
        let y = real("y");
        let req: Vec<Constraint> = requires.iter().map(|r| build(r, &x, &y)).collect();
        let ens: Vec<Constraint> = ensures.iter().map(|r| build(r, &x, &y)).collect();
        let c = contract(req, ens);
        if let Ok((_, certs)) = verify_certified(&c) {
            for cert in &certs {
                prop_assert!(check_certificate(&c, cert), "issued certificate failed to check: {cert:?}");
            }
        }
    }
}
