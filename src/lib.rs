pub mod container;
pub mod literal;
pub mod parser;
pub mod quoting;
pub mod syntaxing;

use std::fmt::Display;

use container::Container;
use literal::Literal;
use quoting::Quoting;
use serde::{Deserialize, Serialize};
use syntaxing::Syntaxing;

pub use parser::{parse_file, parse_notation, ParseError};

#[cfg(test)]
mod tests;

pub trait SetDebugFileName {
    fn set_debug_file_name(&mut self, file_name: &str);
}

#[derive(Debug, Clone)]
pub enum ENotationBody {
    Literal(Literal),
    Container(Container),
    Quoting(Quoting),
    Syntaxing(Syntaxing),
}

impl SetDebugFileName for ENotationBody {
    fn set_debug_file_name(&mut self, file_name: &str) {
        match self {
            ENotationBody::Container(c) => c.set_debug_file_name(file_name),
            ENotationBody::Quoting(q) => q.set_debug_file_name(file_name),
            ENotationBody::Syntaxing(s) => s.set_debug_file_name(file_name),
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
pub struct ENotation {
    pub span: DiagnosticSpan,
    pub body: ENotationBody,
}

impl SetDebugFileName for ENotation {
    fn set_debug_file_name(&mut self, file_name: &str) {
        self.span.file = Some(file_name.to_string());
        self.body.set_debug_file_name(file_name);
    }
}

#[derive(Debug, Clone)]
pub struct EFile {
    pub notations: Vec<ENotation>,
}

impl SetDebugFileName for EFile {
    fn set_debug_file_name(&mut self, file_name: &str) {
        for e in self.notations.iter_mut() {
            e.set_debug_file_name(file_name);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DiagnosticSpan {
    pub start_line: usize,
    pub start_col: usize,
    pub start_offset: usize,

    pub end_line: usize,
    pub end_col: usize,
    pub end_offset: usize,

    pub span: String,
    pub file: Option<String>,
}

impl Display for EFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for e in &self.notations {
            writeln!(f, "{}", e)?;
        }
        Ok(())
    }
}
impl Display for ENotation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use ENotationBody::*;
        match &self.body {
            Literal(l) => write!(f, "{}", l),
            Container(c) => write!(f, "{}", c),
            Quoting(q) => write!(f, "{}", q),
            Syntaxing(s) => write!(f, "{}", s),
        }
    }
}
