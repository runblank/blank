//! Marks the words that were searched for inside a text, and finds rows by them.

use std::{ops::Range, panic::Location};

use blank_theme::ActiveTheme;
use gpui::{
    App, BorderStyle, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    LayoutId, Pixels, SharedString, StyledText, Window, point, px, quad, size,
};

/// `text` with every word of `search` in it marked.
pub fn found(text: impl Into<SharedString>, search: &str, cx: &App) -> Found {
    let text = text.into();
    let colors = cx.theme().colors;
    Found {
        marks: found_ranges(&text, search),
        text: StyledText::new(text),
        fill: colors.pick,
        line: colors.pick_line,
    }
}

/// A text with a small box behind each word that was found.
pub struct Found {
    text: StyledText,
    marks: Vec<Range<usize>>,
    fill: Hsla,
    line: Hsla,
}

impl Found {
    /// The box behind the word at `mark`, or `None` when the text was cut off before it.
    fn mark(&self, mark: &Range<usize>) -> Option<Bounds<Pixels>> {
        let layout = self.text.layout();
        let line = layout.line_layout_for_index(mark.start)?;
        let from = layout.position_for_index(mark.start)?;
        let to = layout.position_for_index(mark.end);
        let to = to.or_else(|| layout.position_for_index(line.len()))?;
        let high = line.ascent().round() + line.descent().round();
        let top = (layout.line_height() - high) / 2.0;
        let wide = to.x - from.x;
        let word = Bounds::new(from + point(px(0.0), top), size(wide, high));
        (wide > px(0.0)).then(|| word.dilate(px(1.0)))
    }
}

impl Element for Found {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspected: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.text.request_layout(id, inspected, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspected: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text.prepaint(id, inspected, bounds, state, window, cx);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspected: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        painted: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        for mark in self.marks.iter().filter_map(|mark| self.mark(mark)) {
            let (fill, line) = (self.fill, self.line);
            window.paint_quad(quad(mark, px(3.0), fill, px(1.0), line, BorderStyle::Solid));
        }
        self.text
            .paint(id, inspected, bounds, state, painted, window, cx);
    }
}

/// Where the words of `search` stand in `text`. Capitals don't matter, an underscore in
/// `search` parts words as a blank does, and a word of one letter is not marked.
fn found_ranges(text: &str, search: &str) -> Vec<Range<usize>> {
    let search = search.to_lowercase().replace('_', " ");
    let words: Vec<&str> = search
        .split_whitespace()
        .filter(|word| word.chars().count() > 1)
        .collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let rest = &text[from..];
        let end = words
            .iter()
            .filter_map(|word| starts_with(rest, word))
            .max();
        match end {
            Some(length) => {
                ranges.push(from..from + length);
                from += length;
            }
            None => from += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    ranges
}

/// How many bytes of `text` the lower-case `word` takes at its start, whatever the capitals.
fn starts_with(text: &str, word: &str) -> Option<usize> {
    let mut wanted = word.chars();
    let mut next = wanted.next();
    for (at, letter) in text.char_indices() {
        if next.is_none() {
            return Some(at);
        }
        for lower in letter.to_lowercase() {
            if next != Some(lower) {
                return None;
            }
            next = wanted.next();
        }
    }
    next.is_none().then_some(text.len())
}

#[cfg(test)]
mod tests {
    use super::found_ranges;

    #[test]
    fn words_are_found_whatever_their_capitals() {
        assert_eq!(found_ranges("new_year_offer", "year_offer"), [4..8, 9..14]);
        assert_eq!(found_ranges("New Year, new pots", "ne"), [0..2, 10..12]);
        assert_eq!(found_ranges("बिल तैयार है", "तैयार").len(), 1);
        assert!(found_ranges("a cat", "a").is_empty());
        assert!(found_ranges("", "offer").is_empty());
    }
}
