use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Formatter, Result as FormatResult};
use std::io::{self, Read, Write};

use num_bigint::{BigInt, BigUint, Sign};

use crate::syntax::QuoteKind;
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
const TAG_FIRST_QUOTED: u8 = 0x10;

const QUOTE_KINDS_IN_TAG_ORDER: [QuoteKind; 8] = [
    QuoteKind::Quote,
    QuoteKind::Quasiquote,
    QuoteKind::Unquote,
    QuoteKind::UnquoteSplicing,
    QuoteKind::Syntax,
    QuoteKind::Quasisyntax,
    QuoteKind::Unsyntax,
    QuoteKind::UnsyntaxSplicing,
];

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
    UnsortedOrDuplicateObjectKeys,
    TrailingBytes,
    NestingTooDeep,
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
            BinaryDecodeErrorKind::UnsortedOrDuplicateSetElements => {
                write!(formatter, "set elements are not strictly ascending")
            }
            BinaryDecodeErrorKind::UnsortedOrDuplicateObjectKeys => {
                write!(formatter, "object keys are not strictly ascending")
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

fn quote_kind_tag(kind: QuoteKind) -> u8 {
    let index = QUOTE_KINDS_IN_TAG_ORDER
        .iter()
        .position(|candidate| *candidate == kind)
        .expect("every quote kind has a tag");
    TAG_FIRST_QUOTED + index as u8
}

fn encode_elements<'value>(
    output: &mut Vec<u8>,
    tag: u8,
    count: usize,
    elements: impl Iterator<Item = &'value Value>,
) {
    output.push(tag);
    write_length(output, count);
    for element in elements {
        encode_into(element, output);
    }
}

fn encode_set(output: &mut Vec<u8>, elements: &BTreeSet<Value>) {
    let mut encoded_elements: Vec<Vec<u8>> = elements.iter().map(encode_value).collect();
    encoded_elements.sort();
    output.push(TAG_SET);
    write_length(output, encoded_elements.len());
    for encoded_element in encoded_elements {
        output.extend_from_slice(&encoded_element);
    }
}

fn encode_object(output: &mut Vec<u8>, entries: &BTreeMap<String, Value>) {
    output.push(TAG_OBJECT);
    write_length(output, entries.len());
    for (key, value) in entries {
        write_text(output, key);
        encode_into(value, output);
    }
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

fn encode_into(value: &Value, output: &mut Vec<u8>) {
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
        Value::List(elements) => encode_elements(output, TAG_LIST, elements.len(), elements.iter()),
        Value::Vector(elements) => {
            encode_elements(output, TAG_VECTOR, elements.len(), elements.iter())
        }
        Value::Set(elements) => encode_set(output, elements),
        Value::Object(entries) => encode_object(output, entries),
        Value::Quoted { kind, value } => {
            output.push(quote_kind_tag(*kind));
            encode_into(value, output);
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
    depth: usize,
}

impl<Source: ByteSource> Decoder<Source> {
    fn new(source: Source) -> Self {
        Self {
            source,
            offset: 0,
            depth: 0,
        }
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
        Ok(match tag {
            TAG_FALSE => Value::Boolean(false),
            TAG_TRUE => Value::Boolean(true),
            TAG_NOT_A_NUMBER => Value::NotANumber,
            TAG_POSITIVE_INFINITY => Value::PositiveInfinity,
            TAG_NEGATIVE_INFINITY => Value::NegativeInfinity,
            TAG_CHARACTER => self.character()?,
            TAG_INTEGER => Value::Integer(self.signed()?),
            TAG_RATIONAL => self.rational(tag_offset)?,
            TAG_DECIMAL => self.decimal(tag_offset)?,
            TAG_STRING => Value::String(self.text()?),
            TAG_IDENTIFIER => Value::Identifier(self.text()?),
            TAG_LIST => Value::List(self.nested(tag_offset, Self::elements)?),
            TAG_VECTOR => Value::Vector(self.nested(tag_offset, Self::elements)?),
            TAG_SET => self.nested(tag_offset, Self::set)?,
            TAG_OBJECT => self.nested(tag_offset, Self::object)?,
            quoted_tag
                if (TAG_FIRST_QUOTED..TAG_FIRST_QUOTED + QUOTE_KINDS_IN_TAG_ORDER.len() as u8)
                    .contains(&quoted_tag) =>
            {
                let kind = QUOTE_KINDS_IN_TAG_ORDER[usize::from(quoted_tag - TAG_FIRST_QUOTED)];
                let value = self.nested(tag_offset, Self::value)?;
                Value::Quoted {
                    kind,
                    value: Box::new(value),
                }
            }
            unknown => return self.fail(tag_offset, BinaryDecodeErrorKind::UnknownTag(unknown)),
        })
    }

    fn nested<T>(
        &mut self,
        tag_offset: usize,
        decode: impl FnOnce(&mut Self) -> Result<T, BinaryDecodeError>,
    ) -> Result<T, BinaryDecodeError> {
        if self.depth == MAXIMUM_NESTING_DEPTH {
            return self.fail(tag_offset, BinaryDecodeErrorKind::NestingTooDeep);
        }
        self.depth += 1;
        let result = decode(self);
        self.depth -= 1;
        result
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

    fn elements(&mut self) -> Result<Vec<Value>, BinaryDecodeError> {
        let count = self.element_count()?;
        let mut elements = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            elements.push(self.value()?);
        }
        Ok(elements)
    }

    fn set(&mut self) -> Result<Value, BinaryDecodeError> {
        let count = self.element_count()?;
        let mut elements = BTreeSet::new();
        let mut previous_encoding: Option<Vec<u8>> = None;
        for _ in 0..count {
            let element_offset = self.offset;
            let element = self.value()?;
            let encoding = encode_value(&element);
            if previous_encoding.is_some_and(|previous| previous >= encoding) {
                return self.fail(
                    element_offset,
                    BinaryDecodeErrorKind::UnsortedOrDuplicateSetElements,
                );
            }
            previous_encoding = Some(encoding);
            elements.insert(element);
        }
        Ok(Value::Set(elements))
    }

    fn object(&mut self) -> Result<Value, BinaryDecodeError> {
        let count = self.element_count()?;
        let mut entries = BTreeMap::new();
        let mut previous_key: Option<String> = None;
        for _ in 0..count {
            let key_offset = self.offset;
            let key = self.text()?;
            if previous_key.is_some_and(|previous| previous >= key) {
                return self.fail(
                    key_offset,
                    BinaryDecodeErrorKind::UnsortedOrDuplicateObjectKeys,
                );
            }
            previous_key = Some(key.clone());
            let value = self.value()?;
            entries.insert(key, value);
        }
        Ok(Value::Object(entries))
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
