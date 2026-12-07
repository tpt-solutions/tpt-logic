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
use tpt_logic_solver::{verify, ContractViolation};

const USAGE: &str = "usage:
  tpt-logic check <file.contract> [--require \"<clause>\"]... [--json]
  tpt-logic check --nl \"<clauses>\" [--require \"<clause>\"]... [--json]
  tpt-logic to-json \"<clauses>\" [--require \"<clause>\"]...
exit codes: 0 proven, 1 violated, 2 refused (limit, invalid, parse error, usage)";

#[derive(Default)]
struct Options {
    positional: Vec<String>,
    nl: Option<String>,
    requires: Vec<String>,
    json: bool,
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

    match verify(&contract) {
        Ok(proof) => {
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
                    println!("note: integer/boolean variables were relaxed to reals");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(ContractViolation::Violated {
            index,
            label,
            relaxed,
            witness,
        }) => {
            if opts.json {
                let w: Vec<String> = witness
                    .iter()
                    .map(|(n, v)| format!("{}:{}", json_str(n), json_str(&show(v))))
                    .collect();
                println!(
                    "{{\"result\":\"violated\",\"index\":{index},\"label\":{},\"relaxed\":{relaxed},\"witness\":{{{}}}}}",
                    json_str(&label),
                    w.join(",")
                );
            } else {
                println!("VIOLATED: {label} is not entailed by the requires");
                if witness.is_empty() {
                    println!("  witness unavailable (the solver could not certify a model)");
                } else {
                    println!("  witness, a model of the requires that breaks {label}:");
                    for (name, value) in &witness {
                        println!("    {name} = {}", show(value));
                    }
                }
                if relaxed {
                    println!("  note: integer/boolean variables were relaxed; the witness is a real model");
                }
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
