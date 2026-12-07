//! Parse errors and the structural limits enforced by the parser.

use std::fmt;

/// Hard structural bounds. Exceeding any of them is reported as
/// [`ParseError::MaliciousPayload`] and parsing aborts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Maximum size of a whole JSON document or natural-language prompt.
    pub max_input_bytes: usize,
    /// Maximum nesting depth of arrays and objects.
    pub max_depth: usize,
    /// Maximum items in an array or members in an object.
    pub max_items: usize,
    /// Maximum length of a string literal.
    pub max_string_bytes: usize,
    /// Maximum length of a numeric literal.
    pub max_number_bytes: usize,
    /// Maximum length of a variable name.
    pub max_name_bytes: usize,
    /// Maximum terms in one linear expression.
    pub max_terms: usize,
    /// Maximum distinct declared variables.
    pub max_variables: usize,
    /// Maximum constraints in one contract section or natural-language prompt.
    pub max_constraints: usize,
}

impl Limits {
    /// The limits used by [`crate::parse_contract`] and [`crate::parse_natural`].
    pub const DEFAULT: Limits = Limits {
        max_input_bytes: 64 * 1024,
        max_depth: 16,
        max_items: 1024,
        max_string_bytes: 256,
        max_number_bytes: 1100,
        max_name_bytes: 64,
        max_terms: 256,
        max_variables: 256,
        max_constraints: 1024,
    };
}

/// Errors returned by the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// The text is not well-formed JSON, or not well-formed natural language.
    Syntax {
        /// Byte offset of the problem in the input.
        offset: usize,
        /// Human-readable description.
        message: String,
    },
    /// The document is well-formed but does not match the contract schema.
    Schema {
        /// Human-readable description, including the JSON path where possible.
        message: String,
    },
    /// The input tries to bypass a structural bound, smuggle duplicate keys,
    /// or otherwise looks adversarial. Parsing aborted.
    MaliciousPayload {
        /// Why the input was rejected.
        reason: String,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Syntax { offset, message } => {
                write!(f, "syntax error at byte {offset}: {message}")
            }
            ParseError::Schema { message } => write!(f, "schema error: {message}"),
            ParseError::MaliciousPayload { reason } => write!(f, "malicious payload: {reason}"),
        }
    }
}

impl std::error::Error for ParseError {}
