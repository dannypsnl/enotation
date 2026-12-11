use std::fmt::{Display, Formatter, Result as FormatResult};
use std::ops::Range;

use num_bigint::{BigInt, BigUint};
use serde::{Deserialize, Serialize};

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
    Float(FloatLiteral),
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FloatLiteral {
    Finite(DecimalLiteral),
    PositiveInfinity,
    NegativeInfinity,
    NotANumber,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecimalLiteral {
    pub negative: bool,
    pub digits: BigUint,
    pub digits_after_point: usize,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DiagnosticSpan {
    pub start_line: usize,
    pub start_column: usize,
    pub start_offset: usize,

    pub end_line: usize,
    pub end_column: usize,
    pub end_offset: usize,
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

impl DiagnosticSpan {
    pub fn byte_range(&self) -> Range<usize> {
        self.start_offset..self.end_offset
    }

    pub fn source_text<'source>(&self, source: &'source str) -> &'source str {
        &source[self.byte_range()]
    }
}

pub(crate) fn write_separated<T: Display>(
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

pub(crate) fn write_character(formatter: &mut Formatter<'_>, character: char) -> FormatResult {
    match character {
        ' ' => write!(formatter, "#\\space"),
        '\t' => write!(formatter, "#\\tab"),
        '\r' => write!(formatter, "#\\return"),
        '\n' => write!(formatter, "#\\newline"),
        character => write!(formatter, "#\\{character}"),
    }
}

pub(crate) fn write_string(formatter: &mut Formatter<'_>, string: &str) -> FormatResult {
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

pub(crate) fn write_identifier(formatter: &mut Formatter<'_>, name: &str) -> FormatResult {
    if crate::parser::is_plain_identifier(name) {
        write!(formatter, "{name}")
    } else {
        write!(formatter, "|{name}|")
    }
}

pub(crate) fn write_decimal(
    formatter: &mut Formatter<'_>,
    negative: bool,
    digits: &BigUint,
    digits_after_point: usize,
) -> FormatResult {
    let digits = format!("{digits:0>width$}", width = digits_after_point + 1);
    let (integer_part, fraction_part) = digits.split_at(digits.len() - digits_after_point);
    let fraction_part = if fraction_part.is_empty() {
        "0"
    } else {
        fraction_part
    };
    let sign = if negative { "-" } else { "" };
    write!(formatter, "{sign}{integer_part}.{fraction_part}")
}

impl Display for DecimalLiteral {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write_decimal(
            formatter,
            self.negative,
            &self.digits,
            self.digits_after_point,
        )
    }
}

impl Display for FloatLiteral {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        match self {
            FloatLiteral::Finite(decimal) => write!(formatter, "{decimal}"),
            FloatLiteral::PositiveInfinity => write!(formatter, "+inf.0"),
            FloatLiteral::NegativeInfinity => write!(formatter, "-inf.0"),
            FloatLiteral::NotANumber => write!(formatter, "+nan.0"),
        }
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
            ENotationBody::Float(float) => write!(formatter, "{float}"),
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
