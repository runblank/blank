//! Where a link from Google Maps leads. A short one only says so when it is followed.

use std::time::Duration;

use blank_whatsapp::rules::place::{Place, read_place};
use reqwest::{Client, Url, header::LOCATION, redirect::Policy};

/// How often a link may lead on to another one.
const MOST_STEPS: usize = 5;

/// Latitude and longitude, when Google names them. Only Google is asked.
pub(super) async fn point(link: &str) -> Option<(f64, f64)> {
    let http = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(Policy::none())
        .build()
        .ok()?;
    let mut url = Url::parse(link).ok()?;
    for _ in 0..MOST_STEPS {
        if url.scheme() != "https" || !is_google(url.host_str()?) {
            return None;
        }
        let answer = http.get(url.clone()).send().await.ok()?;
        let next = answer.headers().get(LOCATION)?.to_str().ok()?;
        url = url.join(next).ok()?;
        if let Some(Place::Point(latitude, longitude)) = read_place(url.as_str()) {
            return Some((latitude, longitude));
        }
    }
    None
}

/// `goo.gl`, and `google` under any country, with whatever stands before them.
fn is_google(host: &str) -> bool {
    let mut parts = host.rsplit('.');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("gl"), Some("goo"), _) | (Some(_), Some("google"), _) => true,
        (Some(country), Some("co" | "com"), Some("google")) => country.len() == 2,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_google_is_asked() {
        for host in [
            "maps.app.goo.gl",
            "goo.gl",
            "www.google.com",
            "maps.google.co.in",
        ] {
            assert!(is_google(host), "{host}");
        }
        for host in [
            "notgoo.gl",
            "google.com.example",
            "google.evil.com",
            "127.0.0.1",
        ] {
            assert!(!is_google(host), "{host}");
        }
    }
}
