pub mod binary;
pub mod parser;
pub mod stream;
pub mod syntax;
pub mod value;

pub use binary::{
    BinaryDecodeError, BinaryDecodeErrorKind, decode_value, decode_values, encode_value,
    encode_values, read_value, write_value,
};
pub use parser::{ParseError, parse_notation, parse_notations};
pub use stream::{NotationStream, StreamError};
pub use syntax::{
    DecimalLiteral, Delimiter, DiagnosticSpan, ENotation, ENotationBody, FloatLiteral, ObjectEntry,
    QuoteKind,
};
pub use value::{Decimal, Rational, Value, ValueError, ValueErrorKind};

#[cfg(test)]
mod tests;
