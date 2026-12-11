#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnUnit {
    Utf8Byte,
    Utf16CodeUnit,
    UnicodeScalar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourcePosition {
    pub line_index: usize,
    pub column_index: usize,
}

impl SourcePosition {
    pub fn line_number(&self) -> usize {
        self.line_index + 1
    }

    pub fn column_number(&self) -> usize {
        self.column_index + 1
    }
}

#[derive(Debug, Clone, Copy)]
struct NonAsciiCharacter {
    offset: usize,
    utf8_length: usize,
    utf16_length: usize,
}

#[derive(Debug, Clone)]
pub struct LineIndex {
    line_starts: Vec<usize>,
    non_ascii_characters: Vec<NonAsciiCharacter>,
    previous_was_carriage_return: bool,
}

impl Default for LineIndex {
    fn default() -> Self {
        Self {
            line_starts: vec![0],
            non_ascii_characters: Vec::new(),
            previous_was_carriage_return: false,
        }
    }
}

impl LineIndex {
    pub fn new(source: &str) -> Self {
        let mut index = Self::default();
        for (offset, character) in source.char_indices() {
            index.record(offset, character);
        }
        index
    }

    #[inline]
    pub(crate) fn record(&mut self, offset: usize, character: char) {
        let next_offset = offset + character.len_utf8();
        match character {
            '\n' if self.previous_was_carriage_return => {
                *self.line_starts.last_mut().expect("first line start") = next_offset;
            }
            '\n' | '\r' => self.line_starts.push(next_offset),
            _ => {}
        }
        self.previous_was_carriage_return = character == '\r';
        if !character.is_ascii() {
            self.non_ascii_characters.push(NonAsciiCharacter {
                offset,
                utf8_length: character.len_utf8(),
                utf16_length: character.len_utf16(),
            });
        }
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn position(&self, offset: usize, unit: ColumnUnit) -> SourcePosition {
        let line_index = self.line_starts.partition_point(|&start| start <= offset) - 1;
        let line_start = self.line_starts[line_index];
        let bytes = offset - line_start;
        let first = self
            .non_ascii_characters
            .partition_point(|character| character.offset < line_start);
        let last = self
            .non_ascii_characters
            .partition_point(|character| character.offset < offset);
        let non_ascii = &self.non_ascii_characters[first..last];
        let column_index = match unit {
            ColumnUnit::Utf8Byte => bytes,
            ColumnUnit::Utf16CodeUnit => {
                bytes
                    - non_ascii
                        .iter()
                        .map(|character| character.utf8_length - character.utf16_length)
                        .sum::<usize>()
            }
            ColumnUnit::UnicodeScalar => {
                bytes
                    - non_ascii
                        .iter()
                        .map(|character| character.utf8_length - 1)
                        .sum::<usize>()
            }
        };
        SourcePosition {
            line_index,
            column_index,
        }
    }
}
