//! How a sidebar was left: whether it is hidden, and which groups are folded. It stays on this
//! computer, for one person in one workspace.

use std::{collections::BTreeSet, fs, path::PathBuf};

use blank_core::Json;
use gpui::SharedString;

use crate::{cloud::write_whole, cloud_file::make_private, store::state_folder};

const KEPT_FILE: &str = "sidebar.json";
const HIDDEN: &str = "hidden";
const FOLDED: &str = "folded";

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Kept {
    pub(super) hidden: bool,
    /// The names of the folded groups.
    pub(super) folded: BTreeSet<SharedString>,
}

fn kept_file() -> Option<PathBuf> {
    state_folder().map(|folder| folder.join(KEPT_FILE))
}

/// What is kept for everybody on this computer.
fn read_all() -> Json {
    let text = kept_file().and_then(|file| fs::read_to_string(file).ok());
    let all = text.and_then(|text| text.parse::<Json>().ok());
    all.unwrap_or_default()
}

impl Kept {
    /// How it was left by `whose`, as [`crate::store::Store::whose`] gives them.
    pub(super) fn read(whose: &str) -> Self {
        let all = read_all();
        let kept = all.get(whose);
        let hidden = kept.and_then(|kept| kept.get(HIDDEN)?.as_bool());
        let folded = kept.and_then(|kept| kept.get(FOLDED)?.as_array());
        let names = folded.into_iter().flatten().filter_map(Json::as_str);
        Self {
            hidden: hidden.unwrap_or(false),
            folded: names.map(|name| name.to_string().into()).collect(),
        }
    }

    pub(super) fn write(&self, whose: String) {
        let Some(file) = kept_file() else {
            return;
        };
        let folded = self.folded.iter().map(|name| Json::from(name.to_string()));
        let kept = [
            (HIDDEN.to_string(), Json::from(self.hidden)),
            (FOLDED.to_string(), folded.collect()),
        ];
        let others = match read_all() {
            Json::Object(all) => all,
            _ => Default::default(),
        };
        let others = others.into_iter().filter(|(other, _)| other != &whose);
        let all: Json = others
            .chain([(whose.clone(), kept.into_iter().collect())])
            .collect();
        let written = file
            .parent()
            .map_or(Ok(()), make_private)
            .and_then(|()| write_whole(&file, all.to_string().as_bytes()));
        if written.is_err() {
            tracing::warn!("how the sidebar was left could not be kept");
        }
    }
}
