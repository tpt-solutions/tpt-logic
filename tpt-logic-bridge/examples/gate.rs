//! The wedge scenario, end to end.
//!
//! A diagnosis model returns a confidence interval and a data origin. The
//! healthcare contract requires confidence of at least 0.95 (C1) and data from
//! the NZ South Island (C2). The gate accepts a result only if both are proven;
//! otherwise it falls back to a human doctor.
//!
//! Run with: `cargo run -p tpt-logic-bridge --example gate`

use std::path::Path;

use tpt_logic_ast::Rational;
use tpt_logic_bridge::{gate, load_contract_file, CategoryMap, Decision, MlOutput};

fn output(lower: &str, upper: &str, origin: &str) -> MlOutput {
    MlOutput {
        confidence_variable: "diagnosis_confidence".to_string(),
        confidence_lower: Rational::from_decimal_str(lower).expect("exact decimal"),
        confidence_upper: Rational::from_decimal_str(upper).expect("exact decimal"),
        categorical: vec![("data_origin".to_string(), origin.to_string())],
        shape: vec![1, 4],
    }
}

fn main() {
    let contract_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("contracts")
        .join("healthcare_nz_data_sovereignty.contract");
    let contract = load_contract_file(&contract_path).expect("contract loads");

    let mut categories = CategoryMap::new();
    categories
        .insert("data_origin", "NZ_SOUTH_ISLAND", 1)
        .insert("data_origin", "AU_EAST", 2);

    let scenarios = [
        (
            "confident, NZ South Island",
            output("0.96", "0.99", "NZ_SOUTH_ISLAND"),
        ),
        (
            "low confidence, NZ South Island",
            output("0.92", "0.98", "NZ_SOUTH_ISLAND"),
        ),
        ("confident, AU East", output("0.96", "0.99", "AU_EAST")),
    ];

    for (name, out) in &scenarios {
        println!("== {name}");
        match gate(out, &contract, &categories).expect("output is well formed") {
            Decision::Accept(proof) => {
                println!("   ACCEPT: {} constraints proven", proof.proven.len());
            }
            Decision::Fallback(violation) => {
                println!("   FALLBACK to human doctor: {violation}");
            }
        }
    }
}
