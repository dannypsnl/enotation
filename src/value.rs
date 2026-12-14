use std::collections::BTreeMap;
use std::fmt::{Display, Formatter, Result as FormatResult};

use num_bigint::{BigInt, BigUint};

use crate::children::{BoxedValue, ValueMap, ValueSet, Values};
use crate::parser::decimal_literal_from_text;
use crate::syntax::{
    DecimalLiteral, ENotation, FloatLiteral, KEYWORD_TAG, ObjectEntry, QuoteKind, Span, Spanned,
    grouping_keywords, write_character, write_decimal, write_identifier, write_set, write_string,
    write_tree,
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
    List { elements: Values, entries: ValueMap },
    Vector(Values),
    Set(ValueSet),
    Object(ValueMap),
    Tagged { tag: String, value: BoxedValue },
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
    pub span: Span,
    pub kind: ValueErrorKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueErrorKind {
    ZeroDenominator,
    DuplicateKey { key: String },
}

impl Display for ValueError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(formatter, "bytes {}..{}: ", self.span.start, self.span.end)?;
        match &self.kind {
            ValueErrorKind::ZeroDenominator => {
                write!(formatter, "rational with zero denominator has no value")
            }
            ValueErrorKind::DuplicateKey { key } => {
                write!(formatter, "duplicate key `{key}`")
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
    pub fn keyword(name: &str) -> Value {
        Value::Tagged {
            tag: KEYWORD_TAG.to_string(),
            value: Value::Identifier(name.to_string()).into(),
        }
    }

    pub fn keyword_name(&self) -> Option<&str> {
        match self {
            Value::Tagged { tag, value } if tag == KEYWORD_TAG => match &**value {
                Value::Identifier(name) => Some(name),
                _ => None,
            },
            _ => None,
        }
    }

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

enum ValueFrame<'notation> {
    Sequence {
        kind: SequenceKind,
        remaining: std::slice::Iter<'notation, Spanned<ENotation>>,
        values: Vec<Value>,
    },
    Keyed {
        kind: KeyedKind,
        remaining_elements: std::slice::Iter<'notation, Spanned<ENotation>>,
        remaining_entries: std::slice::Iter<'notation, ObjectEntry>,
        values: Vec<Value>,
        entries: BTreeMap<String, Value>,
        pending_key: Option<String>,
    },
    Tagged {
        tag: String,
        notation: Option<&'notation Spanned<ENotation>>,
        value: Option<Value>,
    },
}

#[derive(Clone, Copy)]
enum SequenceKind {
    Vector,
    Set,
}

#[derive(Clone, Copy)]
enum KeyedKind {
    List,
    Object,
}

enum Converted<'notation> {
    Value(Value),
    Frame(ValueFrame<'notation>),
}

impl<'notation> ValueFrame<'notation> {
    fn sequence(kind: SequenceKind, elements: &'notation [Spanned<ENotation>]) -> Self {
        ValueFrame::Sequence {
            kind,
            remaining: elements.iter(),
            values: Vec::with_capacity(elements.len()),
        }
    }

    fn keyed(
        kind: KeyedKind,
        elements: &'notation [Spanned<ENotation>],
        entries: &'notation [ObjectEntry],
    ) -> Self {
        ValueFrame::Keyed {
            kind,
            remaining_elements: elements.iter(),
            remaining_entries: entries.iter(),
            values: Vec::with_capacity(elements.len()),
            entries: BTreeMap::new(),
            pending_key: None,
        }
    }

    fn receive(&mut self, child: Value) {
        match self {
            ValueFrame::Sequence { values, .. } => values.push(child),
            ValueFrame::Keyed {
                values,
                entries,
                pending_key,
                ..
            } => match pending_key.take() {
                Some(key) => {
                    entries.insert(key, child);
                }
                None => values.push(child),
            },
            ValueFrame::Tagged { value, .. } => *value = Some(child),
        }
    }

    fn next_child(&mut self) -> Result<Option<&'notation Spanned<ENotation>>, ValueError> {
        match self {
            ValueFrame::Sequence { remaining, .. } => Ok(remaining.next()),
            ValueFrame::Keyed {
                remaining_elements,
                remaining_entries,
                entries,
                pending_key,
                ..
            } => {
                if let Some(element) = remaining_elements.next() {
                    return Ok(Some(element));
                }
                let Some(entry) = remaining_entries.next() else {
                    return Ok(None);
                };
                if entries.contains_key(&entry.key.value) {
                    return Err(ValueError {
                        span: entry.key.span,
                        kind: ValueErrorKind::DuplicateKey {
                            key: entry.key.value.clone(),
                        },
                    });
                }
                *pending_key = Some(entry.key.value.clone());
                Ok(Some(&entry.value))
            }
            ValueFrame::Tagged { notation, .. } => Ok(notation.take()),
        }
    }

    fn finish(self) -> Value {
        match self {
            ValueFrame::Keyed {
                kind: KeyedKind::List,
                values,
                entries,
                ..
            } => Value::List {
                elements: values.into(),
                entries: entries.into(),
            },
            ValueFrame::Keyed {
                kind: KeyedKind::Object,
                entries,
                ..
            } => Value::Object(entries.into()),
            ValueFrame::Sequence {
                kind: SequenceKind::Vector,
                values,
                ..
            } => Value::Vector(values.into()),
            ValueFrame::Sequence {
                kind: SequenceKind::Set,
                values,
                ..
            } => Value::Set(values.into_iter().collect()),
            ValueFrame::Tagged { tag, value, .. } => Value::Tagged {
                tag,
                value: value
                    .expect("a tag receives its value before finishing")
                    .into(),
            },
        }
    }
}

fn convert(notation: &Spanned<ENotation>) -> Result<Converted<'_>, ValueError> {
    Ok(Converted::Value(match &notation.value {
        ENotation::Boolean(boolean) => Value::Boolean(*boolean),
        ENotation::Character(character) => Value::Character(*character),
        ENotation::Integer(integer) => Value::Integer(integer.clone()),
        ENotation::Rational {
            numerator,
            denominator,
        } => match Value::rational(numerator.clone(), denominator.clone()) {
            Some(value) => value,
            None => {
                return Err(ValueError {
                    span: notation.span,
                    kind: ValueErrorKind::ZeroDenominator,
                });
            }
        },
        ENotation::Float(FloatLiteral::Finite(decimal)) => decimal_literal_value(decimal),
        ENotation::Float(FloatLiteral::PositiveInfinity) => Value::PositiveInfinity,
        ENotation::Float(FloatLiteral::NegativeInfinity) => Value::NegativeInfinity,
        ENotation::Float(FloatLiteral::NotANumber) => Value::NotANumber,
        ENotation::String(string) => Value::String(string.clone()),
        ENotation::Identifier(name) => Value::Identifier(name.clone()),
        ENotation::List {
            elements, entries, ..
        } => {
            return Ok(Converted::Frame(ValueFrame::keyed(
                KeyedKind::List,
                elements,
                entries,
            )));
        }
        ENotation::Vector { elements, .. } => {
            return Ok(Converted::Frame(ValueFrame::sequence(
                SequenceKind::Vector,
                elements,
            )));
        }
        ENotation::Set { elements } => {
            return Ok(Converted::Frame(ValueFrame::sequence(
                SequenceKind::Set,
                elements,
            )));
        }
        ENotation::Object { entries } => {
            return Ok(Converted::Frame(ValueFrame::keyed(
                KeyedKind::Object,
                &[],
                entries,
            )));
        }
        ENotation::Quoted { kind, notation } => {
            return Ok(Converted::Frame(ValueFrame::Tagged {
                tag: kind.tag_name().to_string(),
                notation: Some(notation),
                value: None,
            }));
        }
        ENotation::Tagged { tag, notation } => {
            return Ok(Converted::Frame(ValueFrame::Tagged {
                tag: tag.value.clone(),
                notation: Some(notation),
                value: None,
            }));
        }
    }))
}

impl Spanned<ENotation> {
    pub fn to_value(&self) -> Result<Value, ValueError> {
        let mut frames: Vec<ValueFrame<'_>> = Vec::new();
        let mut notation = self;
        loop {
            let mut completed = match convert(notation)? {
                Converted::Value(value) => Some(value),
                Converted::Frame(frame) => {
                    frames.push(frame);
                    None
                }
            };
            loop {
                let Some(frame) = frames.last_mut() else {
                    return Ok(completed.expect("the root completes before the frames run out"));
                };
                if let Some(value) = completed.take() {
                    frame.receive(value);
                }
                match frame.next_child()? {
                    Some(child) => {
                        notation = child;
                        break;
                    }
                    None => {
                        let frame = frames.pop().expect("the frame is open");
                        completed = Some(frame.finish());
                    }
                }
            }
        }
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

impl Display for Value {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write_tree(formatter, self, |formatter, value, pieces| match value {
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
            Value::List { elements, entries } => {
                pieces.list(
                    grouping_keywords(elements.iter(), Value::keyword_name),
                    entries.iter().map(|(key, value)| (key.as_str(), value)),
                    ')',
                );
                write!(formatter, "(")
            }
            Value::Vector(elements) => {
                pieces.sequence(grouping_keywords(elements.iter(), Value::keyword_name), ')');
                write!(formatter, "#(")
            }
            Value::Set(elements) => write_set(
                formatter,
                pieces,
                grouping_keywords(elements.iter(), Value::keyword_name),
            ),
            Value::Object(entries) => {
                pieces.object(entries.iter().map(|(key, value)| (key.as_str(), value)));
                write!(formatter, "{{")
            }
            Value::Tagged { tag, value } => {
                pieces.node(value);
                match QuoteKind::from_tag_name(tag) {
                    Some(kind) => write!(formatter, "{}", kind.prefix()),
                    None => write!(formatter, "#:{tag} "),
                }
            }
        })
    }
}
