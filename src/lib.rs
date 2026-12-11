pub mod parser;

use std::fmt::{Display, Formatter, Result as FormatResult};

use num_bigint::{BigInt, BigUint};
use serde::{Deserialize, Serialize};

pub use parser::{ParseError, parse_file, parse_notation};

#[cfg(test)]
mod tests;

pub trait SetDebugFileName {
    fn set_debug_file_name(&mut self, file_name: &str);
}

#[derive(Debug, Clone)]
pub struct EFile {
    pub notations: Vec<ENotation>,
}

#[derive(Debug, Clone)]
pub struct ENotation {
    pub span: DiagnosticSpan,
    pub body: ENotationBody,
}

#[derive(Debug, Clone)]
pub enum ENotationBody {
    Boolean(bool),
    Character(char),
    Integer(BigInt),
    Rational {
        numerator: BigInt,
        denominator: BigUint,
    },
    Float(f64),
    String(String),
    Identifier(String),
    List {
        delimiter: Delimiter,
        elements: Vec<ENotation>,
    },
    Vector {
        delimiter: Delimiter,
        elements: Vec<ENotation>,
    },
    Set {
        elements: Vec<ENotation>,
    },
    Object {
        entries: Vec<ObjectEntry>,
    },
    Quoted {
        kind: QuoteKind,
        notation: Box<ENotation>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    Parenthesis,
    Bracket,
}

#[derive(Debug, Clone)]
pub struct ObjectEntry {
    pub key: String,
    pub value: ENotation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteKind {
    Quote,
    Quasiquote,
    Unquote,
    UnquoteSplicing,
    Syntax,
    Quasisyntax,
    Unsyntax,
    UnsyntaxSplicing,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DiagnosticSpan {
    pub start_line: usize,
    pub start_column: usize,
    pub start_offset: usize,

    pub end_line: usize,
    pub end_column: usize,
    pub end_offset: usize,

    pub text: String,
    pub file: Option<String>,
}

impl Delimiter {
    pub fn open(self) -> char {
        match self {
            Delimiter::Parenthesis => '(',
            Delimiter::Bracket => '[',
        }
    }

    pub fn close(self) -> char {
        match self {
            Delimiter::Parenthesis => ')',
            Delimiter::Bracket => ']',
        }
    }
}

impl QuoteKind {
    pub fn prefix(self) -> &'static str {
        match self {
            QuoteKind::Quote => "'",
            QuoteKind::Quasiquote => "`",
            QuoteKind::Unquote => ",",
            QuoteKind::UnquoteSplicing => ",@",
            QuoteKind::Syntax => "#'",
            QuoteKind::Quasisyntax => "#`",
            QuoteKind::Unsyntax => "#,",
            QuoteKind::UnsyntaxSplicing => "#,@",
        }
    }
}

impl SetDebugFileName for EFile {
    fn set_debug_file_name(&mut self, file_name: &str) {
        for notation in self.notations.iter_mut() {
            notation.set_debug_file_name(file_name);
        }
    }
}

impl SetDebugFileName for ENotation {
    fn set_debug_file_name(&mut self, file_name: &str) {
        self.span.file = Some(file_name.to_string());
        match &mut self.body {
            ENotationBody::List { elements, .. }
            | ENotationBody::Vector { elements, .. }
            | ENotationBody::Set { elements } => {
                for element in elements.iter_mut() {
                    element.set_debug_file_name(file_name);
                }
            }
            ENotationBody::Object { entries } => {
                for entry in entries.iter_mut() {
                    entry.value.set_debug_file_name(file_name);
                }
            }
            ENotationBody::Quoted { notation, .. } => notation.set_debug_file_name(file_name),
            _ => {}
        }
    }
}

fn write_separated<T: Display>(
    formatter: &mut Formatter<'_>,
    items: &[T],
    separator: &str,
) -> FormatResult {
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            write!(formatter, "{separator}")?;
        }
        write!(formatter, "{item}")?;
    }
    Ok(())
}

fn write_character(formatter: &mut Formatter<'_>, character: char) -> FormatResult {
    match character {
        ' ' => write!(formatter, "#\\space"),
        '\t' => write!(formatter, "#\\tab"),
        '\r' => write!(formatter, "#\\return"),
        '\n' => write!(formatter, "#\\newline"),
        character => write!(formatter, "#\\{character}"),
    }
}

fn write_float(formatter: &mut Formatter<'_>, float: f64) -> FormatResult {
    let decimal = float.to_string();
    if float.is_finite() && !decimal.contains('.') {
        write!(formatter, "{decimal}.0")
    } else {
        write!(formatter, "{decimal}")
    }
}

fn write_string(formatter: &mut Formatter<'_>, string: &str) -> FormatResult {
    write!(formatter, "\"")?;
    for character in string.chars() {
        match character {
            '"' => write!(formatter, "\\\"")?,
            '\\' => write!(formatter, "\\\\")?,
            '\n' => write!(formatter, "\\n")?,
            '\t' => write!(formatter, "\\t")?,
            '\r' => write!(formatter, "\\r")?,
            '\0' => write!(formatter, "\\0")?,
            character => write!(formatter, "{character}")?,
        }
    }
    write!(formatter, "\"")
}

fn write_identifier(formatter: &mut Formatter<'_>, name: &str) -> FormatResult {
    if parser::is_plain_identifier(name) {
        write!(formatter, "{name}")
    } else {
        write!(formatter, "|{name}|")
    }
}

impl Display for EFile {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        for notation in &self.notations {
            writeln!(formatter, "{notation}")?;
        }
        Ok(())
    }
}

impl Display for ENotation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(formatter, "{}", self.body)
    }
}

impl Display for ObjectEntry {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write_identifier(formatter, &self.key)?;
        write!(formatter, " : {}", self.value)
    }
}

impl Display for ENotationBody {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        match self {
            ENotationBody::Boolean(true) => write!(formatter, "#t"),
            ENotationBody::Boolean(false) => write!(formatter, "#f"),
            ENotationBody::Character(character) => write_character(formatter, *character),
            ENotationBody::Integer(integer) => write!(formatter, "{integer}"),
            ENotationBody::Rational {
                numerator,
                denominator,
            } => write!(formatter, "{numerator}/{denominator}"),
            ENotationBody::Float(float) => write_float(formatter, *float),
            ENotationBody::String(string) => write_string(formatter, string),
            ENotationBody::Identifier(name) => write_identifier(formatter, name),
            ENotationBody::List {
                delimiter,
                elements,
            } => {
                write!(formatter, "{}", delimiter.open())?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, "{}", delimiter.close())
            }
            ENotationBody::Vector {
                delimiter,
                elements,
            } => {
                write!(formatter, "#{}", delimiter.open())?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, "{}", delimiter.close())
            }
            ENotationBody::Set { elements } => {
                write!(formatter, "#{{")?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, "}}")
            }
            ENotationBody::Object { entries } => {
                write!(formatter, "{{")?;
                write_separated(formatter, entries, ", ")?;
                write!(formatter, "}}")
            }
            ENotationBody::Quoted { kind, notation } => {
                write!(formatter, "{}{notation}", kind.prefix())
            }
        }
    }
}
