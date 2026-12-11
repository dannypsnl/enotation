use std::fmt::{Display, Formatter, Result as FormatResult};
use std::io::{self, BufRead};

use crate::line_index::LineIndex;
use crate::parser::{Input, ParseError, notation, skip_trivia};
use crate::syntax::{ENotation, Spanned};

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

struct CharactersUntilReadError<Source> {
    source: Source,
    read_error: Option<io::Error>,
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

pub struct NotationStream<Source> {
    input: Input<CharactersUntilReadError<Source>>,
    finished: bool,
}

impl<Reader: BufRead> NotationStream<ReaderCharacters<Reader>> {
    pub fn new(reader: Reader) -> Self {
        Self::from_characters(ReaderCharacters { reader })
    }
}

impl<Source: Iterator<Item = io::Result<char>>> NotationStream<Source> {
    pub fn from_characters(characters: impl IntoIterator<IntoIter = Source>) -> Self {
        Self {
            input: Input::new(CharactersUntilReadError {
                source: characters.into_iter(),
                read_error: None,
            }),
            finished: false,
        }
    }

    pub fn line_index(&self) -> &LineIndex {
        self.input.line_index()
    }

    fn next_notation(&mut self) -> Result<Option<Spanned<ENotation>>, ParseError> {
        skip_trivia(&mut self.input)?;
        if self.input.peek().is_none() {
            return Ok(None);
        }
        notation(&mut self.input).map(Some)
    }
}

impl<Source: Iterator<Item = io::Result<char>>> Iterator for NotationStream<Source> {
    type Item = Result<Spanned<ENotation>, StreamError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let result = self.next_notation();
        if let Ok(Some(notation)) = result {
            return Some(Ok(notation));
        }
        self.finished = true;
        if let Some(read_error) = self.input.source().read_error.take() {
            return Some(Err(StreamError::Read(read_error)));
        }
        match result {
            Ok(_) => None,
            Err(parse_error) => Some(Err(StreamError::Parse(parse_error))),
        }
    }
}
