use std::fmt::{Display, Formatter, Result as FormatResult};

use crate::float::Float;
use crate::{Delimiter, DiagnosticSpan, EFile, ENotation, ENotationBody, ObjectEntry, QuoteKind};

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub offset: usize,
    pub line: usize,
    pub column: usize,
}

impl Display for ParseError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        write!(formatter, "{}:{}: {}", self.line, self.column, self.message)
    }
}

impl std::error::Error for ParseError {}

pub type ParseResult<T> = Result<T, ParseError>;

#[derive(Debug, Clone, Copy)]
struct Input<'source> {
    source: &'source str,
    offset: usize,
    line: usize,
    column: usize,
}

impl<'source> Input<'source> {
    fn new(source: &'source str) -> Self {
        Self {
            source,
            offset: 0,
            line: 1,
            column: 1,
        }
    }

    fn remaining(&self) -> &'source str {
        &self.source[self.offset..]
    }

    fn peek(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    fn peek_nth(&self, index: usize) -> Option<char> {
        self.remaining().chars().nth(index)
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.offset += character.len_utf8();
        if character == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(character)
    }

    fn advance_while(&mut self, accept: impl Fn(char) -> bool) -> &'source str {
        let start = self.offset;
        while self.peek().is_some_and(&accept) {
            self.advance();
        }
        &self.source[start..self.offset]
    }

    fn text_since(&self, start: Input<'source>) -> &'source str {
        &self.source[start.offset..self.offset]
    }

    fn error<T>(&self, message: impl Into<String>) -> ParseResult<T> {
        Err(ParseError {
            message: message.into(),
            offset: self.offset,
            line: self.line,
            column: self.column,
        })
    }

    fn span_since(&self, start: Input<'source>) -> DiagnosticSpan {
        DiagnosticSpan {
            start_line: start.line,
            start_column: start.column,
            start_offset: start.offset,
            end_line: self.line,
            end_column: self.column,
            end_offset: self.offset,
            text: self.text_since(start).to_string(),
            file: None,
        }
    }
}

trait Parser<'source, T>: Fn(&mut Input<'source>) -> ParseResult<T> {}
impl<'source, T, F: Fn(&mut Input<'source>) -> ParseResult<T>> Parser<'source, T> for F {}

fn expect_text<'source>(expected: &'static str) -> impl Parser<'source, ()> {
    move |input: &mut Input<'source>| {
        if input.remaining().starts_with(expected) {
            for _ in expected.chars() {
                input.advance();
            }
            Ok(())
        } else {
            input.error(format!("expected `{expected}`"))
        }
    }
}

fn spanned<'source, T>(
    parser: impl Parser<'source, T>,
) -> impl Parser<'source, (DiagnosticSpan, T)> {
    move |input: &mut Input<'source>| {
        let start = *input;
        let value = parser(input)?;
        Ok((input.span_since(start), value))
    }
}

fn prefixed<'source, T>(
    prefix: &'static str,
    parser: impl Parser<'source, T>,
) -> impl Parser<'source, T> {
    let prefix = expect_text(prefix);
    move |input: &mut Input<'source>| {
        prefix(input)?;
        skip_trivia(input)?;
        parser(input)
    }
}

fn repeat_until<'source, T>(
    close: char,
    item: impl Parser<'source, T>,
) -> impl Parser<'source, Vec<T>> {
    move |input: &mut Input<'source>| {
        let mut items = Vec::new();
        loop {
            skip_trivia(input)?;
            match input.peek() {
                Some(next) if next == close => return Ok(items),
                None => return input.error(format!("expected `{close}` before end of input")),
                Some(_) => items.push(item(input)?),
            }
        }
    }
}

fn separated_until<'source, T>(
    separator: char,
    close: char,
    item: impl Parser<'source, T>,
) -> impl Parser<'source, Vec<T>> {
    move |input: &mut Input<'source>| {
        let mut items = Vec::new();
        skip_trivia(input)?;
        if input.peek() == Some(close) {
            return Ok(items);
        }
        loop {
            items.push(item(input)?);
            skip_trivia(input)?;
            match input.peek() {
                Some(next) if next == separator => {
                    input.advance();
                    skip_trivia(input)?;
                    if input.peek() == Some(close) {
                        return Ok(items);
                    }
                }
                Some(next) if next == close => return Ok(items),
                _ => return input.error(format!("expected `{separator}` or `{close}`")),
            }
        }
    }
}

fn delimited<'source, T>(
    open: &'static str,
    items: impl Parser<'source, Vec<T>>,
    close: &'static str,
) -> impl Parser<'source, Vec<T>> {
    let open = expect_text(open);
    let close = expect_text(close);
    move |input: &mut Input<'source>| {
        open(input)?;
        let values = items(input)?;
        close(input)?;
        Ok(values)
    }
}

fn complete<'source, T>(source: &'source str, parser: impl Parser<'source, T>) -> ParseResult<T> {
    let mut input = Input::new(source);
    skip_trivia(&mut input)?;
    let value = parser(&mut input)?;
    skip_trivia(&mut input)?;
    match input.peek() {
        None => Ok(value),
        Some(unexpected) => input.error(format!("unexpected `{unexpected}`")),
    }
}

pub fn parse_file(source: &str) -> ParseResult<EFile> {
    complete(source, file)
}

pub fn parse_notation(source: &str) -> ParseResult<ENotation> {
    complete(source, notation)
}

fn is_delimiter(character: char) -> bool {
    character.is_whitespace() || "()[]{}\",'`;|\\".contains(character)
}

fn is_atom_character(character: char) -> bool {
    !is_delimiter(character)
}

pub(crate) fn is_plain_identifier(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(is_atom_character)
        && matches!(classify_atom(name), AtomClass::Identifier)
}

fn skip_trivia(input: &mut Input) -> ParseResult<()> {
    loop {
        match (input.peek(), input.peek_nth(1)) {
            (Some(whitespace), _) if whitespace.is_whitespace() => {
                input.advance();
            }
            (Some(';'), _) => {
                input.advance_while(|character| character != '\n');
            }
            (Some('#'), Some(';')) => {
                input.advance();
                input.advance();
                skip_trivia(input)?;
                notation(input)?;
            }
            _ => return Ok(()),
        }
    }
}

fn file(input: &mut Input) -> ParseResult<EFile> {
    let mut notations = Vec::new();
    loop {
        skip_trivia(input)?;
        if input.peek().is_none() {
            return Ok(EFile { notations });
        }
        notations.push(notation(input)?);
    }
}

fn notation(input: &mut Input) -> ParseResult<ENotation> {
    let (span, body) = spanned(notation_body)(input)?;
    Ok(ENotation { span, body })
}

fn notation_body(input: &mut Input) -> ParseResult<ENotationBody> {
    match (input.peek(), input.peek_nth(1)) {
        (Some('('), _) => list(Delimiter::Parenthesis)(input),
        (Some('['), _) => list(Delimiter::Bracket)(input),
        (Some('{'), _) => object(input),
        (Some('#'), Some('(')) => vector(Delimiter::Parenthesis)(input),
        (Some('#'), Some('[')) => vector(Delimiter::Bracket)(input),
        (Some('#'), Some('{')) => set(input),
        (Some('\'' | '`' | ',' | '#'), _) if quote_kind(input).is_some() => quoted(input),
        (Some('"'), _) => string(input),
        (Some('|'), _) => quoted_identifier(input).map(ENotationBody::Identifier),
        (Some('#'), Some('\\')) => character(input),
        (Some('#'), Some('%')) => atom(input),
        (Some('#'), _) => boolean(input),
        (Some(start), _) if is_atom_character(start) => atom(input),
        (Some(unexpected), _) => input.error(format!("unexpected `{unexpected}`")),
        (None, _) => input.error("unexpected end of input"),
    }
}

fn quote_kind(input: &Input) -> Option<QuoteKind> {
    match (input.peek(), input.peek_nth(1), input.peek_nth(2)) {
        (Some('\''), _, _) => Some(QuoteKind::Quote),
        (Some('`'), _, _) => Some(QuoteKind::Quasiquote),
        (Some(','), Some('@'), _) => Some(QuoteKind::UnquoteSplicing),
        (Some(','), _, _) => Some(QuoteKind::Unquote),
        (Some('#'), Some('\''), _) => Some(QuoteKind::Syntax),
        (Some('#'), Some('`'), _) => Some(QuoteKind::Quasisyntax),
        (Some('#'), Some(','), Some('@')) => Some(QuoteKind::UnsyntaxSplicing),
        (Some('#'), Some(','), _) => Some(QuoteKind::Unsyntax),
        _ => None,
    }
}

fn quoted(input: &mut Input) -> ParseResult<ENotationBody> {
    let Some(kind) = quote_kind(input) else {
        return input.error("expected a quote prefix");
    };
    let notation = prefixed(kind.prefix(), notation)(input)?;
    Ok(ENotationBody::Quoted {
        kind,
        notation: Box::new(notation),
    })
}

fn boolean(input: &mut Input) -> ParseResult<ENotationBody> {
    let start = *input;
    expect_text("#")(input)?;
    let value = match input.advance() {
        Some('t') => true,
        Some('f') => false,
        _ => return start.error("expected `#t` or `#f`"),
    };
    if input.peek().is_some_and(is_atom_character) {
        return start.error("unknown `#` syntax");
    }
    Ok(ENotationBody::Boolean(value))
}

fn character(input: &mut Input) -> ParseResult<ENotationBody> {
    expect_text("#\\")(input)?;
    let start = *input;
    let Some(first) = input.advance() else {
        return input.error("expected a character after `#\\`");
    };
    if !(first.is_alphabetic() && input.peek().is_some_and(char::is_alphabetic)) {
        return Ok(ENotationBody::Character(first));
    }
    input.advance_while(char::is_alphabetic);
    let value = match input.text_since(start) {
        "newline" => '\n',
        "return" => '\r',
        "space" => ' ',
        "tab" => '\t',
        name => return start.error(format!("unknown character name `{name}`")),
    };
    Ok(ENotationBody::Character(value))
}

fn string(input: &mut Input) -> ParseResult<ENotationBody> {
    expect_text("\"")(input)?;
    let mut value = String::new();
    loop {
        match input.advance() {
            Some('"') => return Ok(ENotationBody::String(value)),
            Some('\\') => {
                let escape = *input;
                value.push(match input.advance() {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    Some('0') => '\0',
                    Some(unknown) => return escape.error(format!("unknown escape `\\{unknown}`")),
                    None => return input.error("unterminated string"),
                });
            }
            Some(character) => value.push(character),
            None => return input.error("unterminated string"),
        }
    }
}

fn quoted_identifier(input: &mut Input) -> ParseResult<String> {
    expect_text("|")(input)?;
    let name = input.advance_while(|character| character != '|');
    expect_text("|")(input)?;
    Ok(name.to_string())
}

fn identifier(input: &mut Input) -> ParseResult<String> {
    if input.peek() == Some('|') {
        return quoted_identifier(input);
    }
    let start = *input;
    match atom(input)? {
        ENotationBody::Identifier(name) => Ok(name),
        _ => start.error("expected identifier, found number"),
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
        _ if Float::is_special_literal(text) => AtomClass::Float,
        _ if text.starts_with('.') => AtomClass::LeadingDot,
        _ if text.starts_with('#') && !text.starts_with("#%") => AtomClass::UnknownHashSyntax,
        _ => AtomClass::Identifier,
    }
}

fn atom(input: &mut Input) -> ParseResult<ENotationBody> {
    let start = *input;
    let text = input.advance_while(is_atom_character);
    if text.is_empty() {
        return start.error("expected an atom");
    }
    let digits = || text.replace('_', "");
    match classify_atom(text) {
        AtomClass::Integer => Ok(ENotationBody::Integer(
            digits().parse().expect("integer syntax accepted by BigInt"),
        )),
        AtomClass::Rational => {
            let digits = digits();
            let (numerator, denominator) = digits.split_once('/').expect("rational has a slash");
            Ok(ENotationBody::Rational {
                numerator: numerator
                    .parse()
                    .expect("numerator syntax accepted by BigInt"),
                denominator: denominator
                    .parse()
                    .expect("denominator syntax accepted by BigUint"),
            })
        }
        AtomClass::Float => Ok(ENotationBody::Float(Float::from_literal_text(text))),
        AtomClass::LeadingDot => start.error(format!("identifier `{text}` cannot start with `.`")),
        AtomClass::UnknownHashSyntax => start.error(format!("unknown `#` syntax `{text}`")),
        AtomClass::Identifier => Ok(ENotationBody::Identifier(text.to_string())),
    }
}

fn list<'source>(delimiter: Delimiter) -> impl Parser<'source, ENotationBody> {
    move |input: &mut Input<'source>| {
        let elements = match delimiter {
            Delimiter::Parenthesis => delimited("(", repeat_until(')', notation), ")")(input)?,
            Delimiter::Bracket => delimited("[", repeat_until(']', notation), "]")(input)?,
        };
        Ok(ENotationBody::List {
            delimiter,
            elements,
        })
    }
}

fn vector<'source>(delimiter: Delimiter) -> impl Parser<'source, ENotationBody> {
    move |input: &mut Input<'source>| {
        let elements = match delimiter {
            Delimiter::Parenthesis => delimited("#(", repeat_until(')', notation), ")")(input)?,
            Delimiter::Bracket => delimited("#[", repeat_until(']', notation), "]")(input)?,
        };
        Ok(ENotationBody::Vector {
            delimiter,
            elements,
        })
    }
}

fn set(input: &mut Input) -> ParseResult<ENotationBody> {
    let elements = delimited("#{", repeat_until('}', notation), "}")(input)?;
    Ok(ENotationBody::Set { elements })
}

fn object(input: &mut Input) -> ParseResult<ENotationBody> {
    let entries = delimited("{", separated_until(',', '}', object_entry), "}")(input)?;
    Ok(ENotationBody::Object { entries })
}

fn object_entry(input: &mut Input) -> ParseResult<ObjectEntry> {
    let key = identifier(input)?;
    skip_trivia(input)?;
    let value = prefixed(":", notation)(input)?;
    Ok(ObjectEntry { key, value })
}
