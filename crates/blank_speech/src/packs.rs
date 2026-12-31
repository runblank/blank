//! The language packs TinyASR reads, and which pack serves each language.

use std::sync::OnceLock;

use serde::Deserialize;

/// One language a pack recognizes.
#[derive(Clone, Debug, Deserialize)]
pub struct Language {
    pub code: String,
    pub name: String,
}

/// One downloadable speech recognition model and the languages it holds.
#[derive(Clone, Debug, Deserialize)]
pub struct Pack {
    pub file: String,
    pub size: u64,
    pub sha256: String,
    pub languages: Vec<Language>,
}

#[derive(Deserialize)]
struct PackList {
    packs: Vec<Pack>,
}

/// Every published pack, in the order of `packs.json`.
pub fn packs() -> &'static [Pack] {
    static PACKS: OnceLock<Vec<Pack>> = OnceLock::new();
    PACKS.get_or_init(|| {
        let list: PackList = serde_json::from_str(include_str!("../packs.json"))
            .expect("packs.json is not a valid pack list");
        list.packs
    })
}

/// The code the pack list knows for `code`, ignoring case and region.
pub fn normalize_code(code: &str) -> Option<&'static str> {
    let code = code.trim();
    if code.is_empty() {
        return None;
    }
    for pack in packs() {
        for lang in &pack.languages {
            if lang.code.eq_ignore_ascii_case(code) {
                return Some(&lang.code);
            }
        }
    }
    let base = |s: &str| s.split(['-', '_']).next().unwrap_or(s).to_ascii_lowercase();
    let wanted = base(code);
    let aliases = [("nb", "no"), ("nn", "no"), ("zh", "zh")];
    let wanted = aliases
        .iter()
        .find(|(alias, _)| *alias == wanted)
        .map_or(wanted, |(_, to)| (*to).to_string());
    for pack in packs() {
        for lang in &pack.languages {
            if base(&lang.code) == wanted {
                return Some(&lang.code);
            }
        }
    }
    None
}

/// The English name of a language code.
pub fn language_name(code: &str) -> Option<&'static str> {
    let code = normalize_code(code)?;
    packs()
        .iter()
        .flat_map(|pack| &pack.languages)
        .find(|lang| lang.code == code)
        .map(|lang| lang.name.as_str())
}

/// The pack that recognizes `code`: its own single-language pack when there is one.
pub fn pack_for(code: &str) -> Option<&'static Pack> {
    let code = normalize_code(code)?;
    let own = format!("{code}.tzf.gz");
    if let Some(pack) = packs().iter().find(|pack| pack.file == own) {
        return Some(pack);
    }
    let shared = match code {
        "en" => Some("en-ru-uk.tzf.gz"),
        "es" | "it" | "pt" => Some("en-es-it-pt.tzf.gz"),
        "fr" | "de" => Some("fr-de.tzf.gz"),
        "km" => Some("en-km.tzf.gz"),
        _ => None,
    };
    if let Some(file) = shared
        && let Some(pack) = packs().iter().find(|pack| pack.file == file)
    {
        return Some(pack);
    }
    packs()
        .iter()
        .find(|pack| pack.languages.iter().any(|lang| lang.code == code))
}

/// Every language code in the pack list, once each, for the language finder.
pub fn all_codes() -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = Vec::new();
    for pack in packs() {
        for lang in &pack.languages {
            let code = lang.code.as_str();
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    codes
}
