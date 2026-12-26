//! Reading the links an AI's sign-in prints or opens in a browser.

/// The most one link may be, in bytes.
const MOST_LINK: usize = 16 * 1024;

/// The hosts whose sign-in pages count for each AI.
const CLAUDE_HOSTS: &[&str] = &["claude.ai", "claude.com", "anthropic.com"];
const CODEX_HOSTS: &[&str] = &["openai.com", "chatgpt.com"];

/// The hosts whose sign-in pages count for the AI named `agent`, when it is one of ours.
fn hosts(agent: &str) -> Option<&'static [&'static str]> {
    match agent {
        crate::CLAUDE => Some(CLAUDE_HOSTS),
        crate::CODEX => Some(CODEX_HOSTS),
        _ => None,
    }
}

/// Removes terminal colour and title escape sequences from `text`.
fn plain_text(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != 0x1b {
            out.push(bytes[at]);
            at += 1;
            continue;
        }
        if bytes.get(at + 1) == Some(&b'[') {
            at += 2;
            while at < bytes.len() && !(0x40..=0x7e).contains(&bytes[at]) {
                at += 1;
            }
            if at < bytes.len() {
                at += 1;
            }
            continue;
        }
        if bytes.get(at + 1) == Some(&b']') {
            at += 2;
            while at < bytes.len() {
                if bytes[at] == 0x07 {
                    at += 1;
                    break;
                }
                if bytes[at] == 0x1b && bytes.get(at + 1) == Some(&b'\\') {
                    at += 2;
                    break;
                }
                at += 1;
            }
            continue;
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether `token` is a sign-in link whose host is one of `hosts`.
fn valid_link(token: &str, hosts: &[&str]) -> bool {
    if token.len() > MOST_LINK
        || token
            .chars()
            .any(|letter| letter.is_control() || letter.is_whitespace())
    {
        return false;
    }
    let Some(rest) = token.strip_prefix("https://") else {
        return false;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let mut parts = authority.split(':');
    let host = parts.next().unwrap_or("");
    if let Some(port) = parts.next()
        && (port.is_empty()
            || !port.bytes().all(|byte| byte.is_ascii_digit())
            || parts.next().is_some())
    {
        return false;
    }
    let host = host.to_ascii_lowercase();
    hosts.iter().any(|allowed| {
        host == *allowed
            || host
                .strip_suffix(allowed)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

/// The sign-in links in one line the AI's program printed, once colours and punctuation
/// after the link are taken off. Only links for the AI named `agent` count.
pub fn links_in_line(line: &str, agent: &str) -> Vec<String> {
    let Some(hosts) = hosts(agent) else {
        return Vec::new();
    };
    let text = plain_text(line);
    let mut links = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("https://") {
        rest = &rest[at..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let token = rest[..end].trim_end_matches(|letter: char| {
            matches!(
                letter,
                '.' | ',' | ';' | ':' | '!' | '?' | ')' | '>' | ']' | '"' | '\''
            )
        });
        if valid_link(token, hosts) {
            links.push(token.to_string());
            if links.len() >= 8 {
                break;
            }
        }
        if end >= rest.len() {
            break;
        }
        rest = &rest[end..];
    }
    links
}
