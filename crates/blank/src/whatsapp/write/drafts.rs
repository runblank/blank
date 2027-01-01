//! What somebody was writing in each chat. It stays when they look at another chat, and after
//! a restart.

use std::{collections::BTreeMap, fs, path::PathBuf, time::Duration};

use blank_core::Json;
use gpui::{App, Global, Task, prelude::*};

use crate::{cloud::write_whole, cloud_file::make_private, store::state_folder};

const DRAFTS_FILE: &str = "whatsapp-drafts.json";
/// How long after the last letter the drafts are written down.
const PAUSE: Duration = Duration::from_millis(300);

/// The words that were not sent yet, by chat.
pub struct Drafts {
    words: BTreeMap<String, String>,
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
            let kept = kept.into_iter();
            words.extend(kept.filter_map(|(chat, text)| Some((chat, text.as_str()?.to_string()))));
        }
        Self {
            words,
            file,
            writing: None,
        }
    }
}

impl Drafts {
    /// What was being written in `chat`.
    pub fn of(chat: &str, cx: &mut App) -> String {
        // Only a change may tell the boxes that look at the drafts.
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let words = &cx.global::<Self>().words;
        words.get(chat).cloned().unwrap_or_default()
    }

    /// Keeps what is being written in `chat`.
    pub fn keep(chat: &str, text: &str, cx: &mut App) {
        if Self::of(chat, cx) == text {
            return;
        }
        let drafts = cx.default_global::<Self>();
        if text.trim().is_empty() {
            drafts.words.remove(chat);
        } else {
            drafts.words.insert(chat.to_string(), text.to_string());
        }
        let Some(file) = drafts.file.clone() else {
            return;
        };
        let words = drafts.words.clone();
        let pause = cx.background_executor().timer(PAUSE);
        let writing = cx.background_spawn(async move {
            pause.await;
            let words = words.into_iter();
            let kept: Json = words.map(|(chat, text)| (chat, Json::from(text))).collect();
            let written = file
                .parent()
                .map_or(Ok(()), make_private)
                .and_then(|()| write_whole(&file, kept.to_string().as_bytes()));
            if written.is_err() {
                tracing::warn!("what is being written could not be kept");
            }
        });
        cx.default_global::<Self>().writing = Some(writing);
    }
}
