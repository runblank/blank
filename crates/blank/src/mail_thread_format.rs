//! Small helpers for what a thread shows in words.

/// The byte offset where a message starts to repeat earlier emails, when its tail is
/// clearly someone else's words. Answers `None` when in doubt, so nothing is folded away
/// by mistake.
pub fn quoted_start(text: &str) -> Option<usize> {
    let lines = lines_of(text);
    let has_words_before = |index: usize| {
        lines[..index]
            .iter()
            .any(|(_, line)| !line.trim().is_empty())
    };

    for (index, (offset, line)) in lines.iter().enumerate() {
        if is_original_marker(line) && has_words_before(index) && index + 1 < lines.len() {
            return Some(*offset);
        }
    }

    for (index, (offset, line)) in lines.iter().enumerate() {
        if is_header(line, "From:") && has_words_before(index) {
            let following: Vec<&str> = lines[index + 1..]
                .iter()
                .take(8)
                .map(|(_, line)| *line)
                .collect();
            let dated = has_header(&following, "Sent:") || has_header(&following, "Date:");
            if dated && has_header(&following, "To:") && has_header(&following, "Subject:") {
                return Some(*offset);
            }
        }
    }

    let mut end = lines.len();
    while end > 0 && lines[end - 1].1.trim().is_empty() {
        end -= 1;
    }
    if end == 0 || !is_quoted(lines[end - 1].1) {
        return None;
    }
    let mut start = end;
    while start > 0 {
        let line = lines[start - 1].1;
        if line.trim().is_empty() || is_quoted(line) {
            start -= 1;
        } else {
            break;
        }
    }
    let first = (start..end).find(|&index| !lines[index].1.trim().is_empty())?;
    if start > 0 && is_attribution(lines[start - 1].1) && has_words_before(start - 1) {
        return Some(lines[start - 1].0);
    }
    if first > 0 && has_words_before(first) {
        Some(lines[first].0)
    } else {
        None
    }
}

/// The lines of `text` with the byte offset where each one begins.
fn lines_of(text: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut offset = 0;
    for line in text.split('\n') {
        lines.push((offset, line));
        offset += line.len();
        if offset < text.len() {
            offset += 1;
        }
    }
    lines
}

fn is_quoted(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

fn is_attribution(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("On ") && trimmed.ends_with("wrote:")
}

fn is_original_marker(line: &str) -> bool {
    let trimmed = line.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    trimmed.starts_with('-')
        && (lower.contains("original message") || lower.contains("forwarded message"))
}

fn has_header(lines: &[&str], prefix: &str) -> bool {
    lines.iter().any(|line| is_header(line, prefix))
}

fn is_header(line: &str, prefix: &str) -> bool {
    line.trim_start()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::quoted_start;

    #[test]
    fn only_a_clear_tail_of_repeated_mail_is_folded() {
        let attributed = "Hi Sam,\n\nThe quote is attached.\n\nOn Mon, Dec 28, 2026 at 4:20 PM Alex wrote:\n> Earlier\n> words";
        assert_eq!(
            quoted_start(attributed),
            Some(attributed.find("On Mon").unwrap())
        );

        let bare = "Hi Sam\n\n> Earlier\n> words";
        assert_eq!(quoted_start(bare), Some(bare.find('>').unwrap()));

        let plain = "Hi Sam,\n> one line in the middle\nThanks";
        assert_eq!(quoted_start(plain), None);

        let only = "> Earlier words";
        assert_eq!(quoted_start(only), None);

        let mixed_tail = "Hi Sam\n> Earlier words\nstill new";
        assert_eq!(quoted_start(mixed_tail), None);

        let marker = "New words\n\n-----Original Message-----\nFrom: a\nold words";
        assert_eq!(quoted_start(marker), Some(marker.find("-----").unwrap()));

        let header = "New words\n\nFrom: Sam\nSent: Mon\nTo: You\nSubject: Hi\n\nOld";
        assert_eq!(quoted_start(header), Some(header.find("From:").unwrap()));
    }
}
