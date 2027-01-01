use std::ops::Range;

use gpui::{FontStyle, FontWeight, HighlightStyle, Hsla, SharedString, StyledText, px};

/// The letters that are all equally wide, for words between ```.
#[cfg(target_os = "macos")]
const CODE_FONT: &str = "Menlo";
#[cfg(target_os = "windows")]
const CODE_FONT: &str = "Consolas";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const CODE_FONT: &str = "DejaVu Sans Mono";

/// How a stretch of a message looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub crossed_out: bool,
    pub code: bool,
    pub link: bool,
}

/// The words of a message as WhatsApp shows them: *bold*, _italic_, ~crossed out~ and
/// ```code``` without the characters that ask for it, and where links stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Formatted {
    text: String,
    looks: Vec<(Range<usize>, Look)>,
}

impl Formatted {
    /// Reads the words of a message.
    pub fn new(text: &str) -> Self {
        let mut read = Self::default();
        let mut rest = text;
        while let Some((before, code, after)) = code_block(rest) {
            read.push_marked(before, Look::default());
            read.push(
                code,
                Look {
                    code: true,
                    ..Look::default()
                },
            );
            rest = after;
        }
        read.push_marked(rest, Look::default());
        read
    }

    /// The words without any marks.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The words ready to draw, with bold words in `bold` and links in `link`.
    pub fn styled(&self, bold: FontWeight, link: Hsla) -> StyledText {
        let highlights = self.looks.iter().map(|(range, look)| {
            let style = HighlightStyle {
                font_weight: look.bold.then_some(bold),
                font_style: look.italic.then_some(FontStyle::Italic),
                color: look.link.then_some(link),
                strikethrough: look.crossed_out.then(|| gpui::StrikethroughStyle {
                    thickness: px(1.0),
                    color: None,
                }),
                ..HighlightStyle::default()
            };
            (range.clone(), style)
        });
        let code = self
            .looks
            .iter()
            .filter(|(_, look)| look.code)
            .map(|(range, _)| (range.clone(), SharedString::from(CODE_FONT)));
        StyledText::new(self.text.clone())
            .with_highlights(highlights)
            .with_font_family_overrides(code)
    }

    fn push(&mut self, text: &str, look: Look) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        match self.looks.last_mut() {
            Some((range, last)) if *last == look => range.end = self.text.len(),
            _ => self.looks.push((start..self.text.len(), look)),
        }
    }

    /// Adds `text`, which already has `look`, and reads the marks in it.
    fn push_marked(&mut self, text: &str, look: Look) {
        let mut plain = 0;
        let mut at = 0;
        while let Some(mark) = text[at..].chars().next() {
            let end = at + mark.len_utf8();
            let inside = match mark {
                '*' if !look.bold => Look { bold: true, ..look },
                '_' if !look.italic && may_open(&text[..at]) => Look {
                    italic: true,
                    ..look
                },
                '~' if !look.crossed_out => Look {
                    crossed_out: true,
                    ..look
                },
                _ => {
                    at = end;
                    continue;
                }
            };
            let Some(length) = closes(&text[end..], mark) else {
                at = end;
                continue;
            };
            self.push(&text[plain..at], look);
            self.push_marked(&text[end..end + length], inside);
            at = end + length + mark.len_utf8();
            plain = at;
        }
        self.push(&text[plain..], look);
    }
}

/// Whether a `_` after `before` starts italic words, and isn't just a part of a name.
fn may_open(before: &str) -> bool {
    before
        .chars()
        .next_back()
        .is_none_or(|last| last.is_whitespace() || matches!(last, '*' | '~'))
}

/// How many bytes lie before the `mark` that closes: on the same line, with words right after
/// the first mark and right before the last.
fn closes(text: &str, mark: char) -> Option<usize> {
    let at = text.find([mark, '\n'])?;
    let words = &text[..at];
    (text[at..].starts_with(mark) && !words.is_empty() && words.trim() == words).then_some(at)
}

/// The first words between ``` and what stands before and after them.
fn code_block(text: &str) -> Option<(&str, &str, &str)> {
    let (before, rest) = text.split_once("```")?;
    let (code, after) = rest.split_once("```")?;
    (!code.is_empty() && !code.contains('`')).then_some((before, code, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words with every look written around them in brackets.
    fn read(formatted: Formatted) -> String {
        let mut out = String::new();
        for (range, look) in &formatted.looks {
            let mut name = String::new();
            for (on, letter) in [
                (look.bold, 'b'),
                (look.italic, 'i'),
                (look.crossed_out, 's'),
                (look.code, 'c'),
                (look.link, 'a'),
            ] {
                if on {
                    name.push(letter);
                }
            }
            match name.is_empty() {
                true => out.push_str(&formatted.text[range.clone()]),
                false => out.push_str(&format!("<{name}:{}>", &formatted.text[range.clone()])),
            }
        }
        out
    }

    #[test]
    fn marks_become_looks() {
        for (text, shown) in [
            ("Get *10% off* now", "Get <b:10% off> now"),
            ("_soft_ and ~gone~", "<i:soft> and <s:gone>"),
            ("*_both_*", "<bi:both>"),
            ("new_year_offer", "new_year_offer"),
            ("2 * 3 * 4", "2 * 3 * 4"),
            ("** and *a\nb*", "** and *a\nb*"),
            ("```*as it is*\n2``` *x*", "<c:*as it is*\n2> <b:x>"),
            ("für *ü*", "für <b:ü>"),
        ] {
            assert_eq!(read(Formatted::new(text)), shown);
        }
    }
}
