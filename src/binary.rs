use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter, Result as FormatResult};
use std::io::{self, Read, Write};
use std::ops::Range;

use num_bigint::{BigInt, BigUint, Sign};

use crate::parser::is_tag_name;
use crate::value::{Decimal, Rational, Value, greatest_common_divisor};

const TAG_FALSE: u8 = 0x00;
const TAG_TRUE: u8 = 0x01;
const TAG_NOT_A_NUMBER: u8 = 0x02;
const TAG_POSITIVE_INFINITY: u8 = 0x03;
const TAG_NEGATIVE_INFINITY: u8 = 0x04;
const TAG_CHARACTER: u8 = 0x05;
const TAG_INTEGER: u8 = 0x06;
const TAG_RATIONAL: u8 = 0x07;
const TAG_DECIMAL: u8 = 0x08;
const TAG_STRING: u8 = 0x09;
const TAG_IDENTIFIER: u8 = 0x0A;
const TAG_LIST: u8 = 0x0B;
const TAG_VECTOR: u8 = 0x0C;
const TAG_SET: u8 = 0x0D;
const TAG_OBJECT: u8 = 0x0E;
const TAG_TAGGED: u8 = 0x0F;

const MAXIMUM_NESTING_DEPTH: usize = 128;

#[derive(Debug)]
pub struct BinaryDecodeError {
    pub offset: usize,
    pub kind: BinaryDecodeErrorKind,
}

#[derive(Debug)]
pub enum BinaryDecodeErrorKind {
    UnexpectedEndOfInput,
    UnknownTag(u8),
    NonMinimalVarint,
    VarintOverflow,
    NonMinimalInteger,
    NonCanonicalRational,
    NonCanonicalDecimal,
    InvalidCharacter,
    InvalidUtf8,
    UnsortedOrDuplicateSetElements,
    UnsortedOrDuplicateKeys,
    TrailingBytes,
    NestingTooDeep,
    InvalidTagName,
    InputOutput(io::Error),
}

impl Display for BinaryDecodeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(formatter, "byte {}: ", self.offset)?;
        match &self.kind {
            BinaryDecodeErrorKind::UnexpectedEndOfInput => {
                write!(formatter, "unexpected end of input")
            }
            BinaryDecodeErrorKind::UnknownTag(tag) => write!(formatter, "unknown tag {tag:#04x}"),
            BinaryDecodeErrorKind::NonMinimalVarint => write!(formatter, "varint is not minimal"),
            BinaryDecodeErrorKind::VarintOverflow => {
                write!(formatter, "varint does not fit in 64 bits")
            }
            BinaryDecodeErrorKind::NonMinimalInteger => {
                write!(formatter, "integer bytes are not minimal")
            }
            BinaryDecodeErrorKind::NonCanonicalRational => {
                write!(
                    formatter,
                    "rational is not reduced or its denominator is below 2"
                )
            }
            BinaryDecodeErrorKind::NonCanonicalDecimal => {
                write!(formatter, "decimal has trailing zero digits")
            }
            BinaryDecodeErrorKind::InvalidCharacter => {
                write!(formatter, "character is not a Unicode scalar value")
            }
            BinaryDecodeErrorKind::InvalidUtf8 => write!(formatter, "text is not valid UTF-8"),
            BinaryDecodeErrorKind::InvalidTagName => {
                write!(
                    formatter,
                    "tag name is neither of the form prefix/name nor reserved"
                )
            }
            BinaryDecodeErrorKind::UnsortedOrDuplicateSetElements => {
                write!(formatter, "set elements are not strictly ascending")
            }
            BinaryDecodeErrorKind::UnsortedOrDuplicateKeys => {
                write!(formatter, "keys are not strictly ascending")
            }
            BinaryDecodeErrorKind::TrailingBytes => {
                write!(formatter, "trailing bytes after value")
            }
            BinaryDecodeErrorKind::NestingTooDeep => {
                write!(formatter, "nesting deeper than {MAXIMUM_NESTING_DEPTH}")
            }
            BinaryDecodeErrorKind::InputOutput(error) => write!(formatter, "read error: {error}"),
        }
    }
}

impl std::error::Error for BinaryDecodeError {}

pub fn encode_value(value: &Value) -> Vec<u8> {
    let mut output = Vec::new();
    encode_into(value, &mut output);
    output
}

pub fn encode_values(values: &[Value]) -> Vec<u8> {
    let mut output = Vec::new();
    for value in values {
        encode_into(value, &mut output);
    }
    output
}

pub fn write_value<Writer: Write>(writer: &mut Writer, value: &Value) -> io::Result<()> {
    writer.write_all(&encode_value(value))
}

fn write_varint(output: &mut Vec<u8>, mut value: u64) {
    loop {
        let low_bits = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            output.push(low_bits);
            return;
        }
        output.push(low_bits | 0x80);
    }
}

fn write_length(output: &mut Vec<u8>, length: usize) {
    write_varint(output, length as u64);
}

fn write_signed(output: &mut Vec<u8>, integer: &BigInt) {
    let bytes = integer.to_signed_bytes_be();
    write_length(output, bytes.len());
    output.extend_from_slice(&bytes);
}

fn write_unsigned(output: &mut Vec<u8>, integer: &BigUint) {
    let bytes = integer.to_bytes_be();
    write_length(output, bytes.len());
    output.extend_from_slice(&bytes);
}

fn write_text(output: &mut Vec<u8>, text: &str) {
    write_length(output, text.len());
    output.extend_from_slice(text.as_bytes());
}

fn encode_decimal(output: &mut Vec<u8>, decimal: &Decimal) {
    let sign = if decimal.negative {
        Sign::Minus
    } else {
        Sign::Plus
    };
    output.push(TAG_DECIMAL);
    write_length(output, decimal.digits_after_point);
    write_signed(output, &BigInt::from_biguint(sign, decimal.digits.clone()));
}

enum EncodeTask<'value> {
    Encode(&'value Value),
    Key(&'value str),
    Length(usize),
    RecordSetElementStart,
    SortSetElements { count: usize },
}

fn sort_set_elements(output: &mut Vec<u8>, element_starts: Vec<usize>) {
    let Some(&first_start) = element_starts.first() else {
        return;
    };
    let ends = element_starts.iter().skip(1).copied().chain([output.len()]);
    let mut elements: Vec<Range<usize>> = element_starts
        .iter()
        .copied()
        .zip(ends)
        .map(|(start, end)| start..end)
        .collect();
    if elements.is_sorted_by(|left, right| output[left.clone()] <= output[right.clone()]) {
        return;
    }
    elements.sort_by(|left, right| output[left.clone()].cmp(&output[right.clone()]));
    let mut sorted = Vec::with_capacity(output.len() - first_start);
    for element in elements {
        sorted.extend_from_slice(&output[element]);
    }
    output.truncate(first_start);
    output.extend_from_slice(&sorted);
}

fn encode_into(root: &Value, output: &mut Vec<u8>) {
    let mut tasks = Vec::new();
    let mut set_element_starts = Vec::new();
    let mut root = Some(EncodeTask::Encode(root));
    while let Some(task) = root.take().or_else(|| tasks.pop()) {
        let value = match task {
            EncodeTask::Encode(value) => value,
            EncodeTask::Key(key) => {
                write_text(output, key);
                continue;
            }
            EncodeTask::Length(length) => {
                write_length(output, length);
                continue;
            }
            EncodeTask::RecordSetElementStart => {
                set_element_starts.push(output.len());
                continue;
            }
            EncodeTask::SortSetElements { count } => {
                let starts = set_element_starts.split_off(set_element_starts.len() - count);
                sort_set_elements(output, starts);
                continue;
            }
        };
        match value {
            Value::Boolean(false) => output.push(TAG_FALSE),
            Value::Boolean(true) => output.push(TAG_TRUE),
            Value::NotANumber => output.push(TAG_NOT_A_NUMBER),
            Value::PositiveInfinity => output.push(TAG_POSITIVE_INFINITY),
            Value::NegativeInfinity => output.push(TAG_NEGATIVE_INFINITY),
            Value::Character(character) => {
                output.push(TAG_CHARACTER);
                write_varint(output, u64::from(u32::from(*character)));
            }
            Value::Integer(integer) => {
                output.push(TAG_INTEGER);
                write_signed(output, integer);
            }
            Value::Rational(rational) => {
                output.push(TAG_RATIONAL);
                write_signed(output, &rational.numerator);
                write_unsigned(output, &rational.denominator);
            }
            Value::Decimal(decimal) => encode_decimal(output, decimal),
            Value::String(string) => {
                output.push(TAG_STRING);
                write_text(output, string);
            }
            Value::Identifier(name) => {
                output.push(TAG_IDENTIFIER);
                write_text(output, name);
            }
            Value::List { elements, entries } => {
                output.push(TAG_LIST);
                write_length(output, elements.len());
                for (key, value) in entries.iter().rev() {
                    tasks.push(EncodeTask::Encode(value));
                    tasks.push(EncodeTask::Key(key));
                }
                tasks.push(EncodeTask::Length(entries.len()));
                tasks.extend(elements.iter().rev().map(EncodeTask::Encode));
            }
            Value::Vector(elements) => {
                output.push(TAG_VECTOR);
                write_length(output, elements.len());
                tasks.extend(elements.iter().rev().map(EncodeTask::Encode));
            }
            Value::Set(elements) => {
                output.push(TAG_SET);
                write_length(output, elements.len());
                tasks.push(EncodeTask::SortSetElements {
                    count: elements.len(),
                });
                for element in elements.iter().rev() {
                    tasks.push(EncodeTask::Encode(element));
                    tasks.push(EncodeTask::RecordSetElementStart);
                }
            }
            Value::Object(entries) => {
                output.push(TAG_OBJECT);
                write_length(output, entries.len());
                for (key, value) in entries.iter().rev() {
                    tasks.push(EncodeTask::Encode(value));
                    tasks.push(EncodeTask::Key(key));
                }
            }
            Value::Tagged { tag, value } => {
                output.push(TAG_TAGGED);
                write_text(output, tag);
                tasks.push(EncodeTask::Encode(value));
            }
        }
    }
}

trait ByteSource {
    fn next_byte(&mut self) -> io::Result<Option<u8>>;
    fn take_bytes(&mut self, length: usize) -> io::Result<Vec<u8>>;
    fn can_hold(&self, count: usize) -> bool;
}

struct SliceBytes<'bytes> {
    remaining: &'bytes [u8],
}

impl ByteSource for SliceBytes<'_> {
    fn next_byte(&mut self) -> io::Result<Option<u8>> {
        let Some((&first, rest)) = self.remaining.split_first() else {
            return Ok(None);
        };
        self.remaining = rest;
        Ok(Some(first))
    }

    fn take_bytes(&mut self, length: usize) -> io::Result<Vec<u8>> {
        let (taken, rest) = self.remaining.split_at(length.min(self.remaining.len()));
        self.remaining = rest;
        Ok(taken.to_vec())
    }

    fn can_hold(&self, count: usize) -> bool {
        count <= self.remaining.len()
    }
}

struct ReaderBytes<Reader> {
    reader: Reader,
}

impl<Reader: Read> ByteSource for ReaderBytes<Reader> {
    fn next_byte(&mut self) -> io::Result<Option<u8>> {
        let mut buffer = [0u8];
        loop {
            match self.reader.read(&mut buffer) {
                Ok(0) => return Ok(None),
                Ok(_) => return Ok(Some(buffer[0])),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }

    fn take_bytes(&mut self, length: usize) -> io::Result<Vec<u8>> {
        let mut taken = Vec::new();
        self.reader
            .by_ref()
            .take(length as u64)
            .read_to_end(&mut taken)?;
        Ok(taken)
    }

    fn can_hold(&self, _count: usize) -> bool {
        true
    }
}

struct Decoder<Source> {
    source: Source,
    offset: usize,
}

enum DecodeFrame {
    Vector {
        elements: Vec<Value>,
        remaining: usize,
    },
    Set {
        elements: BTreeSet<Value>,
        previous_encoding: Option<Vec<u8>>,
        element_offset: usize,
        remaining: usize,
    },
    Keyed {
        list: bool,
        elements: Vec<Value>,
        remaining_elements: usize,
        entries: BTreeMap<String, Value>,
        previous_key: Option<String>,
        pending_key: Option<String>,
        remaining_entries: usize,
    },
    Tagged(String),
}

enum Decoded {
    Value(Value),
    Frame(DecodeFrame),
}

impl DecodeFrame {
    fn finish_if_empty(self) -> Result<Value, DecodeFrame> {
        match &self {
            DecodeFrame::Vector { remaining: 0, .. }
            | DecodeFrame::Set { remaining: 0, .. }
            | DecodeFrame::Keyed {
                remaining_elements: 0,
                remaining_entries: 0,
                ..
            } => Ok(self.finish()),
            _ => Err(self),
        }
    }

    fn finish(self) -> Value {
        match self {
            DecodeFrame::Vector { elements, .. } => Value::Vector(elements.into()),
            DecodeFrame::Set { elements, .. } => Value::Set(elements.into()),
            DecodeFrame::Keyed {
                list: true,
                elements,
                entries,
                ..
            } => Value::List {
                elements: elements.into(),
                entries: entries.into(),
            },
            DecodeFrame::Keyed {
                list: false,
                entries,
                ..
            } => Value::Object(entries.into()),
            DecodeFrame::Tagged(_) => unreachable!("tags finish with their value"),
        }
    }
}

impl<Source: ByteSource> Decoder<Source> {
    fn new(source: Source) -> Self {
        Self { source, offset: 0 }
    }

    fn fail<T>(&self, offset: usize, kind: BinaryDecodeErrorKind) -> Result<T, BinaryDecodeError> {
        Err(BinaryDecodeError { offset, kind })
    }

    fn input_output_error(&self, error: io::Error) -> BinaryDecodeError {
        BinaryDecodeError {
            offset: self.offset,
            kind: BinaryDecodeErrorKind::InputOutput(error),
        }
    }

    fn next_value(&mut self) -> Result<Option<Value>, BinaryDecodeError> {
        let tag_offset = self.offset;
        match self.optional_byte()? {
            None => Ok(None),
            Some(tag) => self.value_with_tag(tag, tag_offset).map(Some),
        }
    }

    fn optional_byte(&mut self) -> Result<Option<u8>, BinaryDecodeError> {
        let byte = self
            .source
            .next_byte()
            .map_err(|error| self.input_output_error(error))?;
        if byte.is_some() {
            self.offset += 1;
        }
        Ok(byte)
    }

    fn byte(&mut self) -> Result<u8, BinaryDecodeError> {
        match self.optional_byte()? {
            Some(byte) => Ok(byte),
            None => self.fail(self.offset, BinaryDecodeErrorKind::UnexpectedEndOfInput),
        }
    }

    fn bytes(&mut self, length: usize) -> Result<Vec<u8>, BinaryDecodeError> {
        let start = self.offset;
        if !self.source.can_hold(length) {
            return self.fail(start, BinaryDecodeErrorKind::UnexpectedEndOfInput);
        }
        let bytes = self
            .source
            .take_bytes(length)
            .map_err(|error| self.input_output_error(error))?;
        self.offset += bytes.len();
        if bytes.len() < length {
            return self.fail(self.offset, BinaryDecodeErrorKind::UnexpectedEndOfInput);
        }
        Ok(bytes)
    }

    fn varint(&mut self) -> Result<u64, BinaryDecodeError> {
        let start = self.offset;
        let mut value = 0u64;
        for index in 0..10 {
            let byte = self.byte()?;
            let payload = u64::from(byte & 0x7F);
            if index == 9 && payload > 1 {
                return self.fail(start, BinaryDecodeErrorKind::VarintOverflow);
            }
            value |= payload << (7 * index);
            if byte & 0x80 == 0 {
                if byte == 0 && index > 0 {
                    return self.fail(start, BinaryDecodeErrorKind::NonMinimalVarint);
                }
                return Ok(value);
            }
        }
        self.fail(start, BinaryDecodeErrorKind::VarintOverflow)
    }

    fn length(&mut self) -> Result<usize, BinaryDecodeError> {
        let start = self.offset;
        let value = self.varint()?;
        match usize::try_from(value) {
            Ok(length) => Ok(length),
            Err(_) => self.fail(start, BinaryDecodeErrorKind::VarintOverflow),
        }
    }

    fn integer_bytes(&mut self) -> Result<(usize, Vec<u8>), BinaryDecodeError> {
        let start = self.offset;
        let length = self.length()?;
        if length == 0 {
            return self.fail(start, BinaryDecodeErrorKind::NonMinimalInteger);
        }
        Ok((start, self.bytes(length)?))
    }

    fn signed(&mut self) -> Result<BigInt, BinaryDecodeError> {
        let (start, bytes) = self.integer_bytes()?;
        let integer = BigInt::from_signed_bytes_be(&bytes);
        if integer.to_signed_bytes_be() != bytes {
            return self.fail(start, BinaryDecodeErrorKind::NonMinimalInteger);
        }
        Ok(integer)
    }

    fn unsigned(&mut self) -> Result<BigUint, BinaryDecodeError> {
        let (start, bytes) = self.integer_bytes()?;
        let integer = BigUint::from_bytes_be(&bytes);
        if integer.to_bytes_be() != bytes {
            return self.fail(start, BinaryDecodeErrorKind::NonMinimalInteger);
        }
        Ok(integer)
    }

    fn text(&mut self) -> Result<String, BinaryDecodeError> {
        let length = self.length()?;
        let start = self.offset;
        let bytes = self.bytes(length)?;
        match String::from_utf8(bytes) {
            Ok(text) => Ok(text),
            Err(_) => self.fail(start, BinaryDecodeErrorKind::InvalidUtf8),
        }
    }

    fn value(&mut self) -> Result<Value, BinaryDecodeError> {
        let tag_offset = self.offset;
        let tag = self.byte()?;
        self.value_with_tag(tag, tag_offset)
    }

    fn value_with_tag(&mut self, tag: u8, tag_offset: usize) -> Result<Value, BinaryDecodeError> {
        let mut frames: Vec<DecodeFrame> = Vec::new();
        let mut next_tag = Some((tag, tag_offset));
        loop {
            let (tag, tag_offset) = match next_tag.take() {
                Some(tag_and_offset) => tag_and_offset,
                None => {
                    self.prepare_next_child(frames.last_mut().expect("a frame awaits a child"))?;
                    let tag_offset = self.offset;
                    (self.byte()?, tag_offset)
                }
            };
            let mut completed = match self.scalar_or_frame(tag, tag_offset, frames.len())? {
                Decoded::Value(value) => value,
                Decoded::Frame(frame) => match frame.finish_if_empty() {
                    Ok(value) => value,
                    Err(frame) => {
                        frames.push(frame);
                        continue;
                    }
                },
            };
            loop {
                let Some(frame) = frames.last_mut() else {
                    return Ok(completed);
                };
                if let DecodeFrame::Tagged(_) = frame {
                    let Some(DecodeFrame::Tagged(tag)) = frames.pop() else {
                        unreachable!("the tag frame is open");
                    };
                    completed = Value::Tagged {
                        tag,
                        value: completed.into(),
                    };
                    continue;
                }
                if self.give(frame, completed)? {
                    let frame = frames.pop().expect("the frame is open");
                    completed = frame.finish();
                    continue;
                }
                break;
            }
        }
    }

    fn prepare_next_child(&mut self, frame: &mut DecodeFrame) -> Result<(), BinaryDecodeError> {
        match frame {
            DecodeFrame::Set { element_offset, .. } => *element_offset = self.offset,
            DecodeFrame::Keyed {
                remaining_elements: 0,
                previous_key,
                pending_key,
                ..
            } => {
                let key_offset = self.offset;
                let key = self.text()?;
                if previous_key
                    .as_ref()
                    .is_some_and(|previous| *previous >= key)
                {
                    return self.fail(key_offset, BinaryDecodeErrorKind::UnsortedOrDuplicateKeys);
                }
                *previous_key = Some(key.clone());
                *pending_key = Some(key);
            }
            DecodeFrame::Vector { .. } | DecodeFrame::Keyed { .. } | DecodeFrame::Tagged(_) => {}
        }
        Ok(())
    }

    fn give(&mut self, frame: &mut DecodeFrame, child: Value) -> Result<bool, BinaryDecodeError> {
        let remaining = match frame {
            DecodeFrame::Vector {
                elements,
                remaining,
            } => {
                elements.push(child);
                remaining
            }
            DecodeFrame::Set {
                elements,
                previous_encoding,
                element_offset,
                remaining,
            } => {
                let encoding = encode_value(&child);
                if previous_encoding
                    .as_ref()
                    .is_some_and(|previous| *previous >= encoding)
                {
                    return self.fail(
                        *element_offset,
                        BinaryDecodeErrorKind::UnsortedOrDuplicateSetElements,
                    );
                }
                *previous_encoding = Some(encoding);
                elements.insert(child);
                remaining
            }
            DecodeFrame::Keyed {
                elements,
                remaining_elements,
                remaining_entries,
                ..
            } if *remaining_elements > 0 => {
                elements.push(child);
                *remaining_elements -= 1;
                if *remaining_elements == 0 {
                    *remaining_entries = self.element_count()?;
                }
                return Ok(*remaining_entries == 0 && *remaining_elements == 0);
            }
            DecodeFrame::Keyed {
                entries,
                pending_key,
                remaining_entries,
                ..
            } => {
                entries.insert(pending_key.take().expect("a key precedes its value"), child);
                remaining_entries
            }
            DecodeFrame::Tagged(_) => {
                unreachable!("tags complete as soon as they receive a value")
            }
        };
        *remaining -= 1;
        Ok(*remaining == 0)
    }

    fn scalar_or_frame(
        &mut self,
        tag: u8,
        tag_offset: usize,
        enclosing_frames: usize,
    ) -> Result<Decoded, BinaryDecodeError> {
        let opens_frame = matches!(
            tag,
            TAG_LIST | TAG_VECTOR | TAG_SET | TAG_OBJECT | TAG_TAGGED
        );
        if opens_frame && enclosing_frames == MAXIMUM_NESTING_DEPTH {
            return self.fail(tag_offset, BinaryDecodeErrorKind::NestingTooDeep);
        }
        Ok(match tag {
            TAG_FALSE => Decoded::Value(Value::Boolean(false)),
            TAG_TRUE => Decoded::Value(Value::Boolean(true)),
            TAG_NOT_A_NUMBER => Decoded::Value(Value::NotANumber),
            TAG_POSITIVE_INFINITY => Decoded::Value(Value::PositiveInfinity),
            TAG_NEGATIVE_INFINITY => Decoded::Value(Value::NegativeInfinity),
            TAG_CHARACTER => Decoded::Value(self.character()?),
            TAG_INTEGER => Decoded::Value(Value::Integer(self.signed()?)),
            TAG_RATIONAL => Decoded::Value(self.rational(tag_offset)?),
            TAG_DECIMAL => Decoded::Value(self.decimal(tag_offset)?),
            TAG_STRING => Decoded::Value(Value::String(self.text()?)),
            TAG_IDENTIFIER => Decoded::Value(Value::Identifier(self.text()?)),
            TAG_LIST => {
                let element_count = self.element_count()?;
                let entry_count = if element_count == 0 {
                    self.element_count()?
                } else {
                    0
                };
                Decoded::Frame(DecodeFrame::Keyed {
                    list: true,
                    elements: Vec::with_capacity(element_count.min(1024)),
                    remaining_elements: element_count,
                    entries: BTreeMap::new(),
                    previous_key: None,
                    pending_key: None,
                    remaining_entries: entry_count,
                })
            }
            TAG_VECTOR => {
                let count = self.element_count()?;
                Decoded::Frame(DecodeFrame::Vector {
                    elements: Vec::with_capacity(count.min(1024)),
                    remaining: count,
                })
            }
            TAG_SET => Decoded::Frame(DecodeFrame::Set {
                elements: BTreeSet::new(),
                previous_encoding: None,
                element_offset: self.offset,
                remaining: self.element_count()?,
            }),
            TAG_OBJECT => Decoded::Frame(DecodeFrame::Keyed {
                list: false,
                elements: Vec::new(),
                remaining_elements: 0,
                entries: BTreeMap::new(),
                previous_key: None,
                pending_key: None,
                remaining_entries: self.element_count()?,
            }),
            TAG_TAGGED => {
                let name_offset = self.offset;
                let name = self.text()?;
                if !is_tag_name(&name) {
                    return self.fail(name_offset, BinaryDecodeErrorKind::InvalidTagName);
                }
                Decoded::Frame(DecodeFrame::Tagged(name))
            }
            unknown => return self.fail(tag_offset, BinaryDecodeErrorKind::UnknownTag(unknown)),
        })
    }

    fn character(&mut self) -> Result<Value, BinaryDecodeError> {
        let start = self.offset;
        let scalar = self.varint()?;
        match u32::try_from(scalar).ok().and_then(char::from_u32) {
            Some(character) => Ok(Value::Character(character)),
            None => self.fail(start, BinaryDecodeErrorKind::InvalidCharacter),
        }
    }

    fn rational(&mut self, tag_offset: usize) -> Result<Value, BinaryDecodeError> {
        let numerator = self.signed()?;
        let denominator = self.unsigned()?;
        let reduced = greatest_common_divisor(numerator.magnitude().clone(), denominator.clone())
            == BigUint::from(1u8);
        if denominator < BigUint::from(2u8) || !reduced {
            return self.fail(tag_offset, BinaryDecodeErrorKind::NonCanonicalRational);
        }
        Ok(Value::Rational(Rational {
            numerator,
            denominator,
        }))
    }

    fn decimal(&mut self, tag_offset: usize) -> Result<Value, BinaryDecodeError> {
        let digits_after_point = self.length()?;
        let signed_digits = self.signed()?;
        let decoded = Value::Decimal(Decimal {
            negative: signed_digits.sign() == Sign::Minus,
            digits: signed_digits.magnitude().clone(),
            digits_after_point,
        });
        let canonical = Value::decimal(
            signed_digits.sign() == Sign::Minus,
            signed_digits.magnitude().clone(),
            digits_after_point,
        );
        if decoded != canonical {
            return self.fail(tag_offset, BinaryDecodeErrorKind::NonCanonicalDecimal);
        }
        Ok(decoded)
    }

    fn element_count(&mut self) -> Result<usize, BinaryDecodeError> {
        let start = self.offset;
        let count = self.length()?;
        if !self.source.can_hold(count) {
            return self.fail(start, BinaryDecodeErrorKind::UnexpectedEndOfInput);
        }
        Ok(count)
    }
}

pub fn decode_value(bytes: &[u8]) -> Result<Value, BinaryDecodeError> {
    let mut decoder = Decoder::new(SliceBytes { remaining: bytes });
    let value = decoder.value()?;
    if !decoder.source.remaining.is_empty() {
        return decoder.fail(decoder.offset, BinaryDecodeErrorKind::TrailingBytes);
    }
    Ok(value)
}

pub fn decode_values(bytes: &[u8]) -> Result<Vec<Value>, BinaryDecodeError> {
    let mut decoder = Decoder::new(SliceBytes { remaining: bytes });
    let mut values = Vec::new();
    while !decoder.source.remaining.is_empty() {
        values.push(decoder.value()?);
    }
    Ok(values)
}

pub fn read_value<Reader: Read>(reader: &mut Reader) -> Result<Option<Value>, BinaryDecodeError> {
    Decoder::new(ReaderBytes { reader }).next_value()
}

pub struct ValueStream<Reader> {
    decoder: Decoder<ReaderBytes<Reader>>,
    finished: bool,
}

impl<Reader: Read> ValueStream<Reader> {
    pub fn new(reader: Reader) -> Self {
        Self {
            decoder: Decoder::new(ReaderBytes { reader }),
            finished: false,
        }
    }
}

impl<Reader: Read> Iterator for ValueStream<Reader> {
    type Item = Result<Value, BinaryDecodeError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let result = self.decoder.next_value().transpose();
        if !matches!(result, Some(Ok(_))) {
            self.finished = true;
        }
        result
    }
}
