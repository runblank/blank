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
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use blank_core::SignInPage;

/// How long to wait for the second kind of sign-in page once one was found.
const SECOND_WAIT: Duration = Duration::from_secs(1);

/// Where a sign-in page that comes back to this computer returns, with its state.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Back {
    port: u16,
    path: String,
    state: String,
}

/// Where the sign-in page at `link` comes back to, or `None` when it ends by showing a
/// code to paste.
fn back_redirect(link: &str) -> Option<Back> {
    let query = link.split_once('?')?.1;
    let query = query.split('#').next().unwrap_or(query);
    let state = query_value(query, "state").unwrap_or_default();
    let redirect = query_value(query, "redirect_uri")?;
    if !redirect.get(..7)?.eq_ignore_ascii_case("http://") {
        return None;
    }
    let rest = &redirect[7..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port_text) = if let Some(after) = authority.strip_prefix('[') {
        let close = after.find(']')? + 2;
        (&authority[..close], authority[close..].strip_prefix(':')?)
    } else {
        authority.split_once(':')?
    };
    if !(host.eq_ignore_ascii_case("localhost") || matches!(host, "127.0.0.1" | "[::1]"))
        || port_text.is_empty()
        || !port_text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let port = port_text.parse::<u16>().ok().filter(|port| *port != 0)?;
    let tail = &rest[end..];
    let path = &tail[..tail.find(['?', '#']).unwrap_or(tail.len())];
    Some(Back {
        port,
        path: if path.is_empty() { "/" } else { path }.to_string(),
        state,
    })
}
/// The percent-decoded value of one query parameter. `None` when it is not there.
fn query_value(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (percent_decode(key) == name).then(|| percent_decode(value))
    })
}
/// Percent-decodes one part of a query string.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| bytes.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = hex {
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// What was found of one sign-in and the page it shows the app.
struct Run {
    page: Option<SignInPage>,
    back: Option<Back>,
    back_link: Option<String>,
    code_link: Option<String>,
    wait_until: Option<Instant>,
    waiting: bool,
}
struct Inner {
    agent: String,
    run: Mutex<Run>,
    changed: Box<dyn Fn(Option<SignInPage>) + Send + Sync>,
}
/// One sign-in's page, and the way what the browser brings back reaches its program.
#[derive(Clone)]
pub struct Handback {
    inner: Arc<Inner>,
}
impl Handback {
    /// A handback for the AI named `agent` that calls `changed` when its page appears or
    /// goes.
    pub fn new(
        agent: impl Into<String>,
        changed: impl Fn(Option<SignInPage>) + Send + Sync + 'static,
    ) -> Handback {
        Handback {
            inner: Arc::new(Inner {
                agent: agent.into(),
                run: Mutex::new(Run {
                    page: None,
                    back: None,
                    back_link: None,
                    code_link: None,
                    wait_until: None,
                    waiting: true,
                }),
                changed: Box::new(changed),
            }),
        }
    }
    /// Reads one line of what the program printed for links.
    pub fn note_line(&self, line: &str) {
        let mut run = self.inner.run.lock().unwrap();
        if !run.waiting || run.page.is_some() {
            return;
        }
        for link in links_in_line(line, &self.inner.agent) {
            if let Some(back) = back_redirect(&link) {
                if run.back_link.is_none() {
                    run.back = Some(back);
                    run.back_link = Some(link);
                }
            } else if run.code_link.is_none() {
                run.code_link = Some(link);
            }
        }
        if run.back_link.is_some() || run.code_link.is_some() {
            run.wait_until
                .get_or_insert_with(|| Instant::now() + SECOND_WAIT);
        }
    }
    /// Publishes the page once both kinds are found, or once a second passed after the
    /// first.
    pub fn maybe_publish(&self) {
        let page = {
            let mut run = self.inner.run.lock().unwrap();
            if !run.waiting || run.page.is_some() {
                return;
            }
            let both = run.back_link.is_some() && run.code_link.is_some();
            let expired = run.wait_until.is_some_and(|until| Instant::now() >= until);
            if !both && !expired {
                return;
            }
            let page = if let (Some(open), Some(back)) = (run.back_link.clone(), run.back.clone()) {
                SignInPage {
                    open,
                    back: Some(back.port),
                    typed: run.code_link.clone(),
                }
            } else if let Some(open) = run.code_link.clone() {
                SignInPage {
                    open,
                    back: None,
                    typed: None,
                }
            } else {
                return;
            };
            run.page = Some(page.clone());
            page
        };
        (self.inner.changed)(Some(page));
    }
    /// Ends the wait and tells that the page is gone.
    pub fn finish(&self) {
        let had = {
            let mut run = self.inner.run.lock().unwrap();
            let had = run.page.take().is_some();
            run.waiting = false;
            run.back = None;
            run.back_link = None;
            run.code_link = None;
            run.wait_until = None;
            had
        };
        if had {
            (self.inner.changed)(None);
        }
    }
}
