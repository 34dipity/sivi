//! Where a value sits in its source, as the front end reads it and every diagnostic reports it.

/// A line and a column of the source, each counted from one.
///
/// The column counts bytes, so a multibyte character advances it by its width.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct LineColumn {
    pub line: usize,
    pub column: usize,
}

impl LineColumn {
    #[must_use]
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// The inputs in diagnostic order.
/// A built-in parent carries the name under which the loader found it.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub enum Source {
    #[default]
    Deck,
    Theme,
    ParentTheme(&'static str),
}

/// A span of one source from `start` to `end`, both inclusive.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Span {
    pub source: Source,
    pub start: LineColumn,
    pub end: LineColumn,
}

impl Span {
    /// A span in the deck.
    #[must_use]
    pub const fn new(start: LineColumn, end: LineColumn) -> Self {
        Self {
            source: Source::Deck,
            start,
            end,
        }
    }

    /// The same coordinates in a given source.
    #[must_use]
    pub const fn in_source(self, source: Source) -> Self {
        Self { source, ..self }
    }

    /// The span of one whole line of `width` bytes; an empty line spans its first column.
    #[must_use]
    pub const fn line(line: usize, width: usize) -> Self {
        let last = if width == 0 { 1 } else { width };
        Self::new(LineColumn::new(line, 1), LineColumn::new(line, last))
    }

    /// The same span counted from `first_line` instead of line one, which maps a slide's own lines to the deck's.
    #[must_use]
    pub const fn from_line(self, first_line: usize) -> Self {
        let offset = first_line.saturating_sub(1);
        Self {
            start: LineColumn::new(self.start.line.saturating_add(offset), self.start.column),
            end: LineColumn::new(self.end.line.saturating_add(offset), self.end.column),
            ..self
        }
    }

    /// The smallest span holding both, if they share a source.
    #[must_use]
    pub fn union(self, other: Self) -> Option<Self> {
        (self.source == other.source).then(|| Self {
            source: self.source,
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        })
    }
}

/// The byte offset just after each LF, CR, or CRLF in deck order.
pub fn line_end_offsets(source: &[u8]) -> impl Iterator<Item = usize> {
    source.iter().enumerate().filter_map(move |(index, &byte)| {
        let next = index.saturating_add(1);
        (byte == b'\n' || (byte == b'\r' && source.get(next) != Some(&b'\n'))).then_some(next)
    })
}

#[cfg(test)]
mod tests {
    use super::{LineColumn, Source, Span};

    #[test]
    fn each_line_ending_yields_one_offset_in_the_original_bytes() {
        let ends = super::line_end_offsets("円\r\r\n\nZ\r".as_bytes());
        assert!(ends.eq([4, 6, 7, 9]));
    }

    #[test]
    fn a_span_moves_down_with_its_slide_and_joins_with_another() {
        let local = Span::new(LineColumn::new(2, 3), LineColumn::new(4, 1));
        let moved = local.from_line(10);
        assert_eq!(moved.start, LineColumn::new(11, 3));
        assert_eq!(moved.end, LineColumn::new(13, 1));
        assert_eq!(local.from_line(1), local);
        assert_eq!(local.from_line(0), local);
        let later = Span::new(LineColumn::new(3, 1), LineColumn::new(9, 2));
        assert_eq!(
            local.union(later),
            Some(Span::new(LineColumn::new(2, 3), LineColumn::new(9, 2)))
        );
        assert_eq!(
            Span::line(5, 0),
            Span::new(LineColumn::new(5, 1), LineColumn::new(5, 1))
        );
        assert_eq!(Span::line(5, 7).end, LineColumn::new(5, 7));
    }

    #[test]
    fn a_union_never_crosses_sources() {
        let deck = Span::line(1, 5);
        let theme = deck.in_source(Source::Theme);
        let parent = deck.in_source(Source::ParentTheme("plain"));
        assert_eq!(deck.union(theme), None);
        assert_eq!(theme.union(parent), None);
        let blank = deck.in_source(Source::ParentTheme("blank"));
        assert_eq!(parent.union(blank), None);
        let moved = parent.from_line(4);
        assert_eq!(moved.source, parent.source);
        let joined = moved.union(parent).unwrap();
        assert_eq!(joined.source, parent.source);
        assert_eq!((joined.start, joined.end), (parent.start, moved.end));
    }
}
