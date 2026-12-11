pub mod binary;
pub mod events;
pub mod line_index;
pub mod parser;
pub mod stream;
pub mod syntax;
pub mod value;

pub use binary::{
    BinaryDecodeError, BinaryDecodeErrorKind, ValueStream, decode_value, decode_values,
    encode_value, encode_values, read_value, write_value,
};
pub use events::{Container, Event, NotationEvents};
pub use line_index::{ColumnUnit, LineIndex, SourcePosition};
pub use parser::{ParseError, parse_notation, parse_notations};
pub use stream::{NotationStream, ReaderCharacters, StreamError};
pub use syntax::{
    DecimalLiteral, Delimiter, ENotation, FloatLiteral, ObjectEntry, QuoteKind, Scalar, Span,
    Spanned,
};
pub use value::{Decimal, Rational, Value, ValueError, ValueErrorKind};

#[cfg(test)]
mod tests;
