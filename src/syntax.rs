use std::fmt::{Display, Formatter, Result as FormatResult};
use std::ops::Range;

use num_bigint::{BigInt, BigUint};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spanned<T> {
    pub span: Span,
    pub value: T,
}

#[derive(Debug, Clone)]
pub enum ENotation {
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
        elements: Vec<Spanned<ENotation>>,
    },
    Vector {
        delimiter: Delimiter,
        elements: Vec<Spanned<ENotation>>,
    },
    Set {
        elements: Vec<Spanned<ENotation>>,
    },
    Object {
        entries: Vec<ObjectEntry>,
    },
    Quoted {
        kind: QuoteKind,
        notation: Box<Spanned<ENotation>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scalar {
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
}

impl From<Scalar> for ENotation {
    fn from(scalar: Scalar) -> Self {
        match scalar {
            Scalar::Boolean(boolean) => ENotation::Boolean(boolean),
            Scalar::Character(character) => ENotation::Character(character),
            Scalar::Integer(integer) => ENotation::Integer(integer),
            Scalar::Rational {
                numerator,
                denominator,
            } => ENotation::Rational {
                numerator,
                denominator,
            },
            Scalar::Float(float) => ENotation::Float(float),
            Scalar::String(string) => ENotation::String(string),
            Scalar::Identifier(name) => ENotation::Identifier(name),
        }
    }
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
    pub key: Spanned<String>,
    pub value: Spanned<ENotation>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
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

impl Span {
    pub fn byte_range(&self) -> Range<usize> {
        self.start..self.end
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

impl<T: Display> Display for Spanned<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(formatter, "{}", self.value)
    }
}

impl Display for ObjectEntry {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write_identifier(formatter, &self.key.value)?;
        write!(formatter, " : {}", self.value)
    }
}

impl Display for ENotation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        match self {
            ENotation::Boolean(true) => write!(formatter, "#t"),
            ENotation::Boolean(false) => write!(formatter, "#f"),
            ENotation::Character(character) => write_character(formatter, *character),
            ENotation::Integer(integer) => write!(formatter, "{integer}"),
            ENotation::Rational {
                numerator,
                denominator,
            } => write!(formatter, "{numerator}/{denominator}"),
            ENotation::Float(float) => write!(formatter, "{float}"),
            ENotation::String(string) => write_string(formatter, string),
            ENotation::Identifier(name) => write_identifier(formatter, name),
            ENotation::List {
                delimiter,
                elements,
            } => {
                write!(formatter, "{}", delimiter.open())?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, "{}", delimiter.close())
            }
            ENotation::Vector {
                delimiter,
                elements,
            } => {
                write!(formatter, "#{}", delimiter.open())?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, "{}", delimiter.close())
            }
            ENotation::Set { elements } => {
                write!(formatter, "#{{")?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, "}}")
            }
            ENotation::Object { entries } => {
                write!(formatter, "{{")?;
                write_separated(formatter, entries, ", ")?;
                write!(formatter, "}}")
            }
            ENotation::Quoted { kind, notation } => {
                write!(formatter, "{}{notation}", kind.prefix())
            }
        }
    }
}
