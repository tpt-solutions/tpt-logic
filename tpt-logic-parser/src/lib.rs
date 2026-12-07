//! # tpt-logic-parser
//!
//! Security-first ingestion for tpt-logic. Two front ends produce
//! [`tpt_logic_ast`] values:
//!
//! * [`parse_contract`]: a JSON contract document (the `.contract` format).
//! * [`parse_natural`]: a rule-based natural-language grammar for simple
//!   bounds such as `diagnosis_confidence >= 0.95; data_origin == 1`.
//!
//! The crate depends only on `tpt-logic-ast`. The JSON tokeniser is zero-copy
//! and hand-written (no `serde_json`). Malformed input yields
//! [`ParseError::Syntax`] or [`ParseError::Schema`]. Input that tries to bypass
//! a structural bound, or that contains duplicate keys, yields
//! [`ParseError::MaliciousPayload`] and parsing aborts.
//!
//! ## Contract JSON format
//!
//! ```json
//! {
//!   "variables": [ { "name": "diagnosis_confidence", "domain": "real" } ],
//!   "requires":  [ ],
//!   "ensures": [
//!     { "label": "C1",
//!       "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
//!       "constant": "-0.95",
//!       "op": ">=" }
//!   ]
//! }
//! ```
//!
//! Each constraint means `sum(coeff * var) + constant <op> 0`. Coefficients and
//! constants are decimal literals (JSON numbers or strings) parsed exactly.
//! `op` is one of `<`, `<=`, `==`, `>=`, `>`. `variables` is optional; any
//! variable not declared there defaults to the `real` domain. A top-level
//! `"$schema"` string is accepted and ignored, so editors can find the JSON
//! Schema for the format.
//!
//! [`contract_to_json`] writes the same format. It checks its own output
//! before returning it, so a contract that would not read back exactly is an
//! error rather than a silently different file.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod error;
mod json;

use json::Value;
use std::collections::BTreeMap;
use tpt_logic_ast::{
    ComparisonOp, Constraint, Contract, Domain, LinearExpression, Rational, Variable,
};

pub use error::{Limits, ParseError};

/// Parses a JSON contract document with the default [`Limits`].
pub fn parse_contract(src: &str) -> Result<Contract, ParseError> {
    parse_contract_with(src, &Limits::DEFAULT)
}

/// Parses a JSON contract document with explicit limits.
pub fn parse_contract_with(src: &str, limits: &Limits) -> Result<Contract, ParseError> {
    let root = json::parse(src, limits)?;
    let members = root
        .as_object()
        .ok_or_else(|| schema("contract must be a JSON object"))?;
    check_keys(
        members,
        &["$schema", "variables", "requires", "ensures"],
        "contract",
    )?;
    if let Some(v) = find(members, "$schema") {
        v.as_str()
            .ok_or_else(|| schema("\"$schema\" must be a string"))?;
    }

    let mut declared: BTreeMap<&str, Domain> = BTreeMap::new();
    if let Some(v) = find(members, "variables") {
        let items = v
            .as_array()
            .ok_or_else(|| schema("\"variables\" must be an array"))?;
        if items.len() > limits.max_variables {
            return Err(malicious("too many declared variables"));
        }
        for item in items {
            let obj = item
                .as_object()
                .ok_or_else(|| schema("each variable must be an object"))?;
            check_keys(obj, &["name", "domain"], "variable")?;
            let name = ident(find(obj, "name"), "variable name", limits)?;
            let domain_str = string_field(obj, "domain", "variable")?;
            let domain = Domain::from_name(domain_str)
                .ok_or_else(|| schema(&format!("unknown domain {domain_str:?}")))?;
            if declared.insert(name, domain).is_some() {
                return Err(malicious(&format!("variable {name:?} declared twice")));
            }
        }
    }

    let requires = constraints(find(members, "requires"), "requires", &declared, limits)?;
    let ensures = constraints(find(members, "ensures"), "ensures", &declared, limits)?;
    Ok(Contract { requires, ensures })
}

/// Writes a contract as a `.contract` JSON document.
///
/// Every variable is listed under `variables` with its domain, so reading the
/// output back gives an equal contract. Parsing the output is checked before
/// it is returned.
///
/// # Errors
///
/// Returns [`ParseError::Schema`] when the contract cannot be written exactly
/// in this format. Causes include a coefficient or constant with no finite
/// decimal form (such as 1/3), a name that is not an identifier, and a label
/// with a quote, backslash or control character, since the format has no
/// escape sequences.
pub fn contract_to_json(contract: &Contract) -> Result<String, ParseError> {
    let mut out = String::from(
        "{
  \"variables\": [",
    );
    let vars = contract.variables();
    for (i, v) in vars.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "
    {{ \"name\": {}, \"domain\": \"{}\" }}",
            quote(&v.name)?,
            v.domain.as_str()
        ));
    }
    if !vars.is_empty() {
        out.push_str(
            "
  ",
        );
    }
    out.push_str(
        "],
  \"requires\": [",
    );
    write_constraints(&mut out, &contract.requires)?;
    out.push_str(
        "],
  \"ensures\": [",
    );
    write_constraints(&mut out, &contract.ensures)?;
    out.push_str(
        "]
}
",
    );

    let back = parse_contract(&out).map_err(|e| {
        schema(&format!(
            "contract cannot be written in the .contract format: {e}"
        ))
    })?;
    if back != *contract {
        return Err(schema(
            "contract cannot be written exactly in the .contract format",
        ));
    }
    Ok(out)
}

fn write_constraints(out: &mut String, items: &[Constraint]) -> Result<(), ParseError> {
    for (i, c) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(
            "
    { ",
        );
        if !c.label.is_empty() {
            out.push_str(&format!("\"label\": {}, ", quote(&c.label)?));
        }
        out.push_str("\"terms\": [");
        for (j, (coeff, var)) in c.lhs.terms.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            out.push_str(&format!(
                "{{ \"coeff\": \"{}\", \"var\": {} }}",
                decimal_out(coeff)?,
                quote(&var.name)?
            ));
        }
        out.push_str(&format!(
            "], \"constant\": \"{}\", \"op\": \"{}\" }}",
            decimal_out(&c.lhs.constant)?,
            c.op.symbol()
        ));
    }
    if !items.is_empty() {
        out.push_str(
            "
  ",
        );
    }
    Ok(())
}

fn decimal_out(r: &Rational) -> Result<String, ParseError> {
    r.to_decimal_string().ok_or_else(|| {
        schema(&format!(
            "{r} has no finite decimal form and cannot be written in .contract JSON"
        ))
    })
}

/// Wraps a string in quotes if the format can hold it literally.
fn quote(s: &str) -> Result<String, ParseError> {
    if s.chars().any(|c| c == '"' || c == '\\' || c.is_control()) {
        return Err(schema(&format!(
            "{s:?} contains a character the .contract format cannot hold"
        )));
    }
    Ok(format!("\"{s}\""))
}

/// Parses natural-language bounds with the default [`Limits`].
///
/// Grammar (case-insensitive keywords, clauses separated by `;`, newline or
/// ` and `):
///
/// ```text
/// clause := name ["is"] op number
/// op     := ">=" | "<=" | "==" | "=" | ">" | "<"
///         | "at least" | "at most" | "equal to"
///         | "greater than" | "greater than or equal to"
///         | "less than" | "less than or equal to"
/// name   := [A-Za-z_][A-Za-z0-9_]*
/// number := decimal literal, optionally signed
/// ```
///
/// Every variable is `real`. Anything outside this grammar is a syntax error;
/// the parser never guesses.
pub fn parse_natural(src: &str) -> Result<Vec<Constraint>, ParseError> {
    parse_natural_with(src, &Limits::DEFAULT)
}

/// Parses natural-language bounds with explicit limits.
pub fn parse_natural_with(src: &str, limits: &Limits) -> Result<Vec<Constraint>, ParseError> {
    if src.len() > limits.max_input_bytes {
        return Err(malicious("prompt exceeds input size limit"));
    }
    for (offset, ch) in src.char_indices() {
        let ok = ch.is_ascii_alphanumeric() || " _.-+<>=;\t\r\n".contains(ch);
        if !ok {
            return Err(ParseError::Syntax {
                offset,
                message: format!("unsupported character {ch:?}"),
            });
        }
    }
    let mut out = Vec::new();
    for line in src.split([';', '\n']) {
        for clause in split_ci(line, " and ") {
            let clause = clause.trim();
            if clause.is_empty() {
                continue;
            }
            if out.len() >= limits.max_constraints {
                return Err(malicious("too many clauses"));
            }
            out.push(natural_clause(clause, limits)?);
        }
    }
    if out.is_empty() {
        return Err(ParseError::Syntax {
            offset: 0,
            message: "no clauses found".to_string(),
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Contract helpers
// ---------------------------------------------------------------------------

fn schema(msg: &str) -> ParseError {
    ParseError::Schema {
        message: msg.to_string(),
    }
}

fn malicious(msg: &str) -> ParseError {
    ParseError::MaliciousPayload {
        reason: msg.to_string(),
    }
}

fn find<'v, 'a>(members: &'v [(&'a str, Value<'a>)], key: &str) -> Option<&'v Value<'a>> {
    members.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

fn check_keys(
    members: &[(&str, Value<'_>)],
    allowed: &[&str],
    what: &str,
) -> Result<(), ParseError> {
    for (k, _) in members {
        if !allowed.contains(k) {
            return Err(schema(&format!("unknown field {k:?} in {what}")));
        }
    }
    Ok(())
}

fn string_field<'a>(
    members: &[(&'a str, Value<'a>)],
    key: &str,
    what: &str,
) -> Result<&'a str, ParseError> {
    find(members, key)
        .and_then(Value::as_str)
        .ok_or_else(|| schema(&format!("{what} needs a string \"{key}\"")))
}

fn is_identifier(s: &str, limits: &Limits) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > limits.max_name_bytes {
        return false;
    }
    let first_ok = b[0].is_ascii_alphabetic() || b[0] == b'_';
    first_ok && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

fn ident<'a>(v: Option<&Value<'a>>, what: &str, limits: &Limits) -> Result<&'a str, ParseError> {
    let s = v
        .and_then(Value::as_str)
        .ok_or_else(|| schema(&format!("{what} must be a string")))?;
    if !is_identifier(s, limits) {
        return Err(schema(&format!(
            "{what} {s:?} must match [A-Za-z_][A-Za-z0-9_]* and be at most {} bytes",
            limits.max_name_bytes
        )));
    }
    Ok(s)
}

fn decimal(v: Option<&Value<'_>>, what: &str) -> Result<Rational, ParseError> {
    let text = match v {
        Some(Value::Number(n)) => *n,
        Some(Value::String(s)) => *s,
        _ => return Err(schema(&format!("{what} must be a decimal number"))),
    };
    Rational::from_decimal_str(text)
        .ok_or_else(|| schema(&format!("{what} {text:?} is not an exact decimal literal")))
}

fn constraints<'a>(
    v: Option<&Value<'a>>,
    section: &str,
    declared: &BTreeMap<&str, Domain>,
    limits: &Limits,
) -> Result<Vec<Constraint>, ParseError> {
    let Some(v) = v else {
        return Ok(Vec::new());
    };
    let items = v
        .as_array()
        .ok_or_else(|| schema(&format!("\"{section}\" must be an array")))?;
    if items.len() > limits.max_constraints {
        return Err(malicious(&format!("too many constraints in \"{section}\"")));
    }
    items
        .iter()
        .enumerate()
        .map(|(i, item)| constraint(item, section, i, declared, limits))
        .collect()
}

fn constraint<'a>(
    item: &Value<'a>,
    section: &str,
    index: usize,
    declared: &BTreeMap<&str, Domain>,
    limits: &Limits,
) -> Result<Constraint, ParseError> {
    let what = format!("{section}[{index}]");
    let members = item
        .as_object()
        .ok_or_else(|| schema(&format!("{what} must be an object")))?;
    check_keys(members, &["label", "terms", "constant", "op"], &what)?;

    let op = match string_field(members, "op", &what)? {
        "<" => ComparisonOp::LessThan,
        "<=" => ComparisonOp::LessEq,
        "==" => ComparisonOp::Equal,
        ">=" => ComparisonOp::GreaterEq,
        ">" => ComparisonOp::GreaterThan,
        other => return Err(schema(&format!("{what} has unknown op {other:?}"))),
    };

    let label = match find(members, "label") {
        None => String::new(),
        Some(v) => v
            .as_str()
            .ok_or_else(|| schema(&format!("{what} label must be a string")))?
            .to_string(),
    };

    let mut terms = Vec::new();
    if let Some(t) = find(members, "terms") {
        let items = t
            .as_array()
            .ok_or_else(|| schema(&format!("{what} terms must be an array")))?;
        if items.len() > limits.max_terms {
            return Err(malicious(&format!("{what} has too many terms")));
        }
        for term in items {
            let obj = term
                .as_object()
                .ok_or_else(|| schema(&format!("{what} each term must be an object")))?;
            check_keys(obj, &["coeff", "var"], &what)?;
            let coeff = decimal(find(obj, "coeff"), &format!("{what} coeff"))?;
            let name = ident(find(obj, "var"), &format!("{what} var"), limits)?;
            let domain = declared.get(name).copied().unwrap_or(Domain::Real);
            terms.push((coeff, Variable::new(name, domain)));
        }
    }

    let constant = match find(members, "constant") {
        None => Rational::zero(),
        Some(v) => decimal(Some(v), &format!("{what} constant"))?,
    };

    let expr = LinearExpression { terms, constant };
    Ok(Constraint::new(expr, op).labelled(label))
}

// ---------------------------------------------------------------------------
// Natural-language helpers
// ---------------------------------------------------------------------------

/// Operator phrases, longest first so that prefixes do not shadow them.
const OPS: &[(&str, ComparisonOp)] = &[
    ("greater than or equal to", ComparisonOp::GreaterEq),
    ("less than or equal to", ComparisonOp::LessEq),
    ("greater than", ComparisonOp::GreaterThan),
    ("less than", ComparisonOp::LessThan),
    ("equal to", ComparisonOp::Equal),
    ("at least", ComparisonOp::GreaterEq),
    ("at most", ComparisonOp::LessEq),
    (">=", ComparisonOp::GreaterEq),
    ("<=", ComparisonOp::LessEq),
    ("==", ComparisonOp::Equal),
    ("=", ComparisonOp::Equal),
    (">", ComparisonOp::GreaterThan),
    ("<", ComparisonOp::LessThan),
];

/// Splits on a separator matched ASCII-case-insensitively.
fn split_ci<'a>(s: &'a str, sep: &str) -> Vec<&'a str> {
    // to_ascii_lowercase keeps byte offsets, so positions index `s` directly.
    let lower = s.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(rel) = lower[start..].find(sep) {
        let at = start + rel;
        out.push(&s[start..at]);
        start = at + sep.len();
    }
    out.push(&s[start..]);
    out
}

fn natural_clause(clause: &str, limits: &Limits) -> Result<Constraint, ParseError> {
    let name_len = clause
        .bytes()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
        .count();
    let name = &clause[..name_len];
    if !is_identifier(name, limits) || name.eq_ignore_ascii_case("is") {
        return Err(ParseError::Syntax {
            offset: 0,
            message: format!("expected a variable name at the start of {clause:?}"),
        });
    }
    let mut rest = clause[name_len..].trim_start();
    if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("is ") {
        rest = rest[3..].trim_start();
    }
    let lower = rest.to_ascii_lowercase();
    let (len, op) = OPS
        .iter()
        .find(|(word, _)| lower.starts_with(word))
        .map(|(word, op)| (word.len(), *op))
        .ok_or_else(|| ParseError::Syntax {
            offset: 0,
            message: format!("expected a comparison after {name:?}"),
        })?;
    let value_text = rest[len..].trim();
    let value = Rational::from_decimal_str(value_text).ok_or_else(|| ParseError::Syntax {
        offset: 0,
        message: format!(
            "expected a number after the comparison for {name:?}, found {value_text:?}"
        ),
    })?;
    Ok(Constraint::compare(
        LinearExpression::var(Variable::new(name, Domain::Real)),
        op,
        LinearExpression::constant(value),
    ))
}
