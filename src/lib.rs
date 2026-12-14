pub mod binary;
pub mod children;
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
pub use children::{
    BoxedNotation, BoxedValue, Notations, ObjectEntries, ValueMap, ValueSet, Values,
};
pub use events::{Container, Event, NotationAlgebra, NotationEvents};
pub use line_index::{ColumnUnit, LineIndex, SourcePosition};
pub use parser::{
    ParseError, PartialNotation, SyntaxTree, parse_notation, parse_notation_with_algebra,
    parse_notations, parse_notations_with_algebra,
};
pub use stream::{NotationStream, ReaderCharacters, StreamError};
pub use syntax::{
    DecimalLiteral, Delimiter, ENotation, FloatLiteral, KEYWORD_TAG, ObjectEntry, QuoteKind,
    Scalar, Span, Spanned,
};
pub use value::{Decimal, Rational, Value, ValueError, ValueErrorKind};

#[cfg(test)]
mod tests;
