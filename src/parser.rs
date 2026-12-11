use std::fmt::Display;

use crate::container::Container;
use crate::container::list::{BList, List, PList};
use crate::container::object::{Object, ObjectPair};
use crate::container::set::Set;
use crate::container::vector::{BVector, PVector, Vector};
use crate::literal::{Boolean, Char, Float, Identifier, Integer, Literal, Rational, String_};
use crate::quoting::{QuasiQuote, Quote, Quoting, Unquote, UnquoteSplicing};
use crate::syntaxing::{QuasiSyntax, Syntax, Syntaxing, Unsyntax, UnsyntaxSplicing};
use crate::{DiagnosticSpan, EFile, ENotation, ENotationBody};

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub offset: usize,
    pub line: usize,
    pub col: usize,
}

impl Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.col, self.message)
    }
}

impl std::error::Error for ParseError {}

pub type PResult<T> = Result<T, ParseError>;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Input<'a> {
    src: &'a str,
    offset: usize,
    line: usize,
    col: usize,
}

impl<'a> Input<'a> {
    pub(crate) fn new(src: &'a str) -> Self {
        Self {
            src,
            offset: 0,
            line: 1,
            col: 1,
        }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.offset..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek_second(&self) -> Option<char> {
        self.rest().chars().nth(1)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.offset += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn bump_while(&mut self, accept: impl Fn(char) -> bool) -> &'a str {
        let start = self.offset;
        while self.peek().is_some_and(&accept) {
            self.bump();
        }
        &self.src[start..self.offset]
    }

    fn error<T>(&self, message: impl Into<String>) -> PResult<T> {
        Err(ParseError {
            message: message.into(),
            offset: self.offset,
            line: self.line,
            col: self.col,
        })
    }

    fn span_since(&self, start: Input<'a>) -> DiagnosticSpan {
        DiagnosticSpan {
            start_line: start.line,
            start_col: start.col,
            start_offset: start.offset,
            end_line: self.line,
            end_col: self.col,
            end_offset: self.offset,
            span: self.src[start.offset..self.offset].to_string(),
            file: None,
        }
    }
}

pub(crate) trait Parser<'a, T>: Fn(&mut Input<'a>) -> PResult<T> {}
impl<'a, T, F: Fn(&mut Input<'a>) -> PResult<T>> Parser<'a, T> for F {}

fn tag<'a>(expected: &'static str) -> impl Parser<'a, ()> {
    move |input: &mut Input<'a>| {
        if input.rest().starts_with(expected) {
            for _ in expected.chars() {
                input.bump();
            }
            Ok(())
        } else {
            input.error(format!("expected `{expected}`"))
        }
    }
}

fn map<'a, A, B>(parser: impl Parser<'a, A>, f: impl Fn(A) -> B) -> impl Parser<'a, B> {
    move |input: &mut Input<'a>| parser(input).map(&f)
}

fn spanned<'a, T>(parser: impl Parser<'a, T>) -> impl Parser<'a, (DiagnosticSpan, T)> {
    move |input: &mut Input<'a>| {
        let start = *input;
        let value = parser(input)?;
        Ok((input.span_since(start), value))
    }
}

fn prefixed<'a, T>(prefix: &'static str, parser: impl Parser<'a, T>) -> impl Parser<'a, T> {
    let prefix = tag(prefix);
    move |input: &mut Input<'a>| {
        prefix(input)?;
        trivia(input)?;
        parser(input)
    }
}

fn many_until<'a, T>(close: char, item: impl Parser<'a, T>) -> impl Parser<'a, Vec<T>> {
    move |input: &mut Input<'a>| {
        let mut items = Vec::new();
        loop {
            trivia(input)?;
            match input.peek() {
                Some(c) if c == close => return Ok(items),
                None => return input.error(format!("expected `{close}` before end of input")),
                Some(_) => items.push(item(input)?),
            }
        }
    }
}

fn separated_until<'a, T>(
    separator: char,
    close: char,
    item: impl Parser<'a, T>,
) -> impl Parser<'a, Vec<T>> {
    move |input: &mut Input<'a>| {
        let mut items = Vec::new();
        trivia(input)?;
        if input.peek() == Some(close) {
            return Ok(items);
        }
        loop {
            items.push(item(input)?);
            trivia(input)?;
            match input.peek() {
                Some(c) if c == separator => {
                    input.bump();
                    trivia(input)?;
                    if input.peek() == Some(close) {
                        return Ok(items);
                    }
                }
                Some(c) if c == close => return Ok(items),
                _ => return input.error(format!("expected `{separator}` or `{close}`")),
            }
        }
    }
}

fn delimited<'a, T>(
    open: &'static str,
    items: impl Parser<'a, Vec<T>>,
    close: &'static str,
) -> impl Parser<'a, Vec<T>> {
    let open = tag(open);
    let close = tag(close);
    move |input: &mut Input<'a>| {
        open(input)?;
        let values = items(input)?;
        close(input)?;
        Ok(values)
    }
}

pub(crate) fn complete<'a, T>(src: &'a str, parser: impl Parser<'a, T>) -> PResult<T> {
    let mut input = Input::new(src);
    trivia(&mut input)?;
    let value = parser(&mut input)?;
    trivia(&mut input)?;
    match input.peek() {
        None => Ok(value),
        Some(c) => input.error(format!("unexpected `{c}`")),
    }
}

pub fn parse_file(src: &str) -> PResult<EFile> {
    complete(src, file)
}

pub fn parse_notation(src: &str) -> PResult<ENotation> {
    complete(src, notation)
}

fn is_delimiter(c: char) -> bool {
    c.is_whitespace() || "()[]{}\",'`;|\\".contains(c)
}

fn is_atom_char(c: char) -> bool {
    !is_delimiter(c)
}

fn trivia(input: &mut Input) -> PResult<()> {
    loop {
        match (input.peek(), input.peek_second()) {
            (Some(c), _) if c.is_whitespace() => {
                input.bump();
            }
            (Some(';'), _) => {
                input.bump_while(|c| c != '\n');
            }
            (Some('#'), Some(';')) => {
                input.bump();
                input.bump();
                trivia(input)?;
                notation(input)?;
            }
            _ => return Ok(()),
        }
    }
}

pub(crate) fn file(input: &mut Input) -> PResult<EFile> {
    let mut notations = Vec::new();
    loop {
        trivia(input)?;
        if input.peek().is_none() {
            return Ok(EFile { notations });
        }
        notations.push(notation(input)?);
    }
}

pub(crate) fn notation(input: &mut Input) -> PResult<ENotation> {
    let (span, body) = spanned(notation_body)(input)?;
    Ok(ENotation { span, body })
}

fn notation_body(input: &mut Input) -> PResult<ENotationBody> {
    match (input.peek(), input.peek_second()) {
        (Some('(' | '[' | '{'), _) | (Some('#'), Some('(' | '[' | '{')) => {
            map(container, ENotationBody::Container)(input)
        }
        (Some('\'' | '`' | ','), _) => map(quoting, ENotationBody::Quoting)(input),
        (Some('#'), Some('\'' | '`' | ',')) => map(syntaxing, ENotationBody::Syntaxing)(input),
        (Some(c @ (')' | ']' | '}')), _) => input.error(format!("unexpected `{c}`")),
        (None, _) => input.error("unexpected end of input"),
        _ => map(literal, ENotationBody::Literal)(input),
    }
}

pub(crate) fn literal(input: &mut Input) -> PResult<Literal> {
    match (input.peek(), input.peek_second()) {
        (Some('"'), _) => map(string, Literal::String_)(input),
        (Some('|'), _) => map(quoted_identifier, Literal::Identifier)(input),
        (Some('#'), Some('\\')) => map(char_literal, Literal::Char)(input),
        (Some('#'), Some('%')) => atom(input),
        (Some('#'), _) => map(boolean, Literal::Boolean)(input),
        (Some(c), _) if is_atom_char(c) => atom(input),
        (Some(c), _) => input.error(format!("unexpected `{c}`")),
        (None, _) => input.error("unexpected end of input"),
    }
}

pub(crate) fn boolean(input: &mut Input) -> PResult<Boolean> {
    let start = *input;
    tag("#")(input)?;
    let value = match input.bump() {
        Some('t') => true,
        Some('f') => false,
        _ => return start.error("expected `#t` or `#f`"),
    };
    if input.peek().is_some_and(is_atom_char) {
        return start.error("unknown `#` syntax");
    }
    Ok(Boolean { value })
}

pub(crate) fn char_literal(input: &mut Input) -> PResult<Char> {
    tag("#\\")(input)?;
    let start = *input;
    let Some(first) = input.bump() else {
        return input.error("expected a character after `#\\`");
    };
    if !(first.is_alphabetic() && input.peek().is_some_and(char::is_alphabetic)) {
        return Ok(Char { value: first });
    }
    input.bump_while(char::is_alphabetic);
    let value = match &start.src[start.offset..input.offset] {
        "newline" => '\n',
        "return" => '\r',
        "space" => ' ',
        "tab" => '\t',
        name => return start.error(format!("unknown character name `{name}`")),
    };
    Ok(Char { value })
}

pub(crate) fn string(input: &mut Input) -> PResult<String_> {
    tag("\"")(input)?;
    let mut value = String::new();
    loop {
        match input.bump() {
            Some('"') => return Ok(String_ { value }),
            Some('\\') => {
                let escape = *input;
                value.push(match input.bump() {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    Some('0') => '\0',
                    Some(c) => return escape.error(format!("unknown escape `\\{c}`")),
                    None => return input.error("unterminated string"),
                });
            }
            Some(c) => value.push(c),
            None => return input.error("unterminated string"),
        }
    }
}

fn quoted_identifier(input: &mut Input) -> PResult<Identifier> {
    let start = *input;
    tag("|")(input)?;
    input.bump_while(|c| c != '|');
    tag("|")(input)?;
    Ok(Identifier {
        name: start.src[start.offset..input.offset].to_string(),
    })
}

pub(crate) fn identifier(input: &mut Input) -> PResult<Identifier> {
    if input.peek() == Some('|') {
        return quoted_identifier(input);
    }
    let start = *input;
    match atom(input)? {
        Literal::Identifier(identifier) => Ok(identifier),
        _ => start.error("expected identifier, found number"),
    }
}

#[cfg(test)]
pub(crate) fn integer(input: &mut Input) -> PResult<Integer> {
    let start = *input;
    match atom(input)? {
        Literal::Int(integer) => Ok(integer),
        _ => start.error("expected integer"),
    }
}

#[cfg(test)]
pub(crate) fn rational(input: &mut Input) -> PResult<Rational> {
    let start = *input;
    match atom(input)? {
        Literal::Rational(rational) => Ok(rational),
        _ => start.error("expected rational"),
    }
}

#[cfg(test)]
pub(crate) fn float(input: &mut Input) -> PResult<Float> {
    let start = *input;
    match atom(input)? {
        Literal::Float(float) => Ok(float),
        _ => start.error("expected float"),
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
    fn step(self, c: char) -> Self {
        use NumberState::*;
        let digit = c.is_ascii_digit();
        match (self, c) {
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

fn atom(input: &mut Input) -> PResult<Literal> {
    let start = *input;
    let text = input.bump_while(is_atom_char);
    let number = text.chars().fold(NumberState::Start, NumberState::step);
    let digits = || text.replace('_', "");
    let out_of_range = || start.error(format!("number `{text}` is out of range"));
    match number {
        NumberState::Numerator => match digits().parse() {
            Ok(value) => Ok(Literal::Int(Integer { value })),
            Err(_) => out_of_range(),
        },
        NumberState::Denominator => {
            let digits = digits();
            let (p, q) = digits.split_once('/').expect("rational has a slash");
            match (p.parse(), q.parse()) {
                (Ok(p), Ok(q)) => Ok(Literal::Rational(Rational { value: (p, q) })),
                _ => out_of_range(),
            }
        }
        NumberState::Fraction => Ok(Literal::Float(Float {
            value: digits().parse().expect("float syntax accepted by f64"),
        })),
        _ if text.is_empty() => start.error("expected an atom"),
        _ if text.starts_with('.') => {
            start.error(format!("identifier `{text}` cannot start with `.`"))
        }
        _ if text.starts_with('#') && !text.starts_with("#%") => {
            start.error(format!("unknown `#` syntax `{text}`"))
        }
        _ => Ok(Literal::Identifier(Identifier {
            name: text.to_string(),
        })),
    }
}

fn container(input: &mut Input) -> PResult<Container> {
    match (input.peek(), input.peek_second()) {
        (Some('(' | '['), _) => map(list, Container::List)(input),
        (Some('{'), _) => map(object, Container::Object)(input),
        (Some('#'), Some('{')) => map(set, Container::Set)(input),
        _ => map(vector, Container::Vector)(input),
    }
}

pub(crate) fn list(input: &mut Input) -> PResult<List> {
    match input.peek() {
        Some('[') => map(blist, List::BL)(input),
        _ => map(plist, List::PL)(input),
    }
}

pub(crate) fn plist(input: &mut Input) -> PResult<PList> {
    map(delimited("(", many_until(')', notation), ")"), |elems| {
        PList { elems }
    })(input)
}

pub(crate) fn blist(input: &mut Input) -> PResult<BList> {
    map(delimited("[", many_until(']', notation), "]"), |elems| {
        BList { elems }
    })(input)
}

pub(crate) fn vector(input: &mut Input) -> PResult<Vector> {
    match input.peek_second() {
        Some('[') => map(bvector, Vector::BV)(input),
        _ => map(pvector, Vector::PV)(input),
    }
}

fn pvector(input: &mut Input) -> PResult<PVector> {
    map(delimited("#(", many_until(')', notation), ")"), |elems| {
        PVector { elems }
    })(input)
}

fn bvector(input: &mut Input) -> PResult<BVector> {
    map(delimited("#[", many_until(']', notation), "]"), |elems| {
        BVector { elems }
    })(input)
}

pub(crate) fn set(input: &mut Input) -> PResult<Set> {
    map(delimited("#{", many_until('}', notation), "}"), |elems| {
        Set { elems }
    })(input)
}

pub(crate) fn object(input: &mut Input) -> PResult<Object> {
    map(
        delimited("{", separated_until(',', '}', object_pair), "}"),
        |pairs| Object { pairs },
    )(input)
}

pub(crate) fn object_pair(input: &mut Input) -> PResult<ObjectPair> {
    let key = identifier(input)?;
    trivia(input)?;
    let value = prefixed(":", notation)(input)?;
    Ok(ObjectPair { key, value })
}

fn boxed(prefix: &'static str) -> impl for<'a> Fn(&mut Input<'a>) -> PResult<Box<ENotation>> {
    move |input| prefixed(prefix, notation)(input).map(Box::new)
}

fn quoting(input: &mut Input) -> PResult<Quoting> {
    match (input.peek(), input.peek_second()) {
        (Some('\''), _) => map(quote, Quoting::Quote)(input),
        (Some('`'), _) => map(quasiquote, Quoting::QuasiQuote)(input),
        (Some(','), Some('@')) => map(boxed(",@"), |value| {
            Quoting::UnquoteSplicing(UnquoteSplicing { value })
        })(input),
        _ => map(boxed(","), |value| Quoting::Unquote(Unquote { value }))(input),
    }
}

pub(crate) fn quote(input: &mut Input) -> PResult<Quote> {
    map(boxed("'"), |value| Quote { value })(input)
}

pub(crate) fn quasiquote(input: &mut Input) -> PResult<QuasiQuote> {
    map(boxed("`"), |value| QuasiQuote { value })(input)
}

fn syntaxing(input: &mut Input) -> PResult<Syntaxing> {
    match (input.peek_second(), input.rest().chars().nth(2)) {
        (Some('\''), _) => map(syntax, Syntaxing::Syntax)(input),
        (Some('`'), _) => map(quasisyntax, Syntaxing::QuasiSyntax)(input),
        (Some(','), Some('@')) => map(boxed("#,@"), |value| {
            Syntaxing::UnsyntaxSplicing(UnsyntaxSplicing { value })
        })(input),
        _ => map(boxed("#,"), |value| Syntaxing::Unsyntax(Unsyntax { value }))(input),
    }
}

pub(crate) fn syntax(input: &mut Input) -> PResult<Syntax> {
    map(boxed("#'"), |value| Syntax { value })(input)
}

pub(crate) fn quasisyntax(input: &mut Input) -> PResult<QuasiSyntax> {
    map(boxed("#`"), |value| QuasiSyntax { value })(input)
}
