use tpt_logic_parser::{parse_contract, parse_natural, ParseError};

const WEDGE: &str = r#"{
  "variables": [
    { "name": "diagnosis_confidence", "domain": "real" },
    { "name": "data_origin", "domain": "integer" }
  ],
  "requires": [
    { "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
      "constant": "0", "op": ">=" }
  ],
  "ensures": [
    { "label": "C1",
      "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
      "constant": "-0.95", "op": ">=" },
    { "label": "C2",
      "terms": [ { "coeff": 1, "var": "data_origin" } ],
      "constant": -1, "op": "==" }
  ]
}"#;

#[test]
fn parses_the_wedge_contract() {
    let c = parse_contract(WEDGE).unwrap();
    assert_eq!(c.requires.len(), 1);
    assert_eq!(c.ensures.len(), 2);
    assert_eq!(
        c.ensures[0].to_string(),
        "diagnosis_confidence >= 0.95 [C1]"
    );
    assert_eq!(c.ensures[1].to_string(), "data_origin == 1 [C2]");
    let vars = c.variables();
    assert_eq!(vars[1].name, "data_origin");
    assert_eq!(vars[1].domain.as_str(), "integer");
}

#[test]
fn empty_object_is_an_empty_contract() {
    let c = parse_contract("{}").unwrap();
    assert!(c.requires.is_empty() && c.ensures.is_empty());
}

#[test]
fn undeclared_variables_default_to_real() {
    let c = parse_contract(
        r#"{"ensures":[{"terms":[{"coeff":"2","var":"x"}],"constant":"1","op":"<"}]}"#,
    )
    .unwrap();
    assert_eq!(c.ensures[0].lhs.terms[0].1.domain.as_str(), "real");
    assert_eq!(c.ensures[0].to_string(), "2*x < -1");
}

#[test]
fn malformed_json_is_a_syntax_error() {
    for bad in [
        "",
        "{",
        "{\"ensures\": [}",
        "{\"ensures\" [] }",
        "[1,2",
        "tru",
        "{} extra",
        "{\"a\": 01}",
        "{\"a\": 1.}",
        "{\"a\": \"\\u0041\"}",
    ] {
        match parse_contract(bad) {
            Err(ParseError::Syntax { .. }) => {}
            other => panic!("expected syntax error for {bad:?}, got {other:?}"),
        }
    }
}

#[test]
fn schema_violations_are_reported() {
    let cases = [
        r#"[]"#,
        r#"{"ensures": 3}"#,
        r#"{"surprise": []}"#,
        r#"{"ensures":[{"op":"~","terms":[]}]}"#,
        r#"{"ensures":[{"op":"<=","terms":[{"coeff":"1/2","var":"x"}]}]}"#,
        r#"{"ensures":[{"op":"<=","terms":[{"coeff":"1","var":"9x"}]}]}"#,
        r#"{"variables":[{"name":"x","domain":"string"}]}"#,
        r#"{"ensures":[{"op":"<=","constant":"1e99999"}]}"#,
    ];
    for bad in cases {
        match parse_contract(bad) {
            Err(ParseError::Schema { .. }) => {}
            other => panic!("expected schema error for {bad}, got {other:?}"),
        }
    }
}

#[test]
fn bounds_bypass_and_smuggling_abort_as_malicious() {
    let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
    let dup = r#"{"ensures":[],"ensures":[]}"#;
    let control = "{\"ensures\":[{\"label\":\"a\u{1}b\",\"op\":\"<\"}]}";
    let huge = format!("{{\"ensures\":[], \"pad\": \"{}\"}}", "x".repeat(70_000));
    let dup_var = r#"{"variables":[{"name":"x","domain":"real"},{"name":"x","domain":"integer"}]}"#;
    for bad in [deep.as_str(), dup, control, huge.as_str(), dup_var] {
        match parse_contract(bad) {
            Err(ParseError::MaliciousPayload { .. }) => {}
            other => panic!("expected malicious payload, got {other:?}"),
        }
    }
}

#[test]
fn term_limit_is_enforced() {
    let term = r#"{"coeff":"1","var":"x"}"#;
    let terms = vec![term; 257].join(",");
    let doc = format!(r#"{{"ensures":[{{"op":"<","terms":[{terms}]}}]}}"#);
    assert!(matches!(
        parse_contract(&doc),
        Err(ParseError::MaliciousPayload { .. })
    ));
}

#[test]
fn natural_language_grammar() {
    let cs = parse_natural("diagnosis_confidence >= 0.95 and data_origin == 1").unwrap();
    assert_eq!(cs.len(), 2);
    assert_eq!(cs[0].to_string(), "diagnosis_confidence >= 0.95");
    assert_eq!(cs[1].to_string(), "data_origin == 1");

    let cs = parse_natural("risk is at most 0.2; age greater than or equal to 18\nx<-3").unwrap();
    assert_eq!(cs.len(), 3);
    assert_eq!(cs[0].to_string(), "risk <= 0.2");
    assert_eq!(cs[1].to_string(), "age >= 18");
    assert_eq!(cs[2].to_string(), "x < -3");
}

#[test]
fn natural_language_rejects_anything_else() {
    for bad in [
        "",
        "   ",
        "confidence roughly 0.9",
        "confidence >= ninety",
        "is at least 3",
        "x >= 1 AND drop table",
        "x >= 1; y = 2 * z",
        "x >= 1e999999",
        "x >= 0.9 ; ()",
    ] {
        assert!(parse_natural(bad).is_err(), "accepted {bad:?}");
    }
}

/// Deterministic mutation fuzzing: every input must return Ok or Err without
/// panicking, and inputs past a bound must come back as MaliciousPayload.
#[test]
fn mutated_inputs_never_panic() {
    let seeds = [
        WEDGE,
        r#"{"ensures":[{"op":"<","terms":[{"coeff":"-1.5e2","var":"x"}]}]}"#,
    ];
    let alphabet: &[u8] = b"{}[]\":,-.+eE0123456789 \\\n\t\x00\x7fabtrufalsn_<>=";
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..20_000 {
        let seed = seeds[(next() % seeds.len() as u64) as usize];
        let mut bytes = seed.as_bytes().to_vec();
        let edits = 1 + next() % 4;
        for _ in 0..edits {
            if bytes.is_empty() {
                break;
            }
            let pos = (next() % bytes.len() as u64) as usize;
            match next() % 3 {
                0 => bytes[pos] = alphabet[(next() % alphabet.len() as u64) as usize],
                1 => {
                    bytes.remove(pos);
                }
                _ => bytes.insert(pos, alphabet[(next() % alphabet.len() as u64) as usize]),
            }
        }
        if let Ok(text) = std::str::from_utf8(&bytes) {
            let _ = parse_contract(text);
            let _ = parse_natural(text);
        }
    }
}

#[test]
fn schema_key_is_accepted_and_ignored() {
    let src = r#"{ "$schema": "contract.schema.json", "ensures": [] }"#;
    assert!(parse_contract(src).is_ok());
    let bad = r#"{ "$schema": 3 }"#;
    assert!(matches!(
        parse_contract(bad),
        Err(ParseError::Schema { .. })
    ));
}

#[test]
fn contract_round_trips_through_json() {
    use tpt_logic_parser::contract_to_json;
    let c = parse_contract(WEDGE).unwrap();
    let text = contract_to_json(&c).unwrap();
    let back = parse_contract(&text).unwrap();
    assert_eq!(back, c);
    // Writing again gives the same document.
    assert_eq!(contract_to_json(&back).unwrap(), text);
}

#[test]
fn round_trip_keeps_domains_labels_and_signs() {
    use tpt_logic_parser::contract_to_json;
    let src = r#"{
      "variables": [ { "name": "flag", "domain": "boolean" } ],
      "requires": [ { "terms": [ { "coeff": "-2.5", "var": "x" } ], "constant": "1", "op": "<" } ],
      "ensures": [ { "label": "no label needed", "terms": [], "constant": "0", "op": "==" },
                   { "label": "B1", "terms": [ { "coeff": "1", "var": "flag" } ], "constant": "-1", "op": "<=" } ]
    }"#;
    let c = parse_contract(src).unwrap();
    let back = parse_contract(&contract_to_json(&c).unwrap()).unwrap();
    assert_eq!(back, c);
}

#[test]
fn writer_refuses_what_the_format_cannot_hold() {
    use tpt_logic_ast::{
        ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable,
    };
    use tpt_logic_parser::contract_to_json;

    let x = Variable::new("x", Domain::Real);
    // A coefficient of 1/3 has no finite decimal form.
    let one_third = Rational::new(
        tpt_logic_ast::BigInt::from_i64(1),
        tpt_logic_ast::BigUint::from_u64(3),
    );
    let bad_coeff = Constraint::new(
        LinearExpression::var(x.clone()).with_term(one_third, x.clone()),
        ComparisonOp::LessEq,
    );
    let contract = |c: Constraint| Contract {
        requires: vec![],
        ensures: vec![c],
    };
    assert!(contract_to_json(&contract(bad_coeff)).is_err());

    let quoted = Constraint::new(LinearExpression::var(x.clone()), ComparisonOp::LessEq)
        .labelled("say \"hi\"");
    assert!(contract_to_json(&contract(quoted)).is_err());

    let bad_name = Constraint::new(
        LinearExpression::var(Variable::new("not valid", Domain::Real)),
        ComparisonOp::LessEq,
    );
    assert!(contract_to_json(&contract(bad_name)).is_err());
}
