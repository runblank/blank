//! The update list: its address, its entries and which version is newer.

use std::io::Read;
use std::time::Duration;

use blank_core::APP_VERSION;
use blank_editors::fetch::{HostRule, current_target, resolve_list_url, web_client};
use reqwest::Url;
use reqwest::blocking::Client;
use semver::Version;
use serde::Deserialize;

use crate::{PUBLIC_KEY, verify_signature};

/// Where the list of newer Blank downloads lives.
const LIST_URL: &str = "https://github.com/runblank/blank/releases/download/updates/updates.json";

/// A developer's replacement for the updates list address.
const LIST_URL_ENV: &str = "BLANK_UPDATES_URL";

/// The largest updates list Blank will read, in bytes (1 MiB).
const MAX_LIST_BYTES: u64 = 1024 * 1024;

/// The largest signature file Blank will read, in bytes (4 KiB).
const MAX_SIGNATURE_BYTES: u64 = 4 * 1024;

/// The largest Blank download Blank will accept, in bytes (1 GiB).
pub(crate) const MAX_UPDATE_BYTES: u64 = 1024 * 1024 * 1024;

/// One newer Blank offered for this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOffer {
    pub version: Version,
    pub target: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Deserialize)]
struct RawList {
    version: String,
    downloads: Vec<RawDownload>,
}

#[derive(Deserialize)]
struct RawDownload {
    target: String,
    url: String,
    size: u64,
    sha256: String,
}

fn valid_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_offer(list_json: &str, target: &str, rule: &HostRule) -> Option<UpdateOffer> {
    let Ok(list) = serde_json::from_str::<RawList>(list_json) else {
        tracing::warn!("the updates list is not the expected JSON");
        return None;
    };
    let Ok(version) = Version::parse(&list.version) else {
        tracing::warn!("the updates list has no good version");
        return None;
    };
    let download = list.downloads.into_iter().find(|raw| {
        if raw.target != target
            || raw.size == 0
            || raw.size > MAX_UPDATE_BYTES
            || !valid_sha256(&raw.sha256)
        {
            return false;
        }
        let Ok(url) = Url::parse(&raw.url) else {
            return false;
        };
        if !rule.allows(&url) {
            tracing::warn!(url = %raw.url, "skipping an update download from a disallowed address");
            return false;
        }
        true
    })?;
    Some(UpdateOffer {
        version,
        target: download.target,
        url: download.url,
        size: download.size,
        sha256: download.sha256.to_ascii_lowercase(),
    })
}

/// The rule for download addresses the updates list in use may name.
pub(crate) fn host_rule() -> Option<HostRule> {
    let (url, overridden) = resolve_list_url(LIST_URL, LIST_URL_ENV).ok()?;
    Some(HostRule::for_list(&url, overridden))
}

/// Pick the download for `target` from an updates list.
///
/// Returns `None` when the list cannot be understood or has no good download for `target`.
pub fn offer_from_list(list_json: &str, target: &str) -> Option<UpdateOffer> {
    let (url, overridden) = resolve_list_url(LIST_URL, LIST_URL_ENV).ok()?;
    let rule = HostRule::for_list(&url, overridden);
    parse_offer(list_json, target, &rule)
}

/// Whether `version` is newer than the running Blank by the rules of semantic versions.
pub fn is_newer_than_current(version: &Version) -> bool {
    Version::parse(APP_VERSION).is_ok_and(|current| *version > current)
}

/// How checking for a newer Blank ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    /// A newer version is offered with this computer's download.
    Available(UpdateOffer),
    /// Blank is already as new as the list's version.
    UpToDate,
    /// Blank could not reach the list or its signature.
    NotReachable,
    /// The list was too large, wrongly signed, or not understood.
    Refused,
}

/// The address Blank currently reads the updates list from.
pub fn list_address() -> Result<String, CheckOutcome> {
    resolve_list_url(LIST_URL, LIST_URL_ENV)
        .map(|(url, _)| url.to_string())
        .map_err(|_| CheckOutcome::NotReachable)
}

fn get_bytes(client: &Client, url: Url, max_bytes: u64) -> Result<Vec<u8>, CheckOutcome> {
    let response = match client.get(url).timeout(Duration::from_secs(30)).send() {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(?error, "could not reach the updates list");
            return Err(CheckOutcome::NotReachable);
        }
    };
    if !response.status().is_success() {
        tracing::warn!(status = %response.status(), "the updates list could not be read");
        return Err(CheckOutcome::Refused);
    }
    let mut body = Vec::new();
    if let Err(error) = response.take(max_bytes + 1).read_to_end(&mut body) {
        tracing::warn!(?error, "could not read the updates list");
        return Err(CheckOutcome::NotReachable);
    }
    if body.len() as u64 > max_bytes {
        tracing::warn!("the updates list is too large");
        return Err(CheckOutcome::Refused);
    }
    Ok(body)
}

/// Check for a newer Blank and pick the download for this computer.
pub fn check_for_update() -> CheckOutcome {
    check_for_update_with_key(PUBLIC_KEY)
}

/// Check for a newer Blank, checking the list's signature with `public_key`.
pub fn check_for_update_with_key(public_key: &str) -> CheckOutcome {
    let (url, overridden) = match resolve_list_url(LIST_URL, LIST_URL_ENV) {
        Ok(found) => found,
        Err(_) => return CheckOutcome::NotReachable,
    };
    let rule = HostRule::for_list(&url, overridden);
    let Some(client) = web_client(&rule) else {
        return CheckOutcome::NotReachable;
    };
    let mut sig_url = url.clone();
    sig_url.set_path(&format!("{}.sig", url.path()));
    let list_body = match get_bytes(&client, url, MAX_LIST_BYTES) {
        Ok(body) => body,
        Err(outcome) => return outcome,
    };
    let sig_body = match get_bytes(&client, sig_url, MAX_SIGNATURE_BYTES) {
        Ok(body) => body,
        Err(outcome) => return outcome,
    };
    let Ok(sig_text) = String::from_utf8(sig_body) else {
        tracing::warn!("the updates signature is not text");
        return CheckOutcome::Refused;
    };
    if !verify_signature(public_key, &list_body, &sig_text) {
        tracing::warn!("the updates list signature is not good");
        return CheckOutcome::Refused;
    }
    let Ok(text) = String::from_utf8(list_body) else {
        tracing::warn!("the updates list is not text");
        return CheckOutcome::Refused;
    };
    let Some(target) = current_target() else {
        tracing::warn!("this computer has no update target");
        return CheckOutcome::Refused;
    };
    let Some(offer) = parse_offer(&text, target, &rule) else {
        return CheckOutcome::Refused;
    };
    if is_newer_than_current(&offer.version) {
        CheckOutcome::Available(offer)
    } else {
        CheckOutcome::UpToDate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_versions_and_never_offers_the_same_one() {
        let current = Version::parse(APP_VERSION).unwrap();
        let mut newer = current.clone();
        newer.minor += 1;
        assert!(!is_newer_than_current(&current));
        assert!(is_newer_than_current(&newer));
        assert!(!is_newer_than_current(&Version::parse("0.0.9").unwrap()));
        let order = ["0.1.0-beta.1", "0.1.0-beta.2", "0.1.0", "0.2.0-beta.1"];
        assert!(order.map(|text| Version::parse(text).unwrap()).is_sorted());
    }

    #[test]
    fn picks_the_download_for_a_target_and_refuses_a_list_without_one() {
        let sha = "a".repeat(64);
        let json = format!(
            r#"{{"version":"0.1.0-beta.2","unknown":true,"downloads":[
              {{"target":"aarch64-apple-darwin","url":"https://github.com/runblank/blank/releases/download/updates/Blank-0.1.0-beta.2-mac.zip","size":123,"sha256":"{sha}"}},
              {{"target":"x86_64-unknown-linux-gnu","url":"https://github.com/runblank/blank/releases/download/updates/Blank-0.1.0-beta.2-linux-x86_64.AppImage","size":456,"sha256":"{sha}"}}
            ]}}"#
        );
        let offer = offer_from_list(&json, "aarch64-apple-darwin").unwrap();
        assert_eq!(offer.version, Version::parse("0.1.0-beta.2").unwrap());
        assert_eq!(offer.target, "aarch64-apple-darwin");
        assert_eq!(offer.size, 123);
        assert_eq!(offer.sha256, sha);
        assert!(offer_from_list(&json, "x86_64-pc-windows-msvc").is_none());
    }
}
