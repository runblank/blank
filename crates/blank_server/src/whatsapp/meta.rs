//! Talking to Meta. Nothing else in Blank does. No key, phone number or word of a message
//! gets into a log from here.

use std::time::Duration;

use reqwest::{Client, Url, redirect::Policy};

/// Meta's address, with the version of it that Blank speaks.
const ADDRESS: &str = "https://graph.facebook.com/v25.0";

/// A developer's replacement for Meta's address, for a stand-in on this computer.
const ADDRESS_ENV: &str = "BLANK_META_URL";

/// How long Meta has for one answer.
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// The line to Meta that every account uses.
pub(super) struct Line {
    http: Option<Client>,
    address: Option<Url>,
}

impl Line {
    pub(super) fn new() -> Line {
        // Meta never sends anybody on, and the key must not go to another address.
        let http = Client::builder()
            .timeout(TIME_LIMIT)
            .redirect(Policy::none())
            .build();
        let replaced = std::env::var(ADDRESS_ENV)
            .ok()
            .filter(|url| !url.is_empty());
        let address = allowed(replaced.as_deref());
        if address.is_none() {
            tracing::warn!("{ADDRESS_ENV} is not an address Blank may use, so Meta is not asked");
        }
        Line {
            http: http.ok(),
            address,
        }
    }
}

/// The address to use. Plain `http` is only allowed for a replaced one on this computer.
fn allowed(replaced: Option<&str>) -> Option<Url> {
    let url = Url::parse(replaced.unwrap_or(ADDRESS)).ok()?;
    let here = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    (url.scheme() == "https" || replaced.is_some() && url.scheme() == "http" && here).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_only_on_this_computer() {
        let ok = |url| allowed(Some(url)).is_some();
        assert!(allowed(None).is_some_and(|url| url.as_str() == ADDRESS));
        assert!(ok("http://127.0.0.1:9100/v25.0"));
        assert!(ok("http://localhost:9100"));
        assert!(ok("https://meta.example/v25.0"));
        assert!(!ok("http://meta.example/v25.0"));
        assert!(!ok("http://127.0.0.1.example/v25.0"));
        assert!(!ok("ftp://127.0.0.1/"));
        assert!(!ok("nonsense"));
    }
}
