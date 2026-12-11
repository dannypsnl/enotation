use std::fmt::{Display, Formatter, Result as FormatResult};
use std::io::{self, BufRead};

use crate::events::{Machine, NotationAlgebra, Run};
use crate::line_index::LineIndex;
use crate::parser::{ParseError, SyntaxTree};

#[derive(Debug)]
pub enum StreamError {
    Read(io::Error),
    Parse(ParseError),
}

impl Display for StreamError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        match self {
            StreamError::Read(error) => write!(formatter, "read error: {error}"),
            StreamError::Parse(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for StreamError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StreamError::Read(error) => Some(error),
            StreamError::Parse(error) => Some(error),
        }
    }
}

pub struct ReaderCharacters<Reader> {
    reader: Reader,
}

impl<Reader: BufRead> ReaderCharacters<Reader> {
    pub(crate) fn new(reader: Reader) -> Self {
        Self { reader }
    }

    fn read_byte(&mut self) -> io::Result<Option<u8>> {
        loop {
            let byte = match self.reader.fill_buf() {
                Ok(buffer) => buffer.first().copied(),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if byte.is_some() {
                self.reader.consume(1);
            }
            return Ok(byte);
        }
    }

    fn read_character(&mut self) -> io::Result<Option<char>> {
        let invalid_utf8 =
            || io::Error::new(io::ErrorKind::InvalidData, "stream is not valid UTF-8");
        let Some(first) = self.read_byte()? else {
            return Ok(None);
        };
        let width = match first {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => return Err(invalid_utf8()),
        };
        let mut bytes = [first, 0, 0, 0];
        for byte in bytes.iter_mut().take(width).skip(1) {
            *byte = self.read_byte()?.ok_or_else(invalid_utf8)?;
        }
        std::str::from_utf8(&bytes[..width])
            .ok()
            .and_then(|text| text.chars().next())
            .map(Some)
            .ok_or_else(invalid_utf8)
    }
}

impl<Reader: BufRead> Iterator for ReaderCharacters<Reader> {
    type Item = io::Result<char>;

    fn next(&mut self) -> Option<io::Result<char>> {
        self.read_character().transpose()
    }
}

pub(crate) struct CharactersUntilReadError<Source> {
    source: Source,
    read_error: Option<io::Error>,
}

impl<Source> CharactersUntilReadError<Source> {
    pub(crate) fn new(source: Source) -> Self {
        Self {
            source,
            read_error: None,
        }
    }

    pub(crate) fn stop_reason<T>(
        &mut self,
        parse_error: Option<ParseError>,
    ) -> Option<Result<T, StreamError>> {
        if let Some(read_error) = self.read_error.take() {
            return Some(Err(StreamError::Read(read_error)));
        }
        parse_error.map(|parse_error| Err(StreamError::Parse(parse_error)))
    }
}

impl<Source: Iterator<Item = io::Result<char>>> Iterator for CharactersUntilReadError<Source> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        if self.read_error.is_some() {
            return None;
        }
        match self.source.next()? {
            Ok(character) => Some(character),
            Err(error) => {
                self.read_error = Some(error);
                None
            }
        }
    }
}

pub struct NotationStream<Source, Algebra: NotationAlgebra = SyntaxTree> {
    machine: Machine<CharactersUntilReadError<Source>>,
    run: Run<Algebra::Partial, Algebra::Output>,
    algebra: Algebra,
    finished: bool,
}

impl<Reader: BufRead> NotationStream<ReaderCharacters<Reader>> {
    pub fn new(reader: Reader) -> Self {
        Self::from_characters(ReaderCharacters::new(reader))
    }
}

impl<Source: Iterator<Item = io::Result<char>>> NotationStream<Source> {
    pub fn from_characters(characters: impl IntoIterator<IntoIter = Source>) -> Self {
        Self::from_characters_with_algebra(characters, SyntaxTree)
    }
}

impl<Reader: BufRead, Algebra: NotationAlgebra> NotationStream<ReaderCharacters<Reader>, Algebra> {
    pub fn with_algebra(reader: Reader, algebra: Algebra) -> Self {
        Self::from_characters_with_algebra(ReaderCharacters::new(reader), algebra)
    }
}

impl<Source: Iterator<Item = io::Result<char>>, Algebra: NotationAlgebra>
    NotationStream<Source, Algebra>
{
    pub fn from_characters_with_algebra(
        characters: impl IntoIterator<IntoIter = Source>,
        algebra: Algebra,
    ) -> Self {
        Self {
            machine: Machine::new(CharactersUntilReadError::new(characters.into_iter())),
            run: Run::new(),
            algebra,
            finished: false,
        }
    }

    pub fn line_index(&self) -> &LineIndex {
        self.machine.line_index()
    }

    pub fn algebra(&self) -> &Algebra {
        &self.algebra
    }
}

impl<Source: Iterator<Item = io::Result<char>>, Algebra: NotationAlgebra> Iterator
    for NotationStream<Source, Algebra>
{
    type Item = Result<Algebra::Output, StreamError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let result = self.machine.next_output(&mut self.run, &mut self.algebra);
        if let Ok(Some(output)) = result {
            return Some(Ok(output));
        }
        self.finished = true;
        self.machine.source().stop_reason(result.err())
    }
}
