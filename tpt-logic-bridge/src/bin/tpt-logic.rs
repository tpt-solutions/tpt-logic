//! `tpt-logic`: checks contracts from the command line.
//!
//! ```text
//! tpt-logic check <file.contract> [--require "<clause>"]... [--json]
//! tpt-logic check --nl "<clauses>" [--require "<clause>"]... [--json]
//! tpt-logic to-json "<clauses>" [--require "<clause>"]...
//! ```
//!
//! * `check` on a file verifies the file's `ensures` under its `requires`, plus
//!   any `--require` clauses added on the command line.
//! * `check --nl` treats the natural-language clauses as the `ensures`.
//! * `--require` clauses use the same natural-language grammar as `--nl`. A
//!   variable takes the domain the file declares for it.
//! * `to-json` writes the clauses as a `.contract` document.
//!
//! Exit codes: `0` proven, `1` violated, `2` refused (solver limit, invalid
//! contract, parse error, or bad usage).

use std::process::ExitCode;

use tpt_logic_ast::{Constraint, Contract, Domain, Rational};
use tpt_logic_bridge::load_contract_file;
use tpt_logic_parser::{contract_to_json, parse_natural};
use tpt_logic_solver::{check_certificate, verify, verify_certified, ContractViolation};

const USAGE: &str = "usage:
  tpt-logic check <file.contract> [--require \"<clause>\"]... [--json] [--cert]
  tpt-logic check --nl \"<clauses>\" [--require \"<clause>\"]... [--json]
  tpt-logic to-json \"<clauses>\" [--require \"<clause>\"]...
exit codes: 0 proven, 1 violated, 2 refused (limit, invalid, parse error, usage)";

#[derive(Default)]
struct Options {
    positional: Vec<String>,
    nl: Option<String>,
    requires: Vec<String>,
    json: bool,
    cert: bool,
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match run(&argv) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("tpt-logic: {message}");
            if message.starts_with("usage") {
                eprintln!("{USAGE}");
            }
            ExitCode::from(2)
        }
    }
}

fn run(argv: &[String]) -> Result<ExitCode, String> {
    let (command, rest) = argv
        .split_first()
        .ok_or_else(|| "usage: missing command".to_string())?;
    let opts = parse_options(rest)?;
    match command.as_str() {
        "check" => check(opts),
        "to-json" => to_json(opts),
        other => Err(format!("usage: unknown command {other:?}")),
    }
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => opts.json = true,
            "--cert" => opts.cert = true,
            "--require" => {
                let value = it
                    .next()
                    .ok_or_else(|| "usage: --require needs a clause".to_string())?;
                opts.requires.push(value.clone());
            }
            "--nl" => {
                let value = it
                    .next()
                    .ok_or_else(|| "usage: --nl needs clauses".to_string())?;
                if opts.nl.replace(value.clone()).is_some() {
                    return Err("usage: --nl given twice".to_string());
                }
            }
            flag if flag.starts_with("--") => {
                return Err(format!("usage: unknown option {flag:?}"))
            }
            _ => opts.positional.push(arg.clone()),
        }
    }
    Ok(opts)
}

/// Parses `--require` clauses, giving each variable the domain the contract declares for it.
fn extra_requires(opts: &Options, base: &Contract) -> Result<Vec<Constraint>, String> {
    let mut domains: Vec<(String, Domain)> = Vec::new();
    for v in base.variables() {
        domains.push((v.name, v.domain));
    }
    let mut out = Vec::new();
    for clause in &opts.requires {
        let mut parsed = parse_natural(clause).map_err(|e| format!("--require: {e}"))?;
        for c in &mut parsed {
            for (_, v) in &mut c.lhs.terms {
                if let Some((_, d)) = domains.iter().find(|(n, _)| *n == v.name) {
                    v.domain = *d;
                }
            }
        }
        out.append(&mut parsed);
    }
    Ok(out)
}

fn check(opts: Options) -> Result<ExitCode, String> {
    let mut contract = match (&opts.nl, opts.positional.as_slice()) {
        (Some(clauses), []) => Contract {
            requires: Vec::new(),
            ensures: parse_natural(clauses).map_err(|e| format!("--nl: {e}"))?,
        },
        (None, [file]) => load_contract_file(file).map_err(|e| format!("{file}: {e}"))?,
        (Some(_), _) => return Err("usage: give either a file or --nl, not both".to_string()),
        (None, _) => return Err("usage: check needs one .contract file or --nl".to_string()),
    };
    let extra = extra_requires(&opts, &contract)?;
    contract.requires.extend(extra);

    let outcome = if opts.cert {
        verify_certified(&contract).map(|(proof, certs)| {
            let valid = certs.iter().all(|c| check_certificate(&contract, c));
            (proof, Some((certs.len(), valid)))
        })
    } else {
        verify(&contract).map(|proof| (proof, None))
    };
    match outcome {
        Ok((proof, certified)) => {
            let labels: Vec<String> = proof
                .proven
                .iter()
                .map(|&i| label_or_index(&contract, i))
                .collect();
            if opts.json {
                println!(
                    "{{\"result\":\"proven\",\"proven\":[{}],\"steps\":{},\"relaxed\":{}}}",
                    labels
                        .iter()
                        .map(|l| json_str(l))
                        .collect::<Vec<_>>()
                        .join(","),
                    proof.steps,
                    proof.relaxed
                );
            } else {
                println!(
                    "PROVEN: {} ensures hold: {}",
                    labels.len(),
                    labels.join(", ")
                );
                if proof.relaxed {
                    println!(
                        "note: integer/boolean variables were decided exactly by branch-and-bound"
                    );
                }
            }
            if let Some((count, valid)) = certified {
                if !valid {
                    return Err("internal: a certificate failed its independent check".to_string());
                }
                if !opts.json {
                    println!("certificates: {count} checked, all valid");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(violation @ ContractViolation::Violated { .. }) => {
            let explanation = violation.explanation();
            let ContractViolation::Violated {
                index,
                label,
                relaxed,
                witness,
            } = violation
            else {
                unreachable!("matched Violated above")
            };
            if opts.json {
                let w: Vec<String> = witness
                    .iter()
                    .map(|(n, v)| format!("{}:{}", json_str(n), json_str(&show(v))))
                    .collect();
                println!(
                    "{{\"result\":\"violated\",\"index\":{index},\"label\":{},\"relaxed\":{relaxed},\"witness\":{{{}}},\"explanation\":{}}}",
                    json_str(&label),
                    w.join(","),
                    json_str(&explanation)
                );
            } else {
                println!("VIOLATED: {explanation}");
            }
            Ok(ExitCode::from(1))
        }
        Err(other) => {
            let kind = match other {
                ContractViolation::SolverLimitExceeded { .. } => "limit",
                _ => "invalid",
            };
            if opts.json {
                println!(
                    "{{\"result\":\"refused\",\"kind\":\"{kind}\",\"message\":{}}}",
                    json_str(&other.to_string())
                );
            } else {
                println!("REFUSED: {other}");
            }
            Ok(ExitCode::from(2))
        }
    }
}

fn to_json(opts: Options) -> Result<ExitCode, String> {
    let [clauses] = opts.positional.as_slice() else {
        return Err("usage: to-json takes one quoted clause list".to_string());
    };
    let ensures = parse_natural(clauses).map_err(|e| format!("{e}"))?;
    let mut contract = Contract {
        requires: Vec::new(),
        ensures,
    };
    let extra = extra_requires(&opts, &contract)?;
    contract.requires = extra;
    let text = contract_to_json(&contract).map_err(|e| format!("refused: {e}"))?;
    print!("{text}");
    Ok(ExitCode::SUCCESS)
}

fn label_or_index(contract: &Contract, index: usize) -> String {
    let label = &contract.ensures[index].label;
    if label.is_empty() {
        format!("ensures[{index}]")
    } else {
        label.clone()
    }
}

/// A decimal when the value has a finite one, otherwise the exact fraction.
fn show(r: &Rational) -> String {
    r.to_decimal_string().unwrap_or_else(|| r.to_string())
}

/// A JSON string literal. Escapes quotes, backslashes and control characters.
fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
