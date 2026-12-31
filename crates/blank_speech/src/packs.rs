//! The language packs TinyASR reads.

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
