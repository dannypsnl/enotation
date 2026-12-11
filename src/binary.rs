use std::fmt::{Display, Formatter, Result as FormatResult};
use std::io::{self, Read, Write};

use num_bigint::{BigInt, BigUint, Sign};

use crate::float::{Decimal, Float};
use crate::{Delimiter, DiagnosticSpan, EFile, ENotation, ENotationBody, ObjectEntry, QuoteKind};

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
pub enum BinaryEncodeError {
    ZeroDenominator,
    DuplicateObjectKey { key: String },
    InputOutput(io::Error),
}

impl Display for BinaryEncodeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        match self {
            BinaryEncodeError::ZeroDenominator => {
                write!(formatter, "rational with zero denominator has no value")
            }
            BinaryEncodeError::DuplicateObjectKey { key } => {
                write!(formatter, "object has duplicate key `{key}`")
            }
            BinaryEncodeError::InputOutput(error) => write!(formatter, "write error: {error}"),
        }
    }
}

impl std::error::Error for BinaryEncodeError {}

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
                write!(formatter, "trailing bytes after notation")
            }
            BinaryDecodeErrorKind::NestingTooDeep => {
                write!(formatter, "nesting deeper than {MAXIMUM_NESTING_DEPTH}")
            }
            BinaryDecodeErrorKind::InputOutput(error) => write!(formatter, "read error: {error}"),
        }
    }
}

impl std::error::Error for BinaryDecodeError {}

pub fn encode_notation(notation: &ENotation) -> Result<Vec<u8>, BinaryEncodeError> {
    let mut output = Vec::new();
    encode_body(&notation.body, &mut output)?;
    Ok(output)
}

pub fn encode_file(file: &EFile) -> Result<Vec<u8>, BinaryEncodeError> {
    let mut output = Vec::new();
    for notation in &file.notations {
        encode_body(&notation.body, &mut output)?;
    }
    Ok(output)
}

pub fn write_notation<Writer: Write>(
    writer: &mut Writer,
    notation: &ENotation,
) -> Result<(), BinaryEncodeError> {
    writer
        .write_all(&encode_notation(notation)?)
        .map_err(BinaryEncodeError::InputOutput)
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

fn greatest_common_divisor(mut left: BigUint, mut right: BigUint) -> BigUint {
    while right != BigUint::ZERO {
        let remainder = &left % &right;
        left = right;
        right = remainder;
    }
    left
}

fn quote_kind_tag(kind: QuoteKind) -> u8 {
    let index = QUOTE_KINDS_IN_TAG_ORDER
        .iter()
        .position(|candidate| *candidate == kind)
        .expect("every quote kind has a tag");
    TAG_FIRST_QUOTED + index as u8
}

fn encode_rational(
    output: &mut Vec<u8>,
    numerator: &BigInt,
    denominator: &BigUint,
) -> Result<(), BinaryEncodeError> {
    if *denominator == BigUint::ZERO {
        return Err(BinaryEncodeError::ZeroDenominator);
    }
    let divisor = greatest_common_divisor(numerator.magnitude().clone(), denominator.clone());
    let reduced_numerator = numerator / BigInt::from(divisor.clone());
    let reduced_denominator = denominator / &divisor;
    if reduced_denominator == BigUint::from(1u8) {
        output.push(TAG_INTEGER);
        write_signed(output, &reduced_numerator);
    } else {
        output.push(TAG_RATIONAL);
        write_signed(output, &reduced_numerator);
        write_unsigned(output, &reduced_denominator);
    }
    Ok(())
}

fn encode_float(output: &mut Vec<u8>, float: &Float) {
    match float {
        Float::NotANumber => output.push(TAG_NOT_A_NUMBER),
        Float::PositiveInfinity => output.push(TAG_POSITIVE_INFINITY),
        Float::NegativeInfinity => output.push(TAG_NEGATIVE_INFINITY),
        Float::Finite(decimal) => {
            let normalized = decimal.normalized();
            let sign = if normalized.negative {
                Sign::Minus
            } else {
                Sign::Plus
            };
            output.push(TAG_DECIMAL);
            write_length(output, normalized.fraction_digits);
            write_signed(output, &BigInt::from_biguint(sign, normalized.significand));
        }
    }
}

fn encode_elements(
    output: &mut Vec<u8>,
    tag: u8,
    elements: &[ENotation],
) -> Result<(), BinaryEncodeError> {
    output.push(tag);
    write_length(output, elements.len());
    for element in elements {
        encode_body(&element.body, output)?;
    }
    Ok(())
}

fn encode_set(output: &mut Vec<u8>, elements: &[ENotation]) -> Result<(), BinaryEncodeError> {
    let mut encoded_elements = elements
        .iter()
        .map(encode_notation)
        .collect::<Result<Vec<_>, _>>()?;
    encoded_elements.sort();
    encoded_elements.dedup();
    output.push(TAG_SET);
    write_length(output, encoded_elements.len());
    for encoded_element in encoded_elements {
        output.extend_from_slice(&encoded_element);
    }
    Ok(())
}

fn encode_object(output: &mut Vec<u8>, entries: &[ObjectEntry]) -> Result<(), BinaryEncodeError> {
    let mut sorted_entries: Vec<&ObjectEntry> = entries.iter().collect();
    sorted_entries.sort_by(|left, right| left.key.cmp(&right.key));
    if let Some(duplicate) = sorted_entries
        .windows(2)
        .find(|pair| pair[0].key == pair[1].key)
    {
        return Err(BinaryEncodeError::DuplicateObjectKey {
            key: duplicate[0].key.clone(),
        });
    }
    output.push(TAG_OBJECT);
    write_length(output, sorted_entries.len());
    for entry in sorted_entries {
        write_text(output, &entry.key);
        encode_body(&entry.value.body, output)?;
    }
    Ok(())
}

fn encode_body(body: &ENotationBody, output: &mut Vec<u8>) -> Result<(), BinaryEncodeError> {
    match body {
        ENotationBody::Boolean(false) => output.push(TAG_FALSE),
        ENotationBody::Boolean(true) => output.push(TAG_TRUE),
        ENotationBody::Character(character) => {
            output.push(TAG_CHARACTER);
            write_varint(output, u64::from(u32::from(*character)));
        }
        ENotationBody::Integer(integer) => {
            output.push(TAG_INTEGER);
            write_signed(output, integer);
        }
        ENotationBody::Rational {
            numerator,
            denominator,
        } => encode_rational(output, numerator, denominator)?,
        ENotationBody::Float(float) => encode_float(output, float),
        ENotationBody::String(string) => {
            output.push(TAG_STRING);
            write_text(output, string);
        }
        ENotationBody::Identifier(name) => {
            output.push(TAG_IDENTIFIER);
            write_text(output, name);
        }
        ENotationBody::List { elements, .. } => encode_elements(output, TAG_LIST, elements)?,
        ENotationBody::Vector { elements, .. } => encode_elements(output, TAG_VECTOR, elements)?,
        ENotationBody::Set { elements } => encode_set(output, elements)?,
        ENotationBody::Object { entries } => encode_object(output, entries)?,
        ENotationBody::Quoted { kind, notation } => {
            output.push(quote_kind_tag(*kind));
            encode_body(&notation.body, output)?;
        }
    }
    Ok(())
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

struct ReaderBytes<'reader, Reader> {
    reader: &'reader mut Reader,
}

impl<Reader: Read> ByteSource for ReaderBytes<'_, Reader> {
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

    fn notation(&mut self) -> Result<ENotation, BinaryDecodeError> {
        let tag_offset = self.offset;
        let tag = self.byte()?;
        self.notation_with_tag(tag, tag_offset)
    }

    fn notation_with_tag(
        &mut self,
        tag: u8,
        tag_offset: usize,
    ) -> Result<ENotation, BinaryDecodeError> {
        let body = match tag {
            TAG_FALSE => ENotationBody::Boolean(false),
            TAG_TRUE => ENotationBody::Boolean(true),
            TAG_NOT_A_NUMBER => ENotationBody::Float(Float::NotANumber),
            TAG_POSITIVE_INFINITY => ENotationBody::Float(Float::PositiveInfinity),
            TAG_NEGATIVE_INFINITY => ENotationBody::Float(Float::NegativeInfinity),
            TAG_CHARACTER => self.character()?,
            TAG_INTEGER => ENotationBody::Integer(self.signed()?),
            TAG_RATIONAL => self.rational(tag_offset)?,
            TAG_DECIMAL => self.decimal(tag_offset)?,
            TAG_STRING => ENotationBody::String(self.text()?),
            TAG_IDENTIFIER => ENotationBody::Identifier(self.text()?),
            TAG_LIST => ENotationBody::List {
                delimiter: Delimiter::Parenthesis,
                elements: self.nested(tag_offset, Self::elements)?,
            },
            TAG_VECTOR => ENotationBody::Vector {
                delimiter: Delimiter::Parenthesis,
                elements: self.nested(tag_offset, Self::elements)?,
            },
            TAG_SET => self.nested(tag_offset, Self::set)?,
            TAG_OBJECT => self.nested(tag_offset, Self::object)?,
            quoted_tag
                if (TAG_FIRST_QUOTED..TAG_FIRST_QUOTED + QUOTE_KINDS_IN_TAG_ORDER.len() as u8)
                    .contains(&quoted_tag) =>
            {
                let kind = QUOTE_KINDS_IN_TAG_ORDER[usize::from(quoted_tag - TAG_FIRST_QUOTED)];
                let notation = self.nested(tag_offset, Self::notation)?;
                ENotationBody::Quoted {
                    kind,
                    notation: Box::new(notation),
                }
            }
            unknown => return self.fail(tag_offset, BinaryDecodeErrorKind::UnknownTag(unknown)),
        };
        Ok(ENotation {
            span: DiagnosticSpan::default(),
            body,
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

    fn character(&mut self) -> Result<ENotationBody, BinaryDecodeError> {
        let start = self.offset;
        let scalar = self.varint()?;
        match u32::try_from(scalar).ok().and_then(char::from_u32) {
            Some(character) => Ok(ENotationBody::Character(character)),
            None => self.fail(start, BinaryDecodeErrorKind::InvalidCharacter),
        }
    }

    fn rational(&mut self, tag_offset: usize) -> Result<ENotationBody, BinaryDecodeError> {
        let numerator = self.signed()?;
        let denominator = self.unsigned()?;
        let reduced = greatest_common_divisor(numerator.magnitude().clone(), denominator.clone())
            == BigUint::from(1u8);
        if denominator < BigUint::from(2u8) || !reduced {
            return self.fail(tag_offset, BinaryDecodeErrorKind::NonCanonicalRational);
        }
        Ok(ENotationBody::Rational {
            numerator,
            denominator,
        })
    }

    fn decimal(&mut self, tag_offset: usize) -> Result<ENotationBody, BinaryDecodeError> {
        let fraction_digits = self.length()?;
        let significand = self.signed()?;
        let decimal = Decimal {
            negative: significand.sign() == Sign::Minus,
            significand: significand.magnitude().clone(),
            fraction_digits,
        };
        let normalized = decimal.normalized();
        if normalized.fraction_digits != decimal.fraction_digits {
            return self.fail(tag_offset, BinaryDecodeErrorKind::NonCanonicalDecimal);
        }
        Ok(ENotationBody::Float(Float::Finite(decimal)))
    }

    fn element_count(&mut self) -> Result<usize, BinaryDecodeError> {
        let start = self.offset;
        let count = self.length()?;
        if !self.source.can_hold(count) {
            return self.fail(start, BinaryDecodeErrorKind::UnexpectedEndOfInput);
        }
        Ok(count)
    }

    fn elements(&mut self) -> Result<Vec<ENotation>, BinaryDecodeError> {
        let count = self.element_count()?;
        let mut elements = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            elements.push(self.notation()?);
        }
        Ok(elements)
    }

    fn set(&mut self) -> Result<ENotationBody, BinaryDecodeError> {
        let count = self.element_count()?;
        let mut elements = Vec::with_capacity(count.min(1024));
        let mut previous_encoding: Option<Vec<u8>> = None;
        for _ in 0..count {
            let element_offset = self.offset;
            let element = self.notation()?;
            let encoding = encode_notation(&element).expect("decoded notation is encodable");
            if previous_encoding.is_some_and(|previous| previous >= encoding) {
                return self.fail(
                    element_offset,
                    BinaryDecodeErrorKind::UnsortedOrDuplicateSetElements,
                );
            }
            previous_encoding = Some(encoding);
            elements.push(element);
        }
        Ok(ENotationBody::Set { elements })
    }

    fn object(&mut self) -> Result<ENotationBody, BinaryDecodeError> {
        let count = self.element_count()?;
        let mut entries: Vec<ObjectEntry> = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            let key_offset = self.offset;
            let key = self.text()?;
            if entries.last().is_some_and(|previous| previous.key >= key) {
                return self.fail(
                    key_offset,
                    BinaryDecodeErrorKind::UnsortedOrDuplicateObjectKeys,
                );
            }
            let value = self.notation()?;
            entries.push(ObjectEntry { key, value });
        }
        Ok(ENotationBody::Object { entries })
    }
}

pub fn decode_notation(bytes: &[u8]) -> Result<ENotation, BinaryDecodeError> {
    let mut decoder = Decoder::new(SliceBytes { remaining: bytes });
    let notation = decoder.notation()?;
    if !decoder.source.remaining.is_empty() {
        return decoder.fail(decoder.offset, BinaryDecodeErrorKind::TrailingBytes);
    }
    Ok(notation)
}

pub fn decode_file(bytes: &[u8]) -> Result<EFile, BinaryDecodeError> {
    let mut decoder = Decoder::new(SliceBytes { remaining: bytes });
    let mut notations = Vec::new();
    while !decoder.source.remaining.is_empty() {
        notations.push(decoder.notation()?);
    }
    Ok(EFile { notations })
}

pub fn read_notation<Reader: Read>(
    reader: &mut Reader,
) -> Result<Option<ENotation>, BinaryDecodeError> {
    let mut decoder = Decoder::new(ReaderBytes { reader });
    match decoder.optional_byte()? {
        None => Ok(None),
        Some(tag) => decoder.notation_with_tag(tag, 0).map(Some),
    }
}
