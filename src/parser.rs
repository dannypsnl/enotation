use std::collections::VecDeque;
use std::fmt::{Display, Formatter, Result as FormatResult};

use crate::events::{Container, Machine, NotationAlgebra, Run};
use crate::line_index::{ColumnUnit, LineIndex, SourcePosition};
use crate::syntax::{
    DecimalLiteral, ENotation, FloatLiteral, KEYWORD_TAG, ObjectEntry, QuoteKind, Scalar, Span,
    Spanned,
};

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub offset: usize,
    pub character_position: SourcePosition,
}

impl Display for ParseError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(
            formatter,
            "{}:{}: {}",
            self.character_position.line_number(),
            self.character_position.column_number(),
            self.message
        )
    }
}

impl std::error::Error for ParseError {}

pub type ParseResult<T> = Result<T, ParseError>;

pub(crate) trait CharacterSource: Iterator<Item = char> {}
impl<Source: Iterator<Item = char>> CharacterSource for Source {}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Position {
    offset: usize,
}

pub(crate) struct Input<Source> {
    source: Source,
    lookahead: VecDeque<char>,
    position: Position,
    line_index: LineIndex,
}

impl<Source: CharacterSource> Input<Source> {
    pub(crate) fn new(source: Source) -> Self {
        Self {
            source,
            lookahead: VecDeque::new(),
            position: Position { offset: 0 },
            line_index: LineIndex::default(),
        }
    }

    pub(crate) fn line_index(&self) -> &LineIndex {
        &self.line_index
    }

    pub(crate) fn source(&mut self) -> &mut Source {
        &mut self.source
    }

    #[inline]
    pub(crate) fn peek_nth(&mut self, index: usize) -> Option<char> {
        while self.lookahead.len() <= index {
            let next = self.source.next()?;
            self.lookahead.push_back(next);
        }
        Some(self.lookahead[index])
    }

    #[inline]
    pub(crate) fn peek(&mut self) -> Option<char> {
        self.peek_nth(0)
    }

    #[inline]
    pub(crate) fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.lookahead.pop_front();
        self.line_index.record(self.position.offset, character);
        self.position.offset += character.len_utf8();
        Some(character)
    }

    pub(crate) fn skip_while(&mut self, accept: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&accept) {
            self.advance();
        }
    }

    pub(crate) fn advance_while(&mut self, accept: impl Fn(char) -> bool) -> String {
        let mut text = String::new();
        while let Some(character) = self.peek().filter(|&character| accept(character)) {
            self.advance();
            text.push(character);
        }
        text
    }

    #[inline]
    pub(crate) fn offset(&self) -> usize {
        self.position.offset
    }

    #[inline]
    pub(crate) fn position(&self) -> Position {
        self.position
    }

    pub(crate) fn error<T>(&self, message: impl Into<String>) -> ParseResult<T> {
        self.error_at(self.position, message)
    }

    pub(crate) fn error_at<T>(
        &self,
        position: Position,
        message: impl Into<String>,
    ) -> ParseResult<T> {
        Err(ParseError {
            message: message.into(),
            offset: position.offset,
            character_position: self
                .line_index
                .position(position.offset, ColumnUnit::UnicodeScalar),
        })
    }

    pub(crate) fn span_since(&self, start: Position) -> Span {
        Span {
            start: start.offset,
            end: self.position.offset,
        }
    }
}

pub(crate) trait Parser<Source, T>: Fn(&mut Input<Source>) -> ParseResult<T> {}
impl<Source, T, F: Fn(&mut Input<Source>) -> ParseResult<T>> Parser<Source, T> for F {}

pub(crate) fn expect_text<Source: CharacterSource>(
    expected: &'static str,
) -> impl Parser<Source, ()> {
    move |input: &mut Input<Source>| {
        for (index, expected_character) in expected.chars().enumerate() {
            if input.peek_nth(index) != Some(expected_character) {
                return input.error(format!("expected `{expected}`"));
            }
        }
        for _ in expected.chars() {
            input.advance();
        }
        Ok(())
    }
}

pub(crate) fn spanned<Source: CharacterSource, T>(
    parser: impl Parser<Source, T>,
) -> impl Parser<Source, Spanned<T>> {
    move |input: &mut Input<Source>| {
        let start = input.position();
        let value = parser(input)?;
        Ok(Spanned {
            span: input.span_since(start),
            value,
        })
    }
}

pub struct PartialNotation(PartialNode);

enum PartialNode {
    Sequence {
        container: Container,
        start: usize,
        elements: Vec<Spanned<ENotation>>,
        entries: Vec<ObjectEntry>,
        key: Option<Spanned<String>>,
    },
    Object {
        start: usize,
        entries: Vec<ObjectEntry>,
        key: Option<Spanned<String>>,
    },
    Quoted {
        kind: QuoteKind,
        start: usize,
        notation: Option<Spanned<ENotation>>,
    },
    Tagged {
        tag: Spanned<String>,
        start: usize,
        notation: Option<Spanned<ENotation>>,
    },
}

impl PartialNode {
    fn open(container: Container, start: usize) -> Self {
        match container {
            Container::Object => PartialNode::Object {
                start,
                entries: Vec::new(),
                key: None,
            },
            Container::Quoted(kind) => PartialNode::Quoted {
                kind,
                start,
                notation: None,
            },
            Container::Tagged(tag) => PartialNode::Tagged {
                tag,
                start,
                notation: None,
            },
            sequence => PartialNode::Sequence {
                container: sequence,
                start,
                elements: Vec::new(),
                entries: Vec::new(),
                key: None,
            },
        }
    }

    fn give(&mut self, notation: Spanned<ENotation>) {
        match self {
            PartialNode::Sequence {
                elements,
                entries,
                key,
                ..
            } => match key.take() {
                Some(key) => entries.push(ObjectEntry {
                    key,
                    value: notation,
                }),
                None => elements.push(notation),
            },
            PartialNode::Object { entries, key, .. } => entries.push(ObjectEntry {
                key: key.take().expect("an object value follows its key"),
                value: notation,
            }),
            PartialNode::Quoted { notation: slot, .. }
            | PartialNode::Tagged { notation: slot, .. } => *slot = Some(notation),
        }
    }

    fn close(self, end: usize) -> Spanned<ENotation> {
        let (start, value) = match self {
            PartialNode::Sequence {
                container,
                start,
                elements,
                entries,
                ..
            } => (
                start,
                match container {
                    Container::List(delimiter) => ENotation::List {
                        delimiter,
                        elements: elements.into(),
                        entries: entries.into(),
                    },
                    Container::Vector(delimiter) => ENotation::Vector {
                        delimiter,
                        elements: elements.into(),
                    },
                    Container::Set => ENotation::Set {
                        elements: elements.into(),
                    },
                    Container::Object | Container::Quoted(_) | Container::Tagged(_) => {
                        unreachable!("objects, quotes and tags are not sequences")
                    }
                },
            ),
            PartialNode::Object { start, entries, .. } => (
                start,
                ENotation::Object {
                    entries: entries.into(),
                },
            ),
            PartialNode::Quoted {
                kind,
                start,
                notation,
            } => (
                start,
                ENotation::Quoted {
                    kind,
                    notation: notation.expect("a quote closes after its notation").into(),
                },
            ),
            PartialNode::Tagged {
                tag,
                start,
                notation,
            } => (
                start,
                ENotation::Tagged {
                    tag,
                    notation: notation.expect("a tag closes after its notation").into(),
                },
            ),
        };
        Spanned {
            span: Span { start, end },
            value,
        }
    }
}

pub struct SyntaxTree;

impl NotationAlgebra for SyntaxTree {
    type Partial = PartialNotation;
    type Output = Spanned<ENotation>;

    fn open(&mut self, container: Container, start: usize) -> PartialNotation {
        PartialNotation(PartialNode::open(container, start))
    }

    fn key(&mut self, partial: &mut PartialNotation, key: Spanned<String>) {
        let (PartialNode::Object { key: slot, .. } | PartialNode::Sequence { key: slot, .. }) =
            &mut partial.0
        else {
            unreachable!("keys appear only inside lists and objects");
        };
        *slot = Some(key);
    }

    fn scalar(&mut self, scalar: Spanned<Scalar>) -> Spanned<ENotation> {
        Spanned {
            span: scalar.span,
            value: ENotation::from(scalar.value),
        }
    }

    fn give(&mut self, partial: &mut PartialNotation, child: Spanned<ENotation>) {
        partial.0.give(child);
    }

    fn close(&mut self, partial: PartialNotation, end: usize) -> Spanned<ENotation> {
        partial.0.close(end)
    }
}

pub fn parse_notations(source: &str) -> ParseResult<Vec<Spanned<ENotation>>> {
    parse_notations_with_algebra(source, &mut SyntaxTree)
}

pub fn parse_notation(source: &str) -> ParseResult<Spanned<ENotation>> {
    parse_notation_with_algebra(source, &mut SyntaxTree)
}

pub fn parse_notations_with_algebra<Algebra: NotationAlgebra>(
    source: &str,
    algebra: &mut Algebra,
) -> ParseResult<Vec<Algebra::Output>> {
    let mut machine = Machine::new(source.chars());
    let mut run = Run::new();
    let mut outputs = Vec::new();
    while let Some(output) = machine.next_output(&mut run, algebra)? {
        outputs.push(output);
    }
    Ok(outputs)
}

pub fn parse_notation_with_algebra<Algebra: NotationAlgebra>(
    source: &str,
    algebra: &mut Algebra,
) -> ParseResult<Algebra::Output> {
    let mut machine = Machine::new(source.chars());
    let mut run = Run::new();
    let Some(output) = machine.next_output(&mut run, algebra)? else {
        return machine.error_here("unexpected end of input");
    };
    machine.expect_no_more_notations(&mut run, algebra)?;
    Ok(output)
}

fn is_delimiter(character: char) -> bool {
    matches!(
        character,
        '(' | ')' | '[' | ']' | '{' | '}' | '"' | ',' | '\'' | '`' | ';' | '|' | '\\'
    ) || character.is_whitespace()
}

pub(crate) fn is_atom_character(character: char) -> bool {
    !is_delimiter(character)
}

pub(crate) fn is_plain_identifier(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(is_atom_character)
        && matches!(classify_atom(name), AtomClass::Identifier)
}

pub(crate) fn skip_until_datum_comment<Source: CharacterSource>(input: &mut Input<Source>) -> bool {
    loop {
        match input.peek() {
            Some(whitespace) if whitespace.is_whitespace() => {
                input.advance();
            }
            Some(';') => input.skip_while(|character| character != '\n'),
            Some('#') if input.peek_nth(1) == Some(';') => {
                input.advance();
                input.advance();
                return true;
            }
            _ => return false,
        }
    }
}

pub(crate) fn quote_kind<Source: CharacterSource>(input: &mut Input<Source>) -> Option<QuoteKind> {
    match input.peek()? {
        '\'' => Some(QuoteKind::Quote),
        '`' => Some(QuoteKind::Quasiquote),
        ',' if input.peek_nth(1) == Some('@') => Some(QuoteKind::UnquoteSplicing),
        ',' => Some(QuoteKind::Unquote),
        '#' => match input.peek_nth(1)? {
            '\'' => Some(QuoteKind::Syntax),
            '`' => Some(QuoteKind::Quasisyntax),
            ',' if input.peek_nth(2) == Some('@') => Some(QuoteKind::UnsyntaxSplicing),
            ',' => Some(QuoteKind::Unsyntax),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn boolean<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<Scalar> {
    let start = input.position();
    expect_text("#")(input)?;
    let value = match input.advance() {
        Some('t') => true,
        Some('f') => false,
        _ => return input.error_at(start, "expected `#t` or `#f`"),
    };
    if input.peek().is_some_and(is_atom_character) {
        return input.error_at(start, "unknown `#` syntax");
    }
    Ok(Scalar::Boolean(value))
}

pub(crate) fn character<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<Scalar> {
    expect_text("#\\")(input)?;
    let start = input.position();
    let Some(first) = input.advance() else {
        return input.error("expected a character after `#\\`");
    };
    if first == 'u' && input.peek() == Some('{') {
        return unicode_scalar(input, start).map(Scalar::Character);
    }
    if !(first.is_alphabetic() && input.peek().is_some_and(char::is_alphabetic)) {
        return Ok(Scalar::Character(first));
    }
    let name = format!("{first}{}", input.advance_while(char::is_alphabetic));
    let value = match name.as_str() {
        "newline" => '\n',
        "return" => '\r',
        "space" => ' ',
        "tab" => '\t',
        name => return input.error_at(start, format!("unknown character name `{name}`")),
    };
    Ok(Scalar::Character(value))
}

fn unicode_scalar<Source: CharacterSource>(
    input: &mut Input<Source>,
    escape: Position,
) -> ParseResult<char> {
    if input.advance() != Some('{') {
        return input.error_at(escape, "expected `{` after `u` in a Unicode escape");
    }
    let digits = input.advance_while(|character| character.is_ascii_hexdigit());
    if input.advance() != Some('}') || digits.is_empty() || digits.len() > 6 {
        return input.error_at(
            escape,
            "a Unicode escape is `u{` with 1 to 6 hex digits and `}`",
        );
    }
    let scalar = u32::from_str_radix(&digits, 16).expect("1 to 6 hex digits fit in u32");
    match char::from_u32(scalar) {
        Some(character) => Ok(character),
        None => input.error_at(escape, format!("U+{digits} is not a Unicode scalar value")),
    }
}

pub(crate) fn string<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<Scalar> {
    expect_text("\"")(input)?;
    let mut value = String::new();
    loop {
        match input.advance() {
            Some('"') => return Ok(Scalar::String(value)),
            Some('\\') => {
                let escape = input.position();
                value.push(match input.advance() {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    Some('0') => '\0',
                    Some('u') => unicode_scalar(input, escape)?,
                    Some(unknown) => {
                        return input.error_at(escape, format!("unknown escape `\\{unknown}`"));
                    }
                    None => return input.error("unterminated string"),
                });
            }
            Some(character) => value.push(character),
            None => return input.error("unterminated string"),
        }
    }
}

pub(crate) fn quoted_identifier<Source: CharacterSource>(
    input: &mut Input<Source>,
) -> ParseResult<String> {
    expect_text("|")(input)?;
    let name = input.advance_while(|character| character != '|');
    expect_text("|")(input)?;
    Ok(name)
}

pub(crate) enum Atom {
    Scalar(Scalar),
    Label(String),
}

pub(crate) fn quoted_identifier_or_label<Source: CharacterSource>(
    input: &mut Input<Source>,
) -> ParseResult<Atom> {
    let name = quoted_identifier(input)?;
    let colon_touches =
        input.peek() == Some(':') && !input.peek_nth(1).is_some_and(is_atom_character);
    if colon_touches {
        input.advance();
        return Ok(Atom::Label(name));
    }
    Ok(Atom::Scalar(Scalar::Identifier(name)))
}

pub(crate) fn is_tag_name(name: &str) -> bool {
    is_plain_identifier(name)
        && (name == KEYWORD_TAG
            || QuoteKind::from_tag_name(name).is_some()
            || name
                .split_once('/')
                .is_some_and(|(prefix, rest)| !prefix.is_empty() && !rest.is_empty()))
}

pub(crate) fn keyword_name<Source: CharacterSource>(
    input: &mut Input<Source>,
) -> ParseResult<String> {
    let start = input.position();
    match input.peek() {
        Some('|') => quoted_identifier(input),
        Some(first) if is_atom_character(first) => {
            let text = input.advance_while(is_atom_character);
            if !is_plain_identifier(&text) {
                return input.error_at(start, format!("keyword `{text}` is not an identifier"));
            }
            Ok(text)
        }
        found => input.error(format!("expected a keyword, found {}", describe(found))),
    }
}

pub(crate) fn tag_name<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<String> {
    let start = input.position();
    let name = input.advance_while(is_atom_character);
    if name.is_empty() {
        return input.error_at(start, "expected a tag name after `#:`");
    }
    if !is_tag_name(&name) {
        return input.error_at(
            start,
            format!("tag `{name}` is neither of the form `prefix/name` nor reserved"),
        );
    }
    Ok(name)
}

pub(crate) fn describe(found: Option<char>) -> String {
    match found {
        Some(character) => format!("`{character}`"),
        None => "end of input".to_string(),
    }
}

pub(crate) fn object_key<Source: CharacterSource>(
    input: &mut Input<Source>,
) -> ParseResult<(String, bool)> {
    let start = input.position();
    match input.peek() {
        Some('|') => Ok((quoted_identifier(input)?, false)),
        Some(first) if is_atom_character(first) => {
            let text = input.advance_while(is_atom_character);
            let (text, separated) = match text.strip_suffix(':') {
                Some(key) if !key.is_empty() => (key.to_string(), true),
                _ => (text, false),
            };
            match scalar_from_atom_text(input, start, text)? {
                Scalar::Identifier(name) => Ok((name, separated)),
                number => input.error_at(
                    start,
                    format!(
                        "object key must be an identifier, found number `{}`",
                        ENotation::from(number)
                    ),
                ),
            }
        }
        found => input.error_at(
            start,
            format!("expected an object key, found {}", describe(found)),
        ),
    }
}

#[derive(Clone, Copy)]
enum NumberState {
    Start,
    Sign,
    Numerator,
    NumeratorSeparator,
    Slash,
    Denominator,
    DenominatorSeparator,
    Dot,
    Fraction,
    FractionSeparator,
    Reject,
}

impl NumberState {
    fn step(self, character: char) -> Self {
        use NumberState::*;
        let digit = character.is_ascii_digit();
        match (self, character) {
            (Start, '+' | '-') => Sign,
            (Start | Sign, '.') => Dot,
            (Start | Sign | Numerator | NumeratorSeparator, _) if digit => Numerator,
            (Numerator, '_') => NumeratorSeparator,
            (Numerator, '/') => Slash,
            (Numerator, '.') => Dot,
            (Slash | Denominator | DenominatorSeparator, _) if digit => Denominator,
            (Denominator, '_') => DenominatorSeparator,
            (Dot | Fraction | FractionSeparator, _) if digit => Fraction,
            (Fraction, '_') => FractionSeparator,
            _ => Reject,
        }
    }
}

fn is_special_float_literal(text: &str) -> bool {
    matches!(text, "+inf.0" | "-inf.0" | "+nan.0" | "-nan.0")
}

fn float_literal_from_text(text: &str) -> FloatLiteral {
    match text {
        "+inf.0" => FloatLiteral::PositiveInfinity,
        "-inf.0" => FloatLiteral::NegativeInfinity,
        "+nan.0" | "-nan.0" => FloatLiteral::NotANumber,
        decimal => FloatLiteral::Finite(decimal_literal_from_text(decimal)),
    }
}

pub(crate) fn decimal_literal_from_text(text: &str) -> DecimalLiteral {
    let without_separators = text.replace('_', "");
    let (negative, unsigned) = match without_separators.strip_prefix('-') {
        Some(unsigned) => (true, unsigned),
        None => (
            false,
            without_separators
                .strip_prefix('+')
                .unwrap_or(&without_separators),
        ),
    };
    let (integer_part, fraction_part) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    DecimalLiteral {
        negative,
        digits: format!("{integer_part}{fraction_part}")
            .parse()
            .expect("decimal digits accepted by BigUint"),
        digits_after_point: fraction_part.len(),
    }
}

enum AtomClass {
    Integer,
    Rational,
    Float,
    Identifier,
    LoneDot,
    UnknownHashSyntax,
    TrailingColon,
}

fn classify_atom(text: &str) -> AtomClass {
    match text.chars().fold(NumberState::Start, NumberState::step) {
        NumberState::Numerator => AtomClass::Integer,
        NumberState::Denominator => AtomClass::Rational,
        NumberState::Fraction => AtomClass::Float,
        _ if is_special_float_literal(text) => AtomClass::Float,
        _ if text == "." => AtomClass::LoneDot,
        _ if text.starts_with('#') && !text.starts_with("#%") => AtomClass::UnknownHashSyntax,
        _ if text != ":" && text.ends_with(':') => AtomClass::TrailingColon,
        _ => AtomClass::Identifier,
    }
}

pub(crate) fn atom<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<Atom> {
    let start = input.position();
    let text = input.advance_while(is_atom_character);
    if text.is_empty() {
        return input.error_at(start, "expected an atom");
    }
    if let AtomClass::TrailingColon = classify_atom(&text) {
        let name = &text[..text.len() - ':'.len_utf8()];
        if !is_plain_identifier(name) {
            return input.error_at(
                start,
                format!("label `{text}` does not name an identifier; write `|{name}|:`"),
            );
        }
        return Ok(Atom::Label(name.to_string()));
    }
    scalar_from_atom_text(input, start, text).map(Atom::Scalar)
}

fn scalar_from_atom_text<Source: CharacterSource>(
    input: &mut Input<Source>,
    start: Position,
    text: String,
) -> ParseResult<Scalar> {
    let digits = || text.replace('_', "");
    match classify_atom(&text) {
        AtomClass::Integer => Ok(Scalar::Integer(
            digits().parse().expect("integer syntax accepted by BigInt"),
        )),
        AtomClass::Rational => {
            let digits = digits();
            let (numerator, denominator) = digits.split_once('/').expect("rational has a slash");
            Ok(Scalar::Rational {
                numerator: numerator
                    .parse()
                    .expect("numerator syntax accepted by BigInt"),
                denominator: denominator
                    .parse()
                    .expect("denominator syntax accepted by BigUint"),
            })
        }
        AtomClass::Float => Ok(Scalar::Float(float_literal_from_text(&text))),
        AtomClass::LoneDot => input.error_at(start, "illegal use of `.`"),
        AtomClass::UnknownHashSyntax => {
            input.error_at(start, format!("unknown `#` syntax `{text}`"))
        }
        AtomClass::TrailingColon => {
            input.error_at(start, format!("identifier `{text}` cannot end with `:`"))
        }
        AtomClass::Identifier => Ok(Scalar::Identifier(text)),
    }
}
