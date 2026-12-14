use std::fmt::{Display, Formatter, Result as FormatResult};
use std::ops::Range;

use num_bigint::{BigInt, BigUint};
use serde::{Deserialize, Serialize};

use crate::children::{BoxedNotation, Notations, ObjectEntries};

pub const KEYWORD_TAG: &str = "keyword";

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
        elements: Notations,
        entries: ObjectEntries,
    },
    Vector {
        delimiter: Delimiter,
        elements: Notations,
    },
    Set {
        elements: Notations,
    },
    Object {
        entries: ObjectEntries,
    },
    Quoted {
        kind: QuoteKind,
        notation: BoxedNotation,
    },
    Tagged {
        tag: Spanned<String>,
        notation: BoxedNotation,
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
    pub const ALL: [QuoteKind; 8] = [
        QuoteKind::Quote,
        QuoteKind::Quasiquote,
        QuoteKind::Unquote,
        QuoteKind::UnquoteSplicing,
        QuoteKind::Syntax,
        QuoteKind::Quasisyntax,
        QuoteKind::Unsyntax,
        QuoteKind::UnsyntaxSplicing,
    ];

    pub fn tag_name(self) -> &'static str {
        match self {
            QuoteKind::Quote => "quote",
            QuoteKind::Quasiquote => "quasiquote",
            QuoteKind::Unquote => "unquote",
            QuoteKind::UnquoteSplicing => "unquote-splicing",
            QuoteKind::Syntax => "syntax",
            QuoteKind::Quasisyntax => "quasisyntax",
            QuoteKind::Unsyntax => "unsyntax",
            QuoteKind::UnsyntaxSplicing => "unsyntax-splicing",
        }
    }

    pub fn from_tag_name(name: &str) -> Option<QuoteKind> {
        QuoteKind::ALL
            .into_iter()
            .find(|kind| kind.tag_name() == name)
    }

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

pub(crate) enum Piece<'node, Node> {
    Node(&'node Node),
    Text(&'static str),
    Closer(char),
    Key(&'node str),
    Keywords(Vec<&'node str>),
}

pub(crate) struct Pieces<'node, Node> {
    stack: Vec<Piece<'node, Node>>,
}

impl<'node, Node> Piece<'node, Node> {
    fn map_node<Mapped>(
        self,
        map: impl FnOnce(&'node Node) -> &'node Mapped,
    ) -> Piece<'node, Mapped> {
        match self {
            Piece::Node(node) => Piece::Node(map(node)),
            Piece::Text(text) => Piece::Text(text),
            Piece::Closer(closer) => Piece::Closer(closer),
            Piece::Key(key) => Piece::Key(key),
            Piece::Keywords(names) => Piece::Keywords(names),
        }
    }
}

impl<'node, Node> Pieces<'node, Node> {
    pub(crate) fn sequence(&mut self, elements: Vec<Piece<'node, Node>>, closer: char) {
        self.list(elements, std::iter::empty(), closer);
    }

    pub(crate) fn list(
        &mut self,
        elements: Vec<Piece<'node, Node>>,
        entries: impl DoubleEndedIterator<Item = (&'node str, &'node Node)> + ExactSizeIterator,
        closer: char,
    ) {
        self.stack.push(Piece::Closer(closer));
        let element_count = elements.len();
        for (index, (key, value)) in entries.enumerate().rev() {
            self.stack.push(Piece::Node(value));
            self.stack.push(Piece::Text(": "));
            self.stack.push(Piece::Key(key));
            if element_count + index > 0 {
                self.stack.push(Piece::Text(" "));
            }
        }
        for (index, element) in elements.into_iter().enumerate().rev() {
            self.stack.push(element);
            if index > 0 {
                self.stack.push(Piece::Text(" "));
            }
        }
    }

    pub(crate) fn object(
        &mut self,
        entries: impl DoubleEndedIterator<Item = (&'node str, &'node Node)> + ExactSizeIterator,
    ) {
        self.stack.push(Piece::Closer('}'));
        for (index, (key, value)) in entries.enumerate().rev() {
            self.stack.push(Piece::Node(value));
            self.stack.push(Piece::Text(": "));
            self.stack.push(Piece::Key(key));
            if index > 0 {
                self.stack.push(Piece::Text(", "));
            }
        }
    }

    pub(crate) fn node(&mut self, node: &'node Node) {
        self.stack.push(Piece::Node(node));
    }
}

pub(crate) fn grouping_keywords<'node, Node>(
    elements: impl IntoIterator<Item = &'node Node>,
    keyword_name: impl Fn(&'node Node) -> Option<&'node str>,
) -> Vec<Piece<'node, Node>> {
    let mut pieces = Vec::new();
    for element in elements {
        match (keyword_name(element), pieces.last_mut()) {
            (Some(name), Some(Piece::Keywords(names))) => names.push(name),
            (Some(name), _) => pieces.push(Piece::Keywords(vec![name])),
            (None, _) => pieces.push(Piece::Node(element)),
        }
    }
    pieces
}

pub(crate) fn write_set<'node, Node>(
    formatter: &mut Formatter<'_>,
    pieces: &mut Pieces<'node, Node>,
    mut elements: Vec<Piece<'node, Node>>,
) -> FormatResult {
    if let [Piece::Keywords(names)] = elements.as_mut_slice() {
        return write_keywords(formatter, "#:{", std::mem::take(names), '}');
    }
    pieces.sequence(elements, '}');
    write!(formatter, "#{{")
}

pub(crate) fn write_tree<'node, Node>(
    formatter: &mut Formatter<'_>,
    root: &'node Node,
    mut write_node: impl FnMut(
        &mut Formatter<'_>,
        &'node Node,
        &mut Pieces<'node, Node>,
    ) -> FormatResult,
) -> FormatResult {
    let mut pieces = Pieces {
        stack: vec![Piece::Node(root)],
    };
    while let Some(piece) = pieces.stack.pop() {
        match piece {
            Piece::Node(node) => write_node(formatter, node, &mut pieces)?,
            Piece::Text(text) => formatter.write_str(text)?,
            Piece::Closer(closer) => write!(formatter, "{closer}")?,
            Piece::Key(key) => write_identifier(formatter, key)?,
            Piece::Keywords(names) => write_keywords(formatter, "#:[", names, ']')?,
        }
    }
    Ok(())
}

fn write_keywords(
    formatter: &mut Formatter<'_>,
    open: &str,
    names: Vec<&str>,
    close: char,
) -> FormatResult {
    formatter.write_str(open)?;
    for (index, name) in names.into_iter().enumerate() {
        if index > 0 {
            formatter.write_str(" ")?;
        }
        write_identifier(formatter, name)?;
    }
    write!(formatter, "{close}")
}

impl ENotation {
    pub fn keyword_name(&self) -> Option<&str> {
        match self {
            ENotation::Tagged { tag, notation } if tag.value == KEYWORD_TAG => {
                match &notation.value {
                    ENotation::Identifier(name) => Some(name),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

fn notation_keyword_name(notation: &Spanned<ENotation>) -> Option<&str> {
    notation.value.keyword_name()
}

pub(crate) fn write_character(formatter: &mut Formatter<'_>, character: char) -> FormatResult {
    match character {
        ' ' => write!(formatter, "#\\space"),
        '\t' => write!(formatter, "#\\tab"),
        '\r' => write!(formatter, "#\\return"),
        '\n' => write!(formatter, "#\\newline"),
        character if character.is_control() => {
            write!(formatter, "#\\u{{{:X}}}", u32::from(character))
        }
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
            character if character.is_control() => {
                write!(formatter, "\\u{{{:X}}}", u32::from(character))?
            }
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
        write!(formatter, ": {}", self.value)
    }
}

impl Display for ENotation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write_tree(
            formatter,
            self,
            |formatter, notation, pieces| match notation {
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
                    entries,
                } => {
                    pieces.list(
                        grouping_keywords(elements.iter(), notation_keyword_name)
                            .into_iter()
                            .map(|piece| piece.map_node(|element| &element.value))
                            .collect(),
                        entries
                            .iter()
                            .map(|entry| (entry.key.value.as_str(), &entry.value.value)),
                        delimiter.close(),
                    );
                    write!(formatter, "{}", delimiter.open())
                }
                ENotation::Vector {
                    delimiter,
                    elements,
                } => {
                    pieces.sequence(
                        grouping_keywords(elements.iter(), notation_keyword_name)
                            .into_iter()
                            .map(|piece| piece.map_node(|element| &element.value))
                            .collect(),
                        delimiter.close(),
                    );
                    write!(formatter, "#{}", delimiter.open())
                }
                ENotation::Set { elements } => write_set(
                    formatter,
                    pieces,
                    grouping_keywords(elements.iter(), notation_keyword_name)
                        .into_iter()
                        .map(|piece| piece.map_node(|element| &element.value))
                        .collect(),
                ),
                ENotation::Object { entries } => {
                    pieces.object(
                        entries
                            .iter()
                            .map(|entry| (entry.key.value.as_str(), &entry.value.value)),
                    );
                    write!(formatter, "{{")
                }
                ENotation::Quoted { kind, notation } => {
                    pieces.node(&notation.value);
                    write!(formatter, "{}", kind.prefix())
                }
                ENotation::Tagged { tag, notation } => {
                    pieces.node(&notation.value);
                    write!(formatter, "#:{} ", tag.value)
                }
            },
        )
    }
}
