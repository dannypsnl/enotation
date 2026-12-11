use crate::line_index::LineIndex;
use crate::parser::{
    Input, ParseResult, atom, boolean, character, describe, expect_text, is_atom_character,
    object_key, quote_kind, quoted_identifier, skip_until_datum_comment, spanned, string,
};
use crate::syntax::{Delimiter, QuoteKind, Scalar, Spanned};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    List(Delimiter),
    Vector(Delimiter),
    Set,
    Object,
    Quoted(QuoteKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Open { container: Container, start: usize },
    Key(Spanned<String>),
    Scalar(Spanned<Scalar>),
    Close { end: usize },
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

    fn container(self) -> Container {
        match self {
            Sequence::List(delimiter) => Container::List(delimiter),
            Sequence::Vector(delimiter) => Container::Vector(delimiter),
            Sequence::Set => Container::Set,
        }
    }
}

enum ObjectProgress {
    ExpectingKey,
    AfterKey(Spanned<String>),
    AfterColon(Spanned<String>),
    AwaitingValue,
    AfterEntry,
}

enum Frame {
    Sequence(Sequence),
    Object(ObjectProgress),
    Quoted,
    DatumComment,
}

enum Step {
    Begin,
    Resume,
    Completed,
    Ended,
}

pub struct NotationEvents<Source> {
    input: Input<Source>,
    frames: Vec<Frame>,
    step: Step,
    open_datum_comments: usize,
    accepting_notations: bool,
    finished: bool,
}

impl<Source: Iterator<Item = char>> NotationEvents<Source> {
    pub fn new(characters: impl IntoIterator<IntoIter = Source>) -> Self {
        Self {
            input: Input::new(characters.into_iter()),
            frames: Vec::new(),
            step: Step::Resume,
            open_datum_comments: 0,
            accepting_notations: true,
            finished: false,
        }
    }

    pub fn line_index(&self) -> &LineIndex {
        self.input.line_index()
    }

    pub(crate) fn source(&mut self) -> &mut Source {
        self.input.source()
    }

    pub(crate) fn error_here<T>(&self, message: impl Into<String>) -> ParseResult<T> {
        self.input.error(message)
    }

    pub(crate) fn expect_no_more_notations(&mut self) -> ParseResult<()> {
        self.accepting_notations = false;
        match self.next_event()? {
            None => Ok(()),
            Some(event) => unreachable!("no event follows the last notation, got {event:?}"),
        }
    }

    pub fn next_event(&mut self) -> ParseResult<Option<Event>> {
        loop {
            let event = match self.step {
                Step::Begin => self.begin()?,
                Step::Resume => self.resume()?,
                Step::Completed => self.complete(),
                Step::Ended => return Ok(None),
            };
            if let Some(event) = event
                && self.open_datum_comments == 0
            {
                return Ok(Some(event));
            }
        }
    }

    fn open(
        &mut self,
        frame: Frame,
        container: Container,
        text: &'static str,
    ) -> ParseResult<Option<Event>> {
        let start = self.input.offset();
        expect_text(text)(&mut self.input)?;
        self.frames.push(frame);
        self.step = Step::Resume;
        Ok(Some(Event::Open { container, start }))
    }

    fn open_sequence(&mut self, sequence: Sequence) -> ParseResult<Option<Event>> {
        self.open(
            Frame::Sequence(sequence),
            sequence.container(),
            sequence.open(),
        )
    }

    fn open_quoted(&mut self) -> ParseResult<Option<Event>> {
        let Some(kind) = quote_kind(&mut self.input) else {
            return self.input.error("expected a quote prefix");
        };
        self.open(Frame::Quoted, Container::Quoted(kind), kind.prefix())
    }

    fn scalar(
        &mut self,
        parser: impl Fn(&mut Input<Source>) -> ParseResult<Scalar>,
    ) -> ParseResult<Option<Event>> {
        let scalar = spanned(parser)(&mut self.input)?;
        self.step = Step::Completed;
        Ok(Some(Event::Scalar(scalar)))
    }

    fn begin(&mut self) -> ParseResult<Option<Event>> {
        match self.input.peek() {
            Some('(') => self.open_sequence(Sequence::List(Delimiter::Parenthesis)),
            Some('[') => self.open_sequence(Sequence::List(Delimiter::Bracket)),
            Some('{') => self.open(
                Frame::Object(ObjectProgress::ExpectingKey),
                Container::Object,
                "{",
            ),
            Some('\'' | '`' | ',') => self.open_quoted(),
            Some('"') => self.scalar(string),
            Some('|') => self.scalar(|input| quoted_identifier(input).map(Scalar::Identifier)),
            Some('#') => match self.input.peek_nth(1) {
                Some('(') => self.open_sequence(Sequence::Vector(Delimiter::Parenthesis)),
                Some('[') => self.open_sequence(Sequence::Vector(Delimiter::Bracket)),
                Some('{') => self.open_sequence(Sequence::Set),
                Some('\'' | '`' | ',') => self.open_quoted(),
                Some('\\') => self.scalar(character),
                Some('%') => self.scalar(atom),
                _ => self.scalar(boolean),
            },
            Some(start) if is_atom_character(start) => self.scalar(atom),
            Some(unexpected) => self.input.error(format!("unexpected `{unexpected}`")),
            None => self.input.error("unexpected end of input"),
        }
    }

    fn close(&mut self, text: &'static str) -> ParseResult<Option<Event>> {
        expect_text(text)(&mut self.input)?;
        self.frames.pop();
        self.step = Step::Completed;
        Ok(Some(Event::Close {
            end: self.input.offset(),
        }))
    }

    fn resume(&mut self) -> ParseResult<Option<Event>> {
        if skip_until_datum_comment(&mut self.input) {
            self.frames.push(Frame::DatumComment);
            self.open_datum_comments += 1;
            return Ok(None);
        }
        let Some(frame) = self.frames.last_mut() else {
            match self.input.peek() {
                None => self.step = Step::Ended,
                Some(_) if self.accepting_notations => self.step = Step::Begin,
                Some(unexpected) => return self.input.error(format!("unexpected `{unexpected}`")),
            }
            return Ok(None);
        };
        match frame {
            Frame::Sequence(sequence) => {
                let close = sequence.close();
                match self.input.peek() {
                    Some(next) if next == close => {
                        self.input.advance();
                        self.frames.pop();
                        self.step = Step::Completed;
                        Ok(Some(Event::Close {
                            end: self.input.offset(),
                        }))
                    }
                    None => self
                        .input
                        .error(format!("expected `{close}` before end of input")),
                    Some(_) => {
                        self.step = Step::Begin;
                        Ok(None)
                    }
                }
            }
            Frame::Object(progress) => match progress {
                ObjectProgress::ExpectingKey => {
                    if self.input.peek() == Some('}') {
                        return self.close("}");
                    }
                    *progress = ObjectProgress::AfterKey(spanned(object_key)(&mut self.input)?);
                    Ok(None)
                }
                ObjectProgress::AfterKey(key) => {
                    let found = self.input.peek();
                    if found != Some(':') {
                        return self.input.error(format!(
                            "expected `:` after object key `{}`, found {}",
                            key.value,
                            describe(found)
                        ));
                    }
                    self.input.advance();
                    let ObjectProgress::AfterKey(key) =
                        std::mem::replace(progress, ObjectProgress::AwaitingValue)
                    else {
                        unreachable!("progress is after a key");
                    };
                    *progress = ObjectProgress::AfterColon(key);
                    Ok(None)
                }
                ObjectProgress::AfterColon(key) => {
                    if let found @ (None | Some('}')) = self.input.peek() {
                        return self.input.error(format!(
                            "expected a value for object key `{}`, found {}",
                            key.value,
                            describe(found)
                        ));
                    }
                    let ObjectProgress::AfterColon(key) =
                        std::mem::replace(progress, ObjectProgress::AwaitingValue)
                    else {
                        unreachable!("progress is after a colon");
                    };
                    self.step = Step::Begin;
                    Ok(Some(Event::Key(key)))
                }
                ObjectProgress::AwaitingValue => {
                    unreachable!("an object awaiting its value is never resumed")
                }
                ObjectProgress::AfterEntry => match self.input.peek() {
                    Some(',') => {
                        self.input.advance();
                        *progress = ObjectProgress::ExpectingKey;
                        Ok(None)
                    }
                    Some('}') => self.close("}"),
                    _ => self.input.error("expected `,` or `}`"),
                },
            },
            Frame::Quoted | Frame::DatumComment => {
                self.step = Step::Begin;
                Ok(None)
            }
        }
    }

    fn complete(&mut self) -> Option<Event> {
        self.step = Step::Resume;
        match self.frames.last_mut()? {
            Frame::Sequence(_) => None,
            Frame::Object(progress) => {
                let ObjectProgress::AwaitingValue =
                    std::mem::replace(progress, ObjectProgress::AfterEntry)
                else {
                    unreachable!("an object completes a notation only as a value");
                };
                None
            }
            Frame::Quoted => {
                self.frames.pop();
                self.step = Step::Completed;
                Some(Event::Close {
                    end: self.input.offset(),
                })
            }
            Frame::DatumComment => {
                self.frames.pop();
                self.open_datum_comments -= 1;
                None
            }
        }
    }
}

impl<Source: Iterator<Item = char>> Iterator for NotationEvents<Source> {
    type Item = ParseResult<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let result = self.next_event().transpose();
        if !matches!(result, Some(Ok(_))) {
            self.finished = true;
        }
        result
    }
}
