use tpt_logic_ast::Rational;
use tpt_logic_bridge::{
    formulate, gate, load_contract, BridgeError, CategoryMap, Decision, MlOutput,
};
use tpt_logic_solver::ContractViolation;

const WEDGE: &str = include_str!("../../contracts/healthcare_nz_data_sovereignty.contract");

/// Mock of what tpt-uir / tpt-ml-proven would hand over for one inference.
fn mock_output(lower: &str, upper: &str, origin: &str) -> MlOutput {
    MlOutput {
        confidence_variable: "diagnosis_confidence".to_string(),
        confidence_lower: Rational::from_decimal_str(lower).unwrap(),
        confidence_upper: Rational::from_decimal_str(upper).unwrap(),
        categorical: vec![("data_origin".to_string(), origin.to_string())],
        shape: vec![1, 4],
    }
}

fn categories() -> CategoryMap {
    let mut m = CategoryMap::new();
    m.insert("data_origin", "NZ_SOUTH_ISLAND", 1)
        .insert("data_origin", "AU_EAST", 2);
    m
}

#[test]
fn milestone_prints_the_logical_representation() {
    let contract = load_contract(WEDGE).unwrap();
    let f = formulate(
        &mock_output("0.92", "0.98", "NZ_SOUTH_ISLAND"),
        &contract,
        &categories(),
    )
    .unwrap();
    let text = f.to_string();
    assert!(text.contains("diagnosis_confidence >= 0.92"), "{text}");
    assert!(text.contains("diagnosis_confidence <= 0.98"), "{text}");
    assert!(text.contains("data_origin == 1"), "{text}");
    assert!(text.contains("diagnosis_confidence >= 0.95 [C1]"), "{text}");
    assert!(text.contains("data_origin == 1 [C2]"), "{text}");
}

#[test]
fn low_confidence_output_is_blocked_end_to_end() {
    // The model only guarantees 0.92, so C1 (>= 0.95) cannot be proven.
    let contract = load_contract(WEDGE).unwrap();
    match gate(
        &mock_output("0.92", "0.98", "NZ_SOUTH_ISLAND"),
        &contract,
        &categories(),
    )
    .unwrap()
    {
        Decision::Fallback(ContractViolation::Violated { label, .. }) => assert_eq!(label, "C1"),
        other => panic!("expected fallback on C1, got {other:?}"),
    }
}

#[test]
fn confident_output_from_the_right_region_is_accepted() {
    let contract = load_contract(WEDGE).unwrap();
    match gate(
        &mock_output("0.96", "0.99", "NZ_SOUTH_ISLAND"),
        &contract,
        &categories(),
    )
    .unwrap()
    {
        Decision::Accept(proof) => assert_eq!(proof.proven, vec![0, 1]),
        other => panic!("expected acceptance, got {other:?}"),
    }
}

#[test]
fn data_sovereignty_violation_is_reported_as_c2() {
    let contract = load_contract(WEDGE).unwrap();
    match gate(
        &mock_output("0.96", "0.99", "AU_EAST"),
        &contract,
        &categories(),
    )
    .unwrap()
    {
        Decision::Fallback(ContractViolation::Violated { label, .. }) => assert_eq!(label, "C2"),
        other => panic!("expected fallback on C2, got {other:?}"),
    }
}

#[test]
fn bad_inputs_are_bridge_errors() {
    let contract = load_contract(WEDGE).unwrap();
    let unknown = mock_output("0.96", "0.99", "MARS");
    assert!(matches!(
        formulate(&unknown, &contract, &categories()),
        Err(BridgeError::UnknownCategory { .. })
    ));
    let mut zero_dim = mock_output("0.96", "0.99", "AU_EAST");
    zero_dim.shape = vec![1, 0];
    assert!(matches!(
        formulate(&zero_dim, &contract, &categories()),
        Err(BridgeError::InvalidOutput(_))
    ));
    let inverted = mock_output("0.99", "0.96", "AU_EAST");
    assert!(matches!(
        formulate(&inverted, &contract, &categories()),
        Err(BridgeError::InvalidOutput(_))
    ));
}

#[test]
fn contract_file_loads_from_disk() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contracts/healthcare_nz_data_sovereignty.contract"
    );
    let c = tpt_logic_bridge::load_contract_file(path).unwrap();
    assert_eq!(c.ensures.len(), 2);
    assert!(matches!(
        tpt_logic_bridge::load_contract_file("does/not/exist.contract"),
        Err(BridgeError::Io(_))
    ));
}
