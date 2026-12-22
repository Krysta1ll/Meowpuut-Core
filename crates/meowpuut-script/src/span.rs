//! Source positions.
//!
//! Every span is a byte range into the **original input** handed to the public
//! API, never into an extracted or normalised copy, so a diagnostic can always
//! be shown against the text the user pasted.

/// A half-open byte range `start..end` into the original input.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    /// A span from two byte offsets. Offsets beyond `u32::MAX` saturate (the
    /// source limit is 64 KiB, so this only matters for hostile input), and a
    /// reversed pair is put in order.
    pub fn new(start: usize, end: usize) -> Span {
        let a = u32::try_from(start).unwrap_or(u32::MAX);
        let b = u32::try_from(end).unwrap_or(u32::MAX);
        Span { start: a.min(b), end: a.max(b) }
    }

    /// The empty span at one offset.
    pub fn at(offset: usize) -> Span {
        Span::new(offset, offset)
    }

    pub fn len(self) -> usize {
        self.end.saturating_sub(self.start) as usize
    }

    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }

    /// The smallest span that covers both.
    pub fn join(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }

    /// The text the span covers, or `""` when it is out of range or does not
    /// fall on character boundaries.
    pub fn slice(self, source: &str) -> &str {
        source.get(self.start as usize..self.end as usize).unwrap_or("")
    }
}

/// A value with the span it was read from.
#[derive(Clone, Debug, PartialEq)]
pub struct Spanned<T> {
    pub node: T,
    pub span: Span,
}

impl<T> Spanned<T> {
    pub fn new(node: T, span: Span) -> Spanned<T> {
        Spanned { node, span }
    }
}

/// A 1-based line and column. `col` counts Unicode scalar values, which is
/// what the caret line of a diagnostic needs (LANGUAGE.md §12.1); `col16`
/// counts UTF-16 code units, what JavaScript editors index by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LineCol {
    pub line: u32,
    pub col: u32,
    pub col16: u32,
}

/// Byte offsets of the line starts of one source text.
#[derive(Clone, Debug)]
pub struct LineIndex {
    starts: Vec<u32>,
    len: u32,
}

impl LineIndex {
    pub fn new(source: &str) -> LineIndex {
        let mut starts = vec![0u32];
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                starts.push(u32::try_from(i + 1).unwrap_or(u32::MAX));
            }
        }
        LineIndex { starts, len: u32::try_from(source.len()).unwrap_or(u32::MAX) }
    }

    pub fn line_count(&self) -> u32 {
        u32::try_from(self.starts.len()).unwrap_or(u32::MAX)
    }

    /// The line and column of a byte offset. An offset past the end reports the
    /// end of the text.
    pub fn line_col(&self, source: &str, offset: u32) -> LineCol {
        let offset = offset.min(self.len);
        let idx = self.starts.partition_point(|&s| s <= offset).saturating_sub(1);
        let start = self.starts.get(idx).copied().unwrap_or(0);
        let before = source.get(start as usize..offset as usize).unwrap_or("");
        let (col, col16) = before.chars().fold((0usize, 0usize), |(c, u), ch| (c + 1, u + ch.len_utf16()));
        LineCol {
            line: u32::try_from(idx + 1).unwrap_or(u32::MAX),
            col: u32::try_from(col + 1).unwrap_or(u32::MAX),
            col16: u32::try_from(col16 + 1).unwrap_or(u32::MAX),
        }
    }

    /// The span of a 1-based line, without its line ending. `None` when there
    /// is no such line.
    pub fn line_span(&self, source: &str, line: u32) -> Option<Span> {
        let idx = (line as usize).checked_sub(1)?;
        let start = *self.starts.get(idx)?;
        let end = self.starts.get(idx + 1).copied().unwrap_or(self.len);
        let text = source.get(start as usize..end as usize)?;
        let trimmed = text.trim_end_matches(['\n', '\r']);
        Some(Span::new(start as usize, start as usize + trimmed.len()))
    }
}
