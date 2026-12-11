use std::collections::VecDeque;
use std::fmt::{Display, Formatter, Result as FormatResult};
use std::str::Chars;

use crate::line_index::{ColumnUnit, LineIndex, SourcePosition};
use crate::syntax::{
    DecimalLiteral, Delimiter, ENotation, FloatLiteral, ObjectEntry, QuoteKind, Span, Spanned,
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

    fn peek_nth(&mut self, index: usize) -> Option<char> {
        while self.lookahead.len() <= index {
            let next = self.source.next()?;
            self.lookahead.push_back(next);
        }
        Some(self.lookahead[index])
    }

    pub(crate) fn peek(&mut self) -> Option<char> {
        self.peek_nth(0)
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.lookahead.pop_front();
        self.line_index.record(self.position.offset, character);
        self.position.offset += character.len_utf8();
        Some(character)
    }

    fn skip_while(&mut self, accept: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&accept) {
            self.advance();
        }
    }

    fn advance_while(&mut self, accept: impl Fn(char) -> bool) -> String {
        let mut text = String::new();
        while let Some(character) = self.peek().filter(|&character| accept(character)) {
            self.advance();
            text.push(character);
        }
        text
    }

    fn position(&self) -> Position {
        self.position
    }

    fn error<T>(&self, message: impl Into<String>) -> ParseResult<T> {
        self.error_at(self.position, message)
    }

    fn error_at<T>(&self, position: Position, message: impl Into<String>) -> ParseResult<T> {
        Err(ParseError {
            message: message.into(),
            offset: position.offset,
            character_position: self
                .line_index
                .position(position.offset, ColumnUnit::UnicodeScalar),
        })
    }

    fn span_since(&self, start: Position) -> Span {
        Span {
            start: start.offset,
            end: self.position.offset,
        }
    }
}

trait Parser<Source, T>: Fn(&mut Input<Source>) -> ParseResult<T> {}
impl<Source, T, F: Fn(&mut Input<Source>) -> ParseResult<T>> Parser<Source, T> for F {}

fn expect_text<Source: CharacterSource>(expected: &'static str) -> impl Parser<Source, ()> {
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

fn spanned<Source: CharacterSource, T>(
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

fn complete<'source, T>(
    source: &'source str,
    parser: impl Parser<Chars<'source>, T>,
) -> ParseResult<T> {
    let mut input = Input::new(source.chars());
    skip_trivia(&mut input)?;
    let value = parser(&mut input)?;
    skip_trivia(&mut input)?;
    match input.peek() {
        None => Ok(value),
        Some(unexpected) => input.error(format!("unexpected `{unexpected}`")),
    }
}

pub fn parse_notations(source: &str) -> ParseResult<Vec<Spanned<ENotation>>> {
    complete(source, notations)
}

pub fn parse_notation(source: &str) -> ParseResult<Spanned<ENotation>> {
    complete(source, notation)
}

fn is_delimiter(character: char) -> bool {
    matches!(
        character,
        '(' | ')' | '[' | ']' | '{' | '}' | '"' | ',' | '\'' | '`' | ';' | '|' | '\\'
    ) || character.is_whitespace()
}

fn is_atom_character(character: char) -> bool {
    !is_delimiter(character)
}

pub(crate) fn is_plain_identifier(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(is_atom_character)
        && matches!(classify_atom(name), AtomClass::Identifier)
}

fn skip_until_datum_comment<Source: CharacterSource>(input: &mut Input<Source>) -> bool {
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

pub(crate) fn skip_trivia<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<()> {
    let mut pending_datum_comments = 0usize;
    loop {
        if skip_until_datum_comment(input) {
            pending_datum_comments += 1;
        } else if pending_datum_comments == 0 {
            return Ok(());
        } else {
            notation(input)?;
            pending_datum_comments -= 1;
        }
    }
}

fn notations<Source: CharacterSource>(
    input: &mut Input<Source>,
) -> ParseResult<Vec<Spanned<ENotation>>> {
    let mut notations = Vec::new();
    loop {
        skip_trivia(input)?;
        if input.peek().is_none() {
            return Ok(notations);
        }
        notations.push(notation(input)?);
    }
}

#[derive(Clone, Copy)]
enum Sequence {
    List(Delimiter),
    Vector(Delimiter),
    Set,
}

impl Sequence {
    fn open(self) -> &'static str {
        match self {
            Sequence::List(Delimiter::Parenthesis) => "(",
            Sequence::List(Delimiter::Bracket) => "[",
            Sequence::Vector(Delimiter::Parenthesis) => "#(",
            Sequence::Vector(Delimiter::Bracket) => "#[",
            Sequence::Set => "#{",
        }
    }

    fn close(self) -> char {
        match self {
            Sequence::List(delimiter) | Sequence::Vector(delimiter) => delimiter.close(),
            Sequence::Set => '}',
        }
    }

    fn notation(self, elements: Vec<Spanned<ENotation>>) -> ENotation {
        match self {
            Sequence::List(delimiter) => ENotation::List {
                delimiter,
                elements,
            },
            Sequence::Vector(delimiter) => ENotation::Vector {
                delimiter,
                elements,
            },
            Sequence::Set => ENotation::Set { elements },
        }
    }
}

enum ObjectProgress {
    ExpectingKey,
    AfterKey(Spanned<String>),
    AfterColon(Spanned<String>),
    AfterEntry,
}

enum Frame {
    Sequence {
        sequence: Sequence,
        start: Position,
        elements: Vec<Spanned<ENotation>>,
    },
    Object {
        start: Position,
        entries: Vec<ObjectEntry>,
        progress: ObjectProgress,
    },
    Quoted {
        kind: QuoteKind,
        start: Position,
    },
    DatumComment,
}

enum Step {
    Begin,
    Resume,
    Return(Spanned<ENotation>),
}

pub(crate) fn notation<Source: CharacterSource>(
    input: &mut Input<Source>,
) -> ParseResult<Spanned<ENotation>> {
    let mut frames = Vec::new();
    let mut step = Step::Begin;
    loop {
        step = match step {
            Step::Begin => begin(input, &mut frames)?,
            Step::Resume => resume(input, &mut frames)?,
            Step::Return(notation) => match frames.last_mut() {
                None => return Ok(notation),
                Some(Frame::Quoted { kind, start }) => {
                    let quoted = Spanned {
                        span: input.span_since(*start),
                        value: ENotation::Quoted {
                            kind: *kind,
                            notation: Box::new(notation),
                        },
                    };
                    frames.pop();
                    Step::Return(quoted)
                }
                Some(Frame::DatumComment) => {
                    frames.pop();
                    Step::Resume
                }
                Some(Frame::Sequence { elements, .. }) => {
                    elements.push(notation);
                    Step::Resume
                }
                Some(Frame::Object {
                    entries, progress, ..
                }) => {
                    let ObjectProgress::AfterColon(key) =
                        std::mem::replace(progress, ObjectProgress::AfterEntry)
                    else {
                        unreachable!("an object receives a notation only after a colon");
                    };
                    entries.push(ObjectEntry {
                        key,
                        value: notation,
                    });
                    Step::Resume
                }
            },
        };
    }
}

fn leaf<Source: CharacterSource>(
    input: &mut Input<Source>,
    parser: impl Parser<Source, ENotation>,
) -> ParseResult<Step> {
    spanned(parser)(input).map(Step::Return)
}

fn open_sequence<Source: CharacterSource>(
    input: &mut Input<Source>,
    frames: &mut Vec<Frame>,
    sequence: Sequence,
) -> ParseResult<Step> {
    let start = input.position();
    expect_text(sequence.open())(input)?;
    frames.push(Frame::Sequence {
        sequence,
        start,
        elements: Vec::new(),
    });
    Ok(Step::Resume)
}

fn open_quoted<Source: CharacterSource>(
    input: &mut Input<Source>,
    frames: &mut Vec<Frame>,
) -> ParseResult<Step> {
    let start = input.position();
    let Some(kind) = quote_kind(input) else {
        return input.error("expected a quote prefix");
    };
    expect_text(kind.prefix())(input)?;
    frames.push(Frame::Quoted { kind, start });
    Ok(Step::Resume)
}

fn begin<Source: CharacterSource>(
    input: &mut Input<Source>,
    frames: &mut Vec<Frame>,
) -> ParseResult<Step> {
    match input.peek() {
        Some('(') => open_sequence(input, frames, Sequence::List(Delimiter::Parenthesis)),
        Some('[') => open_sequence(input, frames, Sequence::List(Delimiter::Bracket)),
        Some('{') => {
            let start = input.position();
            expect_text("{")(input)?;
            frames.push(Frame::Object {
                start,
                entries: Vec::new(),
                progress: ObjectProgress::ExpectingKey,
            });
            Ok(Step::Resume)
        }
        Some('\'' | '`' | ',') => open_quoted(input, frames),
        Some('"') => leaf(input, string),
        Some('|') => leaf(input, |input: &mut Input<Source>| {
            quoted_identifier(input).map(ENotation::Identifier)
        }),
        Some('#') => match input.peek_nth(1) {
            Some('(') => open_sequence(input, frames, Sequence::Vector(Delimiter::Parenthesis)),
            Some('[') => open_sequence(input, frames, Sequence::Vector(Delimiter::Bracket)),
            Some('{') => open_sequence(input, frames, Sequence::Set),
            Some('\'' | '`' | ',') => open_quoted(input, frames),
            Some('\\') => leaf(input, character),
            Some('%') => leaf(input, atom),
            _ => leaf(input, boolean),
        },
        Some(start) if is_atom_character(start) => leaf(input, atom),
        Some(unexpected) => input.error(format!("unexpected `{unexpected}`")),
        None => input.error("unexpected end of input"),
    }
}

fn resume<Source: CharacterSource>(
    input: &mut Input<Source>,
    frames: &mut Vec<Frame>,
) -> ParseResult<Step> {
    if skip_until_datum_comment(input) {
        frames.push(Frame::DatumComment);
        return Ok(Step::Resume);
    }
    let frame = frames.last_mut().expect("resume runs inside a frame");
    match frame {
        Frame::Sequence { sequence, .. } => {
            let close = sequence.close();
            match input.peek() {
                Some(next) if next == close => {
                    input.advance();
                    let Some(Frame::Sequence {
                        sequence,
                        start,
                        elements,
                    }) = frames.pop()
                    else {
                        unreachable!("top frame is a sequence");
                    };
                    Ok(Step::Return(Spanned {
                        span: input.span_since(start),
                        value: sequence.notation(elements),
                    }))
                }
                None => input.error(format!("expected `{close}` before end of input")),
                Some(_) => Ok(Step::Begin),
            }
        }
        Frame::Object { progress, .. } => match progress {
            ObjectProgress::ExpectingKey => {
                if input.peek() == Some('}') {
                    return close_object(input, frames);
                }
                *progress = ObjectProgress::AfterKey(spanned(object_key)(input)?);
                Ok(Step::Resume)
            }
            ObjectProgress::AfterKey(key) => {
                let found = input.peek();
                if found != Some(':') {
                    return input.error(format!(
                        "expected `:` after object key `{}`, found {}",
                        key.value,
                        describe(found)
                    ));
                }
                input.advance();
                let ObjectProgress::AfterKey(key) =
                    std::mem::replace(progress, ObjectProgress::AfterEntry)
                else {
                    unreachable!("progress is after a key");
                };
                *progress = ObjectProgress::AfterColon(key);
                Ok(Step::Resume)
            }
            ObjectProgress::AfterColon(key) => {
                if let found @ (None | Some('}')) = input.peek() {
                    return input.error(format!(
                        "expected a value for object key `{}`, found {}",
                        key.value,
                        describe(found)
                    ));
                }
                Ok(Step::Begin)
            }
            ObjectProgress::AfterEntry => match input.peek() {
                Some(',') => {
                    input.advance();
                    *progress = ObjectProgress::ExpectingKey;
                    Ok(Step::Resume)
                }
                Some('}') => close_object(input, frames),
                _ => input.error("expected `,` or `}`"),
            },
        },
        Frame::Quoted { .. } | Frame::DatumComment => Ok(Step::Begin),
    }
}

fn close_object<Source: CharacterSource>(
    input: &mut Input<Source>,
    frames: &mut Vec<Frame>,
) -> ParseResult<Step> {
    expect_text("}")(input)?;
    let Some(Frame::Object { start, entries, .. }) = frames.pop() else {
        unreachable!("top frame is an object");
    };
    Ok(Step::Return(Spanned {
        span: input.span_since(start),
        value: ENotation::Object { entries },
    }))
}

fn quote_kind<Source: CharacterSource>(input: &mut Input<Source>) -> Option<QuoteKind> {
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

fn boolean<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<ENotation> {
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
    Ok(ENotation::Boolean(value))
}

fn character<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<ENotation> {
    expect_text("#\\")(input)?;
    let start = input.position();
    let Some(first) = input.advance() else {
        return input.error("expected a character after `#\\`");
    };
    if !(first.is_alphabetic() && input.peek().is_some_and(char::is_alphabetic)) {
        return Ok(ENotation::Character(first));
    }
    let name = format!("{first}{}", input.advance_while(char::is_alphabetic));
    let value = match name.as_str() {
        "newline" => '\n',
        "return" => '\r',
        "space" => ' ',
        "tab" => '\t',
        name => return input.error_at(start, format!("unknown character name `{name}`")),
    };
    Ok(ENotation::Character(value))
}

fn string<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<ENotation> {
    expect_text("\"")(input)?;
    let mut value = String::new();
    loop {
        match input.advance() {
            Some('"') => return Ok(ENotation::String(value)),
            Some('\\') => {
                let escape = input.position();
                value.push(match input.advance() {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    Some('0') => '\0',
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

fn quoted_identifier<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<String> {
    expect_text("|")(input)?;
    let name = input.advance_while(|character| character != '|');
    expect_text("|")(input)?;
    Ok(name)
}

fn describe(found: Option<char>) -> String {
    match found {
        Some(character) => format!("`{character}`"),
        None => "end of input".to_string(),
    }
}

fn object_key<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<String> {
    let start = input.position();
    match input.peek() {
        Some('|') => quoted_identifier(input),
        Some(first) if is_atom_character(first) => match atom(input)? {
            ENotation::Identifier(name) => Ok(name),
            number => input.error_at(
                start,
                format!("object key must be an identifier, found number `{number}`"),
            ),
        },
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
    LeadingDot,
    UnknownHashSyntax,
}

fn classify_atom(text: &str) -> AtomClass {
    match text.chars().fold(NumberState::Start, NumberState::step) {
        NumberState::Numerator => AtomClass::Integer,
        NumberState::Denominator => AtomClass::Rational,
        NumberState::Fraction => AtomClass::Float,
        _ if is_special_float_literal(text) => AtomClass::Float,
        _ if text.starts_with('.') => AtomClass::LeadingDot,
        _ if text.starts_with('#') && !text.starts_with("#%") => AtomClass::UnknownHashSyntax,
        _ => AtomClass::Identifier,
    }
}

fn atom<Source: CharacterSource>(input: &mut Input<Source>) -> ParseResult<ENotation> {
    let start = input.position();
    let text = input.advance_while(is_atom_character);
    if text.is_empty() {
        return input.error_at(start, "expected an atom");
    }
    let digits = || text.replace('_', "");
    match classify_atom(&text) {
        AtomClass::Integer => Ok(ENotation::Integer(
            digits().parse().expect("integer syntax accepted by BigInt"),
        )),
        AtomClass::Rational => {
            let digits = digits();
            let (numerator, denominator) = digits.split_once('/').expect("rational has a slash");
            Ok(ENotation::Rational {
                numerator: numerator
                    .parse()
                    .expect("numerator syntax accepted by BigInt"),
                denominator: denominator
                    .parse()
                    .expect("denominator syntax accepted by BigUint"),
            })
        }
        AtomClass::Float => Ok(ENotation::Float(float_literal_from_text(&text))),
        AtomClass::LeadingDot => {
            input.error_at(start, format!("identifier `{text}` cannot start with `.`"))
        }
        AtomClass::UnknownHashSyntax => {
            input.error_at(start, format!("unknown `#` syntax `{text}`"))
        }
        AtomClass::Identifier => Ok(ENotation::Identifier(text)),
    }
}
