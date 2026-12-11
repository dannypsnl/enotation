use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter, Result as FormatResult};

use num_bigint::{BigInt, BigUint};

use crate::parser::decimal_literal_from_text;
use crate::syntax::{
    DecimalLiteral, DiagnosticSpan, ENotation, ENotationBody, FloatLiteral, QuoteKind,
    write_character, write_decimal, write_identifier, write_separated, write_string,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Value {
    Boolean(bool),
    Character(char),
    Integer(BigInt),
    Rational(Rational),
    Decimal(Decimal),
    PositiveInfinity,
    NegativeInfinity,
    NotANumber,
    String(String),
    Identifier(String),
    List(Vec<Value>),
    Vector(Vec<Value>),
    Set(BTreeSet<Value>),
    Object(BTreeMap<String, Value>),
    Quoted { kind: QuoteKind, value: Box<Value> },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rational {
    pub(crate) numerator: BigInt,
    pub(crate) denominator: BigUint,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Decimal {
    pub(crate) negative: bool,
    pub(crate) digits: BigUint,
    pub(crate) digits_after_point: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError {
    pub span: DiagnosticSpan,
    pub kind: ValueErrorKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueErrorKind {
    ZeroDenominator,
    DuplicateObjectKey { key: String },
}

impl Display for ValueError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(
            formatter,
            "{}:{}: ",
            self.span.start_line, self.span.start_column
        )?;
        match &self.kind {
            ValueErrorKind::ZeroDenominator => {
                write!(formatter, "rational with zero denominator has no value")
            }
            ValueErrorKind::DuplicateObjectKey { key } => {
                write!(formatter, "object has duplicate key `{key}`")
            }
        }
    }
}

impl std::error::Error for ValueError {}

pub(crate) fn greatest_common_divisor(mut left: BigUint, mut right: BigUint) -> BigUint {
    while right != BigUint::ZERO {
        let remainder = &left % &right;
        left = right;
        right = remainder;
    }
    left
}

impl Rational {
    pub fn numerator(&self) -> &BigInt {
        &self.numerator
    }

    pub fn denominator(&self) -> &BigUint {
        &self.denominator
    }
}

impl Decimal {
    pub fn negative(&self) -> bool {
        self.negative
    }

    pub fn digits(&self) -> &BigUint {
        &self.digits
    }

    pub fn digits_after_point(&self) -> usize {
        self.digits_after_point
    }

    pub fn to_f64(&self) -> f64 {
        self.to_string()
            .parse()
            .expect("decimal syntax accepted by f64")
    }
}

impl Value {
    pub fn rational(numerator: BigInt, denominator: BigUint) -> Option<Value> {
        if denominator == BigUint::ZERO {
            return None;
        }
        let divisor = greatest_common_divisor(numerator.magnitude().clone(), denominator.clone());
        let numerator = numerator / BigInt::from(divisor.clone());
        let denominator = denominator / divisor;
        if denominator == BigUint::from(1u8) {
            Some(Value::Integer(numerator))
        } else {
            Some(Value::Rational(Rational {
                numerator,
                denominator,
            }))
        }
    }

    pub fn decimal(negative: bool, digits: BigUint, digits_after_point: usize) -> Value {
        let ten = BigUint::from(10u8);
        let mut digits = digits;
        let mut digits_after_point = digits_after_point;
        while digits_after_point > 0 && &digits % &ten == BigUint::ZERO {
            digits /= &ten;
            digits_after_point -= 1;
        }
        Value::Decimal(Decimal {
            negative: negative && digits != BigUint::ZERO,
            digits,
            digits_after_point,
        })
    }

    pub fn to_f64(&self) -> Option<f64> {
        match self {
            Value::Integer(integer) => integer.to_string().parse().ok(),
            Value::Rational(rational) => {
                let numerator: f64 = rational.numerator.to_string().parse().ok()?;
                let denominator: f64 = rational.denominator.to_string().parse().ok()?;
                Some(numerator / denominator)
            }
            Value::Decimal(decimal) => Some(decimal.to_f64()),
            Value::PositiveInfinity => Some(f64::INFINITY),
            Value::NegativeInfinity => Some(f64::NEG_INFINITY),
            Value::NotANumber => Some(f64::NAN),
            _ => None,
        }
    }
}

impl From<f64> for Value {
    fn from(float: f64) -> Self {
        if float.is_nan() {
            Value::NotANumber
        } else if float == f64::INFINITY {
            Value::PositiveInfinity
        } else if float == f64::NEG_INFINITY {
            Value::NegativeInfinity
        } else {
            decimal_literal_value(&decimal_literal_from_text(&float.to_string()))
        }
    }
}

fn decimal_literal_value(literal: &DecimalLiteral) -> Value {
    Value::decimal(
        literal.negative,
        literal.digits.clone(),
        literal.digits_after_point,
    )
}

fn values_of(elements: &[ENotation]) -> Result<Vec<Value>, ValueError> {
    elements.iter().map(ENotation::to_value).collect()
}

impl ENotation {
    pub fn to_value(&self) -> Result<Value, ValueError> {
        let fail = |kind| {
            Err(ValueError {
                span: self.span,
                kind,
            })
        };
        Ok(match &self.body {
            ENotationBody::Boolean(boolean) => Value::Boolean(*boolean),
            ENotationBody::Character(character) => Value::Character(*character),
            ENotationBody::Integer(integer) => Value::Integer(integer.clone()),
            ENotationBody::Rational {
                numerator,
                denominator,
            } => match Value::rational(numerator.clone(), denominator.clone()) {
                Some(value) => value,
                None => return fail(ValueErrorKind::ZeroDenominator),
            },
            ENotationBody::Float(FloatLiteral::Finite(decimal)) => decimal_literal_value(decimal),
            ENotationBody::Float(FloatLiteral::PositiveInfinity) => Value::PositiveInfinity,
            ENotationBody::Float(FloatLiteral::NegativeInfinity) => Value::NegativeInfinity,
            ENotationBody::Float(FloatLiteral::NotANumber) => Value::NotANumber,
            ENotationBody::String(string) => Value::String(string.clone()),
            ENotationBody::Identifier(name) => Value::Identifier(name.clone()),
            ENotationBody::List { elements, .. } => Value::List(values_of(elements)?),
            ENotationBody::Vector { elements, .. } => Value::Vector(values_of(elements)?),
            ENotationBody::Set { elements } => {
                Value::Set(values_of(elements)?.into_iter().collect())
            }
            ENotationBody::Object { entries } => {
                let mut object = BTreeMap::new();
                for entry in entries {
                    if object.contains_key(&entry.key) {
                        return Err(ValueError {
                            span: entry.value.span,
                            kind: ValueErrorKind::DuplicateObjectKey {
                                key: entry.key.clone(),
                            },
                        });
                    }
                    object.insert(entry.key.clone(), entry.value.to_value()?);
                }
                Value::Object(object)
            }
            ENotationBody::Quoted { kind, notation } => Value::Quoted {
                kind: *kind,
                value: Box::new(notation.to_value()?),
            },
        })
    }
}

impl Display for Decimal {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write_decimal(
            formatter,
            self.negative,
            &self.digits,
            self.digits_after_point,
        )
    }
}

impl Display for Rational {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(formatter, "{}/{}", self.numerator, self.denominator)
    }
}

struct ObjectEntryDisplay<'value>(&'value str, &'value Value);

impl Display for ObjectEntryDisplay<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write_identifier(formatter, self.0)?;
        write!(formatter, " : {}", self.1)
    }
}

impl Display for Value {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        match self {
            Value::Boolean(true) => write!(formatter, "#t"),
            Value::Boolean(false) => write!(formatter, "#f"),
            Value::Character(character) => write_character(formatter, *character),
            Value::Integer(integer) => write!(formatter, "{integer}"),
            Value::Rational(rational) => write!(formatter, "{rational}"),
            Value::Decimal(decimal) => write!(formatter, "{decimal}"),
            Value::PositiveInfinity => write!(formatter, "+inf.0"),
            Value::NegativeInfinity => write!(formatter, "-inf.0"),
            Value::NotANumber => write!(formatter, "+nan.0"),
            Value::String(string) => write_string(formatter, string),
            Value::Identifier(name) => write_identifier(formatter, name),
            Value::List(elements) => {
                write!(formatter, "(")?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, ")")
            }
            Value::Vector(elements) => {
                write!(formatter, "#(")?;
                write_separated(formatter, elements, " ")?;
                write!(formatter, ")")
            }
            Value::Set(elements) => {
                write!(formatter, "#{{")?;
                write_separated(formatter, &elements.iter().collect::<Vec<_>>(), " ")?;
                write!(formatter, "}}")
            }
            Value::Object(entries) => {
                let entries: Vec<_> = entries
                    .iter()
                    .map(|(key, value)| ObjectEntryDisplay(key, value))
                    .collect();
                write!(formatter, "{{")?;
                write_separated(formatter, &entries, ", ")?;
                write!(formatter, "}}")
            }
            Value::Quoted { kind, value } => write!(formatter, "{}{value}", kind.prefix()),
        }
    }
}
