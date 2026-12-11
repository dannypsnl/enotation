use std::io::{self, BufRead};

use crate::line_index::LineIndex;
use crate::parser::{
    Input, ParseResult, atom, boolean, character, describe, expect_text, is_atom_character,
    keyword, object_key, quote_kind, quoted_identifier, skip_until_datum_comment, spanned, string,
    tag_name,
};
use crate::stream::{CharactersUntilReadError, ReaderCharacters, StreamError};
use crate::syntax::{Delimiter, QuoteKind, Scalar, Spanned};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Container {
    List(Delimiter),
    Vector(Delimiter),
    Set,
    Object,
    Quoted(QuoteKind),
    Tagged(Spanned<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Open { container: Container, start: usize },
    Key(Spanned<String>),
    Scalar(Spanned<Scalar>),
    Close { end: usize },
}

pub trait NotationAlgebra {
    type Partial;
    type Output;

    fn open(&mut self, container: Container, start: usize) -> Self::Partial;
    fn key(&mut self, partial: &mut Self::Partial, key: Spanned<String>);
    fn scalar(&mut self, scalar: Spanned<Scalar>) -> Self::Output;
    fn give(&mut self, partial: &mut Self::Partial, child: Self::Output);
    fn close(&mut self, partial: Self::Partial, end: usize) -> Self::Output;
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

enum FrameState {
    Sequence(Sequence),
    Object(ObjectProgress),
    Prefixed,
    DatumComment,
}

struct Frame<Partial> {
    state: FrameState,
    partial: Option<Partial>,
}

enum Step<Output> {
    Begin,
    Resume,
    Completed(Option<Output>),
    Ended,
}

pub(crate) struct Run<Partial, Output> {
    frames: Vec<Frame<Partial>>,
    step: Step<Output>,
}

impl<Partial, Output> Run<Partial, Output> {
    pub(crate) fn new() -> Self {
        Self {
            frames: Vec::new(),
            step: Step::Resume,
        }
    }

    fn ended(&self) -> bool {
        matches!(self.step, Step::Ended)
    }
}

pub(crate) struct Machine<Source> {
    input: Input<Source>,
    open_datum_comments: usize,
    accepting_notations: bool,
}

impl<Source: Iterator<Item = char>> Machine<Source> {
    pub(crate) fn new(source: Source) -> Self {
        Self {
            input: Input::new(source),
            open_datum_comments: 0,
            accepting_notations: true,
        }
    }

    pub(crate) fn line_index(&self) -> &LineIndex {
        self.input.line_index()
    }

    pub(crate) fn source(&mut self) -> &mut Source {
        self.input.source()
    }

    pub(crate) fn error_here<T>(&self, message: impl Into<String>) -> ParseResult<T> {
        self.input.error(message)
    }

    pub(crate) fn next_output<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) -> ParseResult<Option<Algebra::Output>> {
        loop {
            if let Some(output) = self.transition(run, algebra)? {
                return Ok(Some(output));
            }
            if run.ended() {
                return Ok(None);
            }
        }
    }

    pub(crate) fn expect_no_more_notations<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) -> ParseResult<()> {
        self.accepting_notations = false;
        match self.next_output(run, algebra)? {
            None => Ok(()),
            Some(_) => unreachable!("no notation is accepted after the last one"),
        }
    }

    fn recording(&self) -> bool {
        self.open_datum_comments == 0
    }

    fn transition<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) -> ParseResult<Option<Algebra::Output>> {
        match run.step {
            Step::Begin => {
                run.step = Step::Resume;
                self.begin(run, algebra).map(|()| None)
            }
            Step::Resume => self.resume(run, algebra).map(|()| None),
            Step::Completed(_) => {
                let Step::Completed(output) = std::mem::replace(&mut run.step, Step::Resume) else {
                    unreachable!("the step was completed");
                };
                Ok(self.complete(run, algebra, output))
            }
            Step::Ended => Ok(None),
        }
    }

    fn open<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
        state: FrameState,
        container: Container,
        text: &'static str,
    ) -> ParseResult<()> {
        let start = self.input.offset();
        expect_text(text)(&mut self.input)?;
        self.push_frame(run, algebra, state, container, start);
        Ok(())
    }

    fn push_frame<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
        state: FrameState,
        container: Container,
        start: usize,
    ) {
        let partial = self.recording().then(|| algebra.open(container, start));
        run.frames.push(Frame { state, partial });
        run.step = Step::Resume;
    }

    fn open_tagged<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) -> ParseResult<()> {
        let start = self.input.offset();
        expect_text("#^")(&mut self.input)?;
        let tag = spanned(tag_name)(&mut self.input)?;
        self.push_frame(
            run,
            algebra,
            FrameState::Prefixed,
            Container::Tagged(tag),
            start,
        );
        Ok(())
    }

    fn open_sequence<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
        sequence: Sequence,
    ) -> ParseResult<()> {
        self.open(
            run,
            algebra,
            FrameState::Sequence(sequence),
            sequence.container(),
            sequence.open(),
        )
    }

    fn open_quoted<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) -> ParseResult<()> {
        let Some(kind) = quote_kind(&mut self.input) else {
            return self.input.error("expected a quote prefix");
        };
        self.open(
            run,
            algebra,
            FrameState::Prefixed,
            Container::Quoted(kind),
            kind.prefix(),
        )
    }

    fn scalar<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
        parser: impl Fn(&mut Input<Source>) -> ParseResult<Scalar>,
    ) -> ParseResult<()> {
        let scalar = spanned(parser)(&mut self.input)?;
        let output = self.recording().then(|| algebra.scalar(scalar));
        run.step = Step::Completed(output);
        Ok(())
    }

    fn begin<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) -> ParseResult<()> {
        match self.input.peek() {
            Some('(') => self.open_sequence(run, algebra, Sequence::List(Delimiter::Parenthesis)),
            Some('[') => self.open_sequence(run, algebra, Sequence::List(Delimiter::Bracket)),
            Some('{') => self.open(
                run,
                algebra,
                FrameState::Object(ObjectProgress::ExpectingKey),
                Container::Object,
                "{",
            ),
            Some('\'' | '`' | ',') => self.open_quoted(run, algebra),
            Some('"') => self.scalar(run, algebra, string),
            Some('|') => self.scalar(run, algebra, |input| {
                quoted_identifier(input).map(Scalar::Identifier)
            }),
            Some('#') => match self.input.peek_nth(1) {
                Some('(') => {
                    self.open_sequence(run, algebra, Sequence::Vector(Delimiter::Parenthesis))
                }
                Some('[') => self.open_sequence(run, algebra, Sequence::Vector(Delimiter::Bracket)),
                Some('{') => self.open_sequence(run, algebra, Sequence::Set),
                Some('\'' | '`' | ',') => self.open_quoted(run, algebra),
                Some('\\') => self.scalar(run, algebra, character),
                Some('%') => self.scalar(run, algebra, atom),
                Some('^') => self.open_tagged(run, algebra),
                Some(':') => self.scalar(run, algebra, keyword),
                _ => self.scalar(run, algebra, boolean),
            },
            Some(start) if is_atom_character(start) => self.scalar(run, algebra, atom),
            Some(unexpected) => self.input.error(format!("unexpected `{unexpected}`")),
            None => self.input.error("unexpected end of input"),
        }
    }

    fn close_after_peeked_closer<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) {
        self.input.advance();
        let frame = run.frames.pop().expect("a frame is open");
        let end = self.input.offset();
        run.step = Step::Completed(frame.partial.map(|partial| algebra.close(partial, end)));
    }

    fn resume<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
    ) -> ParseResult<()> {
        if skip_until_datum_comment(&mut self.input) {
            run.frames.push(Frame {
                state: FrameState::DatumComment,
                partial: None,
            });
            self.open_datum_comments += 1;
            return Ok(());
        }
        let Some(frame) = run.frames.last_mut() else {
            match self.input.peek() {
                None => run.step = Step::Ended,
                Some(_) if self.accepting_notations => run.step = Step::Begin,
                Some(unexpected) => return self.input.error(format!("unexpected `{unexpected}`")),
            }
            return Ok(());
        };
        match &mut frame.state {
            FrameState::Sequence(sequence) => {
                let close = sequence.close();
                match self.input.peek() {
                    Some(next) if next == close => {
                        self.close_after_peeked_closer(run, algebra);
                        Ok(())
                    }
                    None => self
                        .input
                        .error(format!("expected `{close}` before end of input")),
                    Some(_) => {
                        run.step = Step::Begin;
                        Ok(())
                    }
                }
            }
            FrameState::Object(progress) => match progress {
                ObjectProgress::ExpectingKey => {
                    if self.input.peek() == Some('}') {
                        self.close_after_peeked_closer(run, algebra);
                        return Ok(());
                    }
                    let Spanned {
                        mut span,
                        value: (key, separated),
                    } = spanned(object_key)(&mut self.input)?;
                    if separated {
                        span.end -= ':'.len_utf8();
                    }
                    let key = Spanned { span, value: key };
                    *progress = if separated {
                        ObjectProgress::AfterColon(key)
                    } else {
                        ObjectProgress::AfterKey(key)
                    };
                    Ok(())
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
                    Ok(())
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
                    if let Some(partial) = &mut frame.partial {
                        algebra.key(partial, key);
                    }
                    run.step = Step::Begin;
                    Ok(())
                }
                ObjectProgress::AwaitingValue => {
                    unreachable!("an object awaiting its value is never resumed")
                }
                ObjectProgress::AfterEntry => match self.input.peek() {
                    Some(',') => {
                        self.input.advance();
                        *progress = ObjectProgress::ExpectingKey;
                        Ok(())
                    }
                    Some('}') => {
                        self.close_after_peeked_closer(run, algebra);
                        Ok(())
                    }
                    _ => self.input.error("expected `,` or `}`"),
                },
            },
            FrameState::Prefixed | FrameState::DatumComment => {
                run.step = Step::Begin;
                Ok(())
            }
        }
    }

    fn complete<Algebra: NotationAlgebra>(
        &mut self,
        run: &mut Run<Algebra::Partial, Algebra::Output>,
        algebra: &mut Algebra,
        output: Option<Algebra::Output>,
    ) -> Option<Algebra::Output> {
        let Some(frame) = run.frames.last_mut() else {
            return output;
        };
        match &mut frame.state {
            FrameState::Sequence(_) => {
                if let (Some(partial), Some(child)) = (&mut frame.partial, output) {
                    algebra.give(partial, child);
                }
            }
            FrameState::Object(progress) => {
                let ObjectProgress::AwaitingValue =
                    std::mem::replace(progress, ObjectProgress::AfterEntry)
                else {
                    unreachable!("an object completes a notation only as a value");
                };
                if let (Some(partial), Some(child)) = (&mut frame.partial, output) {
                    algebra.give(partial, child);
                }
            }
            FrameState::Prefixed => {
                let frame = run.frames.pop().expect("the prefix frame is open");
                let end = self.input.offset();
                run.step = Step::Completed(frame.partial.map(|mut partial| {
                    if let Some(child) = output {
                        algebra.give(&mut partial, child);
                    }
                    algebra.close(partial, end)
                }));
            }
            FrameState::DatumComment => {
                run.frames.pop();
                self.open_datum_comments -= 1;
            }
        }
        None
    }
}

struct EventRecorder {
    event: Option<Event>,
}

impl NotationAlgebra for EventRecorder {
    type Partial = ();
    type Output = ();

    fn open(&mut self, container: Container, start: usize) {
        self.event = Some(Event::Open { container, start });
    }

    fn key(&mut self, _partial: &mut (), key: Spanned<String>) {
        self.event = Some(Event::Key(key));
    }

    fn scalar(&mut self, scalar: Spanned<Scalar>) {
        self.event = Some(Event::Scalar(scalar));
    }

    fn give(&mut self, _partial: &mut (), _child: ()) {}

    fn close(&mut self, _partial: (), end: usize) {
        self.event = Some(Event::Close { end });
    }
}

pub struct NotationEvents<Source> {
    machine: Machine<CharactersUntilReadError<Source>>,
    run: Run<(), ()>,
    recorder: EventRecorder,
    finished: bool,
}

impl<Reader: BufRead> NotationEvents<ReaderCharacters<Reader>> {
    pub fn new(reader: Reader) -> Self {
        Self::from_characters(ReaderCharacters::new(reader))
    }
}

impl<Source: Iterator<Item = io::Result<char>>> NotationEvents<Source> {
    pub fn from_characters(characters: impl IntoIterator<IntoIter = Source>) -> Self {
        Self {
            machine: Machine::new(CharactersUntilReadError::new(characters.into_iter())),
            run: Run::new(),
            recorder: EventRecorder { event: None },
            finished: false,
        }
    }

    pub fn line_index(&self) -> &LineIndex {
        self.machine.line_index()
    }

    fn next_parsed_event(&mut self) -> ParseResult<Option<Event>> {
        loop {
            self.machine.transition(&mut self.run, &mut self.recorder)?;
            if let Some(event) = self.recorder.event.take() {
                return Ok(Some(event));
            }
            if self.run.ended() {
                return Ok(None);
            }
        }
    }
}

impl<Source: Iterator<Item = io::Result<char>>> Iterator for NotationEvents<Source> {
    type Item = Result<Event, StreamError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let result = self.next_parsed_event();
        if let Ok(Some(event)) = result {
            return Some(Ok(event));
        }
        self.finished = true;
        self.machine.source().stop_reason(result.err())
    }
}
