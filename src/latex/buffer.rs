#[derive(Debug, thiserror::Error)]
pub enum BufferError {
    #[error("invalid text edit")]
    InvalidEdit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextBuffer {
    text: String,
    line_starts: Vec<usize>,
}

impl Default for TextBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextBuffer {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            line_starts: vec![0],
        }
    }

    pub fn from_text(text: &str) -> Self {
        let mut line_starts = vec![0];
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(index + 1);
            }
        }
        Self {
            text: text.to_string(),
            line_starts,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn line(&self, line: usize) -> Option<&str> {
        let start = *self.line_starts.get(line)?;
        let end = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let end = end.saturating_sub(usize::from(
            end > start && self.text.as_bytes()[end - 1] == b'\n',
        ));
        self.text.get(start..end)
    }

    pub fn line_start(&self, line: usize) -> Option<usize> {
        self.line_starts.get(line).copied()
    }

    pub fn line_end(&self, line: usize) -> Option<usize> {
        let start = self.line_start(line)?;
        let next = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        Some(if next > start && self.text.as_bytes()[next - 1] == b'\n' {
            next - 1
        } else {
            next
        })
    }

    pub fn offset(&self, line: usize, byte_column: usize) -> Option<usize> {
        let start = self.line_start(line)?;
        let end = self.line_end(line)?;
        if byte_column > end - start {
            return None;
        }
        Some(start + byte_column)
    }

    pub fn line_and_column(&self, offset: usize) -> Option<(usize, usize)> {
        if offset > self.text.len() || !self.text.is_char_boundary(offset) {
            return None;
        }
        let line = self.line_starts.partition_point(|start| *start <= offset) - 1;
        Some((line, offset - self.line_starts[line]))
    }

    pub fn insert(&mut self, offset: usize, text: &str) -> Result<(), BufferError> {
        if offset > self.text.len()
            || !self.text.is_char_boundary(offset)
            || !text.is_char_boundary(0)
        {
            return Err(BufferError::InvalidEdit);
        }
        self.text.insert_str(offset, text);
        self.rebuild();
        Ok(())
    }

    pub fn remove(&mut self, start: usize, end: usize) -> Result<(), BufferError> {
        if start > end
            || end > self.text.len()
            || !self.text.is_char_boundary(start)
            || !self.text.is_char_boundary(end)
        {
            return Err(BufferError::InvalidEdit);
        }
        self.text.replace_range(start..end, "");
        self.rebuild();
        Ok(())
    }

    fn rebuild(&mut self) {
        self.line_starts.clear();
        self.line_starts.push(0);
        for (index, byte) in self.text.bytes().enumerate() {
            if byte == b'\n' {
                self.line_starts.push(index + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_lines_and_offsets() {
        let buffer = TextBuffer::from_text("abc\n世界\nx");
        assert_eq!(buffer.line_count(), 3);
        assert_eq!(buffer.line(1), Some("世界"));
        assert_eq!(buffer.offset(1, 3), Some(7));
        assert_eq!(buffer.line_and_column(7), Some((1, 3)));
        assert_eq!(buffer.line_end(0), Some(3));
    }

    #[test]
    fn rejects_mid_character_edits() {
        let mut buffer = TextBuffer::from_text("世界");
        assert!(buffer.insert(1, "!").is_err());
        assert!(buffer.remove(0, 1).is_err());
    }

    #[test]
    fn edits_rebuild_line_index() {
        let mut buffer = TextBuffer::from_text("a\nb");
        buffer.insert(1, "x\ny").unwrap();
        assert_eq!(buffer.text(), "ax\ny\nb");
        assert_eq!(buffer.line_count(), 3);
        buffer.remove(1, 4).unwrap();
        assert_eq!(buffer.text(), "a\nb");
        assert_eq!(buffer.line_count(), 2);
    }
}
