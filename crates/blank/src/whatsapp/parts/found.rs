//! Marks the words that were searched for inside a text, and finds rows by them.

use blank_theme::ActiveTheme;
use gpui::{App, HighlightStyle, SharedString, StyledText};
use std::ops::Range;

/// `text` with every word of `search` in it marked.
pub fn found(text: impl Into<SharedString>, search: &str, cx: &App) -> StyledText {
    let text = text.into();
    let pick = cx.theme().colors.pick;
    let marks = found_ranges(&text, search).into_iter().map(|range| {
        let style = HighlightStyle {
            background_color: Some(pick),
            ..Default::default()
        };
        (range, style)
    });
    let marks: Vec<_> = marks.collect();
    StyledText::new(text).with_highlights(marks)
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
