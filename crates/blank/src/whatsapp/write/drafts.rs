//! What somebody was writing in each chat. It stays when they look at another chat, and after
//! a restart. It belongs to one person in one workspace, as chats of two can have the same id.

use std::{collections::BTreeMap, fs, path::PathBuf, time::Duration};

use blank_core::Json;
use gpui::{App, Global, Task, prelude::*};

use crate::{
    cloud::write_whole,
    cloud_file::make_private,
    store::{HERE, state_folder},
};

const DRAFTS_FILE: &str = "whatsapp-drafts.json";
/// How long after the last letter the drafts are written down.
const PAUSE: Duration = Duration::from_millis(300);

/// What a draft is kept under.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    /// The person and the workspace, as [`crate::store::Store::whose`] gives them.
    pub whose: String,
    pub chat: String,
}

/// The words that were not sent yet.
pub struct Drafts {
    words: BTreeMap<Key, String>,
    file: Option<PathBuf>,
    writing: Option<Task<()>>,
}

impl Global for Drafts {}

impl Default for Drafts {
    fn default() -> Self {
        let file = state_folder().map(|folder| folder.join(DRAFTS_FILE));
        let text = file.as_ref().and_then(|file| fs::read_to_string(file).ok());
        let kept = text.and_then(|text| text.parse::<Json>().ok());
        let mut words = BTreeMap::new();
        if let Some(Json::Object(kept)) = kept {
            // Words without a person were kept by an older Blank. Nobody knows whose they are.
            for (whose, chats) in kept {
                let Json::Object(chats) = chats else {
                    continue;
                };
                words.extend(chats.into_iter().filter_map(|(chat, text)| {
                    let whose = whose.clone();
                    Some((Key { whose, chat }, text.as_str()?.to_string()))
                }));
            }
        }
        Self {
            words,
            file,
            writing: None,
        }
    }
}

impl Drafts {
    /// What was being written there.
    pub fn of(key: &Key, cx: &mut App) -> String {
        // Only a change may tell the boxes that look at the drafts.
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let words = &cx.global::<Self>().words;
        words.get(key).cloned().unwrap_or_default()
    }

    /// Keeps what is being written there.
    pub fn keep(key: &Key, text: &str, cx: &mut App) {
        if Self::of(key, cx) == text {
            return;
        }
        let drafts = cx.default_global::<Self>();
        if text.trim().is_empty() {
            drafts.words.remove(key);
        } else {
            drafts.words.insert(key.clone(), text.to_string());
        }
        Self::write(cx);
    }

    /// Forgets what was written in the workspace on this computer. Another one is in its place.
    pub fn forget_here(cx: &mut App) {
        if cx.has_global::<Self>() {
            let words = &mut cx.global_mut::<Self>().words;
            words.retain(|key, _| !key.whose.starts_with(HERE));
            Self::write(cx);
        }
    }

    /// Writes the drafts down a moment after the last letter.
    fn write(cx: &mut App) {
        let drafts = cx.global::<Self>();
        let Some(file) = drafts.file.clone() else {
            return;
        };
        let words = drafts.words.clone();
        let pause = cx.background_executor().timer(PAUSE);
        let writing = cx.background_spawn(async move {
            pause.await;
            let mut kept: BTreeMap<String, BTreeMap<String, Json>> = BTreeMap::new();
            for (Key { whose, chat }, text) in words {
                let chats = kept.entry(whose).or_default();
                chats.insert(chat, Json::from(text));
            }
            let kept = kept.into_iter();
            let kept: Json = kept
                .map(|(whose, chats)| (whose, chats.into_iter().collect::<Json>()))
                .collect();
            let written = file
                .parent()
                .map_or(Ok(()), make_private)
                .and_then(|()| write_whole(&file, kept.to_string().as_bytes()));
            if written.is_err() {
                tracing::warn!("what is being written could not be kept");
            }
        });
        cx.global_mut::<Self>().writing = Some(writing);
    }
}
