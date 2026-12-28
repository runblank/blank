//! Small helpers for what a thread shows in words.

use blank_protocol::{MailMessage, MailParty};

use crate::cloud_time::{clock_text, day_number, local_time, month_name};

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

fn same_address(left: &str, right: &str) -> bool {
    !left.trim().is_empty() && left.trim().eq_ignore_ascii_case(right.trim())
}

fn is_own(party: &MailParty, own: &str) -> bool {
    same_address(&party.address, own)
}

fn display_name(party: &MailParty) -> String {
    party
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(party.address.trim())
        .to_string()
}

/// Who an email is from, as the thread shows it: `You` for the person's own address.
pub fn sender_name(from: &MailParty, own: &str) -> String {
    if is_own(from, own) {
        "You".to_string()
    } else {
        display_name(from)
    }
}

/// The short summary of who an email went to: `to you`, `to Sam Carter`, or
/// `to you and 2 others`.
pub fn recipient_summary(message: &MailMessage, own: &str) -> String {
    let mut seen = Vec::new();
    let mut people: Vec<&MailParty> = Vec::new();
    for party in message
        .to
        .iter()
        .chain(message.cc.iter())
        .chain(message.bcc.iter())
    {
        let key = party.address.trim().to_ascii_lowercase();
        if !key.is_empty() && !seen.contains(&key) {
            seen.push(key);
            people.push(party);
        }
    }
    if people.is_empty() {
        return String::new();
    }
    let includes_you = people.iter().any(|party| is_own(party, own));
    let others: Vec<&MailParty> = people
        .iter()
        .copied()
        .filter(|party| !is_own(party, own))
        .collect();
    if others.is_empty() {
        return "to you".to_string();
    }
    if !includes_you {
        if others.len() == 1 {
            return format!("to {}", display_name(others[0]));
        }
        return format!(
            "to {} and {} other{}",
            display_name(others[0]),
            others.len() - 1,
            plural(others.len() - 1)
        );
    }
    format!("to you and {} other{}", others.len(), plural(others.len()))
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Every person on an email with their address, grouped for `To`, `Cc` and `Bcc`.
pub fn recipient_rows(message: &MailMessage) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    for (label, parties) in [
        ("To", &message.to),
        ("Cc", &message.cc),
        ("Bcc", &message.bcc),
    ] {
        if parties.is_empty() {
            continue;
        }
        let words = parties
            .iter()
            .map(|party| match party.name.as_deref().map(str::trim) {
                Some(name) if !name.is_empty() => format!("{name} <{}>", party.address.trim()),
                _ => party.address.trim().to_string(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        rows.push((label, words));
    }
    rows
}

/// Whether `Reply all` belongs beside `Reply` for this email: more than one other
/// person is on it.
pub fn has_more_than_one_other(message: &MailMessage, own: &str) -> bool {
    let mut seen: Vec<String> = Vec::new();
    for party in std::iter::once(&message.from)
        .chain(message.to.iter())
        .chain(message.cc.iter())
        .chain(message.bcc.iter())
    {
        if is_own(party, own) {
            continue;
        }
        let key = party.address.trim().to_ascii_lowercase();
        if !key.is_empty() && !seen.contains(&key) {
            seen.push(key);
            if seen.len() > 1 {
                return true;
            }
        }
    }
    false
}

/// The time an email was sent, as a thread shows it: `10:42 am`, `Yesterday, 4:20 pm`,
/// `Dec 23`, or `Dec 23, 2025`.
pub fn time_text(unix: i64, now: i64) -> String {
    let local = local_time(unix, None);
    let today = local_time(now, None);
    let day = day_number(local.day);
    let today_number = day_number(today.day);
    if day == today_number {
        return clock_text(local.hour, local.minute);
    }
    if day == today_number - 1 {
        return format!("Yesterday, {}", clock_text(local.hour, local.minute));
    }
    let month: String = month_name(local.day.month).chars().take(3).collect();
    if local.day.year == today.day.year {
        format!("{month} {}", local.day.day)
    } else {
        format!("{month} {}, {}", local.day.day, local.day.year)
    }
}

/// An attachment's size in words, such as `84 KB`.
pub fn attachment_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (unit, label) = if bytes >= 1024 * 1024 * 1024 {
        (1024 * 1024 * 1024, "GB")
    } else if bytes >= 1024 * 1024 {
        (1024 * 1024, "MB")
    } else {
        (1024, "KB")
    };
    let value = bytes as f64 / unit as f64;
    if value < 10.0 && (value * 10.0).round() % 10.0 > 0.5 {
        format!("{value:.1} {label}")
    } else {
        format!("{value:.0} {label}")
    }
}

/// A file name from a provider that stays inside the folder a person picks in the save
/// window: only the last part of a path, with control characters removed.
pub fn safe_file_name(name: &str) -> Option<String> {
    let tail = name.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = tail
        .chars()
        .filter(|ch| !ch.is_control())
        .take(200)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        None
    } else {
        Some(cleaned.to_string())
    }
}

/// Decodes the base64 text the server sends for an attachment, ignoring whitespace.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    let mut digits = 0usize;
    let mut padding = 0usize;
    for byte in text.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return None;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        digits += 1;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    let needed = (4 - digits % 4) % 4;
    if padding != needed || digits % 4 == 1 {
        return None;
    }
    if bits > 0 && buffer != 0 {
        return None;
    }
    Some(out)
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
