//! What somebody was writing in each chat. It stays when they look at another chat, and after
//! a restart. It belongs to one person in one workspace, as chats of two can have the same id.

use std::{cell::Cell, collections::BTreeMap, fs, mem, path::PathBuf, time::Duration};

use blank_core::Json;
use blank_whatsapp::{Content, Refusal, rules::message::check};
use gpui::{App, Entity, Global, SharedString, Task, prelude::*};

use super::{attached::Attachment, upload::Uploads};
use crate::{
    cloud::write_whole,
    cloud_file::make_private,
    store::{HERE, Store, state_folder},
    whatsapp::chats::Quoted,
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

/// What was written in one chat and not sent yet. Only its words stay after a restart.
#[derive(Clone, Default)]
pub struct Draft {
    pub words: String,
    /// The message that is answered: its id, and what stands over the box for it.
    pub answers: Option<(SharedString, Quoted)>,
    /// The file that goes out with the words. [`Uploads`] holds it for the draft.
    pub file: Option<Attachment>,
    /// Why it didn't go out, when it came back.
    pub refused: Vec<Refusal>,
    /// It came back, and no box has shown it yet.
    pub unseen: Cell<bool>,
}

impl Draft {
    /// The message as it stands there.
    pub fn content(&self) -> Content {
        let text = self.words.trim().to_string();
        match &self.file {
            Some(file) => file.content(text),
            None => Content::Text { text },
        }
    }

    /// Why its file can't go out.
    pub fn file_refused(&self) -> Option<Refusal> {
        self.file.as_ref()?;
        let wrong = check(&self.content()).into_iter();
        let mut wrong = wrong.filter(|refusal| refusal.at.as_deref() == Some("file"));
        wrong.find(|refusal| !refusal.warns)
    }

    fn is_empty(&self) -> bool {
        self.words.trim().is_empty() && self.answers.is_none() && self.file.is_none()
    }

    /// Whether the other one has something that there is only one place for.
    fn clashes(&self, other: &Self) -> bool {
        let answers = self.answers.as_ref().zip(other.answers.as_ref());
        self.file.is_some() && other.file.is_some() || answers.is_some_and(|(a, b)| a.0 != b.0)
    }
}

/// Everything that was not sent yet, for the boxes of all windows.
pub struct Drafts {
    drafts: BTreeMap<Key, Draft>,
    /// Messages that came back while something stood in the box that they can't stand beside.
    /// Each goes into the box once that is empty.
    behind: Vec<(Key, Draft)>,
    /// What hands the files over, those in the boxes and those of messages on their way.
    uploads: Option<Entity<Uploads>>,
    file: Option<PathBuf>,
    writing: Option<Task<()>>,
}

impl Global for Drafts {}

impl Default for Drafts {
    fn default() -> Self {
        let file = state_folder().map(|folder| folder.join(DRAFTS_FILE));
        let text = file.as_ref().and_then(|file| fs::read_to_string(file).ok());
        let kept = text.and_then(|text| text.parse::<Json>().ok());
        let mut drafts = BTreeMap::new();
        if let Some(Json::Object(kept)) = kept {
            // Words without a person were kept by an older Blank. Nobody knows whose they are.
            for (whose, chats) in kept {
                let Json::Object(chats) = chats else {
                    continue;
                };
                drafts.extend(chats.into_iter().filter_map(|(chat, text)| {
                    let (whose, words) = (whose.clone(), text.as_str()?.to_string());
                    let draft = Draft {
                        words,
                        ..Draft::default()
                    };
                    Some((Key { whose, chat }, draft))
                }));
            }
        }
        Self {
            drafts,
            behind: Vec::new(),
            uploads: None,
            file,
            writing: None,
        }
    }
}

impl Drafts {
    /// What was being written there. Nothing before [`Self::uploads`] was asked for.
    pub fn of<'a>(key: &Key, cx: &'a App) -> Option<&'a Draft> {
        cx.try_global::<Self>()?.drafts.get(key)
    }

    /// What hands over the files of the drafts.
    pub fn uploads(store: Option<&Entity<Store>>, cx: &mut App) -> Entity<Uploads> {
        // Only a change may tell the boxes that look at the drafts.
        let here = cx.try_global::<Self>();
        if let Some(uploads) = here.and_then(|drafts| drafts.uploads.clone()) {
            return uploads;
        }
        let uploads = cx.new(|_| Uploads::new(store.cloned()));
        cx.default_global::<Self>().uploads = Some(uploads.clone());
        uploads
    }

    /// Changes what is being written there.
    pub fn change(key: &Key, cx: &mut App, change: impl FnOnce(&mut Draft)) {
        let drafts = cx.default_global::<Self>();
        let mut draft = drafts.drafts.remove(key).unwrap_or_default();
        let before = draft.words.clone();
        change(&mut draft);
        if draft.is_empty()
            && let Some(at) = drafts.behind.iter().position(|(of, _)| of == key)
        {
            draft = drafts.behind.remove(at).1;
        }
        let same = draft.words == before;
        if !draft.is_empty() || !draft.refused.is_empty() {
            drafts.drafts.insert(key.clone(), draft);
        }
        if !same {
            Self::write(cx);
        }
    }

    /// Takes out what goes out now. Words that can't go out with the file stay.
    pub fn take(key: &Key, cx: &mut App) -> Draft {
        let mut gone = Draft::default();
        Self::change(key, cx, |draft| {
            gone = mem::take(draft);
            let file = gone.file.as_ref();
            if file.is_some_and(|file| !file.takes_words()) {
                draft.words = mem::take(&mut gone.words);
            }
        });
        gone.refused.clear();
        gone
    }

    /// Puts something that was written there back, in front of what was written since.
    pub fn give_back(key: &Key, back: Draft, cx: &mut App) {
        if Self::of(key, cx).is_some_and(|draft| draft.clashes(&back)) {
            let drafts = cx.default_global::<Self>();
            drafts.behind.push((key.clone(), back));
            return;
        }
        Self::change(key, cx, |draft| {
            let since = mem::replace(draft, back);
            let words = [mem::take(&mut draft.words), since.words];
            let words = words.into_iter().filter(|words| !words.trim().is_empty());
            draft.words = words.collect::<Vec<_>>().join("\n");
            draft.answers = draft.answers.take().or(since.answers);
            draft.file = draft.file.take().or(since.file);
            if draft.refused.is_empty() {
                draft.refused = since.refused;
            }
        });
    }

    /// Forgets what was written in the workspace on this computer. Another one is in its place.
    pub fn forget_here(cx: &mut App) {
        if cx.has_global::<Self>() {
            let drafts = cx.global_mut::<Self>();
            drafts.drafts.retain(|key, _| !key.whose.starts_with(HERE));
            drafts
                .behind
                .retain(|(key, _)| !key.whose.starts_with(HERE));
            Self::write(cx);
        }
    }

    /// Writes the drafts down a moment after the last letter.
    fn write(cx: &mut App) {
        let drafts = cx.global::<Self>();
        let Some(file) = drafts.file.clone() else {
            return;
        };
        let all = drafts.drafts.iter();
        let all = all.chain(drafts.behind.iter().map(|(key, draft)| (key, draft)));
        let words = all.filter(|(_, draft)| !draft.words.trim().is_empty());
        let words: Vec<(Key, String)> = words
            .map(|(key, draft)| (key.clone(), draft.words.clone()))
            .collect();
        let pause = cx.background_executor().timer(PAUSE);
        let writing = cx.background_spawn(async move {
            pause.await;
            let mut kept: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
            for (Key { whose, chat }, text) in words {
                let chats = kept.entry(whose).or_default();
                let words = chats.entry(chat).or_default();
                if !words.is_empty() {
                    words.push('\n');
                }
                words.push_str(&text);
            }
            let kept = kept.into_iter();
            let kept: Json = kept
                .map(|(whose, chats)| {
                    let chats = chats.into_iter();
                    let chats = chats.map(|(chat, words)| (chat, Json::from(words)));
                    (whose, chats.collect::<Json>())
                })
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
