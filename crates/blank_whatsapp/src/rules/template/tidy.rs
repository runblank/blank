//! What Blank puts right by itself.

/// Whether two empty lines or more stand one after the other.
pub(super) fn has_empty_lines(text: &str) -> bool {
    one_empty_line(text) != text
}

/// The text with one empty line where there are more.
fn one_empty_line(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\n') {
        kept.push_str(&rest[..at]);
        // Line breaks with nothing but spaces between them belong together.
        let (mut breaks, mut end) = (0, at);
        while let Some(blank) = rest[end..].find(|letter| !matches!(letter, ' ' | '\t'))
            && rest[end + blank..].starts_with('\n')
        {
            breaks += 1;
            end += blank + 1;
        }
        kept.push_str(if breaks > 2 { "\n\n" } else { &rest[at..end] });
        rest = &rest[end..];
    }
    kept + rest
}
