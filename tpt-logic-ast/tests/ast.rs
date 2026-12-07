use tpt_logic_ast::{
    ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable,
};

fn r(s: &str) -> Rational {
    Rational::from_decimal_str(s).unwrap()
}

fn real(name: &str) -> Variable {
    Variable::new(name, Domain::Real)
}

#[test]
fn domain_names_round_trip() {
    for d in [Domain::Real, Domain::Integer, Domain::Boolean] {
        assert_eq!(Domain::from_name(d.as_str()), Some(d));
    }
    assert_eq!(Domain::from_name("string"), None);
}

#[test]
fn normalisation_merges_duplicates_and_drops_zero_terms() {
    let x = real("x");
    let y = real("y");
    // x + 2y - x + 3y  ==  5y
    let e = LinearExpression::var(x.clone())
        .with_term(r("2"), y.clone())
        .with_term(r("-1"), x.clone())
        .with_term(r("3"), y.clone());
    let n = e.normalized();
    assert_eq!(n.terms, vec![(r("5"), y)]);
}

#[test]
fn compare_builds_left_minus_right() {
    let conf = real("diagnosis_confidence");
    let c = Constraint::compare(
        LinearExpression::var(conf.clone()),
        ComparisonOp::GreaterEq,
        LinearExpression::constant(r("0.95")),
    );
    assert_eq!(c.op, ComparisonOp::GreaterEq);
    assert_eq!(c.lhs.normalized().constant, r("-0.95"));
    assert_eq!(c.lhs.normalized().terms, vec![(Rational::one(), conf)]);
}

#[test]
fn display_puts_leading_term_first_and_moves_constant_right() {
    let conf = real("diagnosis_confidence");
    // 0.95 - diagnosis_confidence <= 0  is shown as  diagnosis_confidence >= 0.95
    let c = Constraint::compare(
        LinearExpression::constant(r("0.95")),
        ComparisonOp::LessEq,
        LinearExpression::var(conf),
    )
    .labelled("C1");
    assert_eq!(c.to_string(), "diagnosis_confidence >= 0.95 [C1]");
}

#[test]
fn display_of_categorical_equality() {
    let origin = Variable::new("data_origin", Domain::Integer);
    let c = Constraint::compare(
        LinearExpression::var(origin),
        ComparisonOp::Equal,
        LinearExpression::constant(Rational::from_i64(1)),
    )
    .labelled("C2");
    assert_eq!(c.to_string(), "data_origin == 1 [C2]");
}

#[test]
fn contract_lists_its_variables_in_first_seen_order() {
    let a = real("a");
    let b = real("b");
    let contract = Contract {
        requires: vec![Constraint::new(
            LinearExpression::var(a.clone()).with_term(r("1"), b.clone()),
            ComparisonOp::LessEq,
        )],
        ensures: vec![Constraint::new(
            LinearExpression::var(b.clone()),
            ComparisonOp::GreaterEq,
        )],
    };
    assert_eq!(contract.variables(), vec![a, b]);
}
