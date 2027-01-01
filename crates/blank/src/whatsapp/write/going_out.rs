//! Messages on their way out of the box. What was written leaves the box at once, and from then
//! on it belongs to the app: it waits for its file and goes out although the box is closed
//! meanwhile, and it comes back into the box of its chat when it is refused.

use std::{path::PathBuf, time::Duration};

use blank_whatsapp::{FileRef, Refusal, SendMessage, rules::files::Attached};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Task};

use super::{
    attached::{Attachment, Kind},
    drafts::{Draft, Drafts, Key},
    plus_menu::{Add, PlusMenu},
    say::{SayDialog, Sent},
    send::{did_not_work, run},
    upload::{choose_file, local_file},
    write_box::WriteBox,
};
use crate::{
    store::{Store, StoreEvent},
    whatsapp::{
        Place, PlaceView, Say, flows::send_flow::SendFlow, frame::first_why, leaving::about,
    },
};

/// An open box has shown a message that came back after this long.
const UNTIL_SEEN: Duration = Duration::from_millis(400);

/// A message that left the box.
struct GoingOut {
    /// Where it was written.
    key: Key,
    to: String,
    /// What the person or the group is called.
    name: String,
    from: String,
    draft: Draft,
    store: Entity<Store>,
}

impl GoingOut {
    /// Hands its file over first, when it has one, and then sends it.
    fn go(self, cx: &mut App) {
        let Some(file) = self.draft.file.clone() else {
            return self.send(None, cx);
        };
        let uploads = Drafts::uploads(Some(&self.store), cx);
        uploads.update(cx, |uploads, cx| {
            let here = file.file.clone();
            let then = move |arrived: Option<FileRef>, cx: &mut App| {
                let Some(arrived) = arrived else {
                    return self.come_back(vec![did_not_work()], cx);
                };
                let kind = file.kind;
                let file = FileRef {
                    name: file.file.name,
                    ..arrived
                };
                self.send(Some(Attachment { kind, file }), cx);
            };
            uploads.once_here(&here, then, cx);
        });
    }

    /// Sends it with the file that the workspace has.
    fn send(self, file: Option<Attachment>, cx: &mut App) {
        if self.store.read(cx).whose() != self.key.whose {
            // Another workspace was opened meanwhile, and its chats are of others.
            return self.come_back(vec![did_not_work()], cx);
        }
        let draft = Draft {
            file,
            ..self.draft.clone()
        };
        let answers = draft.answers.as_ref();
        let message = SendMessage {
            to: self.to.clone(),
            from: Some(self.from.clone()),
            reply_to: answers.map(|(id, _)| id.to_string()),
            content: Some(Box::new(draft.content())),
            ..SendMessage::default()
        };
        let sent = run::<SendMessage>(&self.store, &message, cx);
        cx.spawn(async move |cx| {
            let refused = sent.await;
            cx.update(|cx| match refused.is_empty() {
                true => let_go(&self.store, self.draft.file.as_ref(), cx),
                false => self.come_back(refused, cx),
            });
        })
        .detach();
    }

    /// Goes back into the box of its chat, which shows what was wrong. When no box of this chat
    /// is open, the window says it.
    fn come_back(mut self, refused: Vec<Refusal>, cx: &mut App) {
        let why = first_why(&refused).unwrap_or_default();
        self.draft.refused = refused;
        self.draft.unseen.set(true);
        Drafts::give_back(&self.key, self.draft, cx);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(UNTIL_SEEN).await;
            cx.update(|cx| {
                let draft = Drafts::of(&self.key, cx);
                if draft.is_none_or(|draft| draft.unseen.take()) {
                    let words = about(&self.name, &why);
                    self.store
                        .update(cx, |_, cx| cx.emit(StoreEvent::NotDone(words)));
                }
            });
        })
        .detach();
    }
}

/// Holds a file for a message that is being written.
fn hold(store: &Entity<Store>, file: &Attachment, cx: &mut App) {
    let uploads = Drafts::uploads(Some(store), cx);
    uploads.update(cx, |uploads, cx| {
        uploads.hold(&file.file);
        uploads.look(&file.file, cx);
    });
}

fn let_go(store: &Entity<Store>, file: Option<&Attachment>, cx: &mut App) {
    if let Some(file) = file {
        let uploads = Drafts::uploads(Some(store), cx);
        uploads.update(cx, |uploads, _| uploads.let_go(&file.file));
    }
}

impl WriteBox {
    /// Sends what stands in the box, or what is being recorded.
    pub(super) fn send(&mut self, cx: &mut Context<Self>) {
        if !self.can_send(cx) {
            return;
        }
        let recorded = self.recorded(cx);
        let Some(mut going) = self.going_out() else {
            return;
        };
        let Some(recorded) = recorded else {
            going.draft = Drafts::take(&going.key, cx);
            return going.go(cx);
        };
        // What was written before somebody spoke stays in the box.
        Drafts::change(&going.key, cx, |draft| {
            going.draft.answers = draft.answers.take();
        });
        App::spawn(cx, async move |cx| {
            let recorded = recorded.await;
            cx.update(|cx| {
                let Some(recorded) = recorded else {
                    return going.come_back(vec![did_not_work()], cx);
                };
                hold(&going.store, &recorded, cx);
                going.draft.file = Some(recorded);
                going.go(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// A message of this chat, with nothing in it yet.
    fn going_out(&self) -> Option<GoingOut> {
        Some(GoingOut {
            key: self.key()?,
            to: self.to()?,
            name: self.name(),
            from: self.from(),
            draft: Draft::default(),
            store: self.frame.store()?.clone(),
        })
    }

    /// Ends the recording and writes it into a file that a message can take.
    fn recorded(&mut self, cx: &mut App) -> Option<Task<Option<Attachment>>> {
        let recording = self.recording.take()?;
        let recording = recording.read(cx);
        if recording.is_empty() {
            return None;
        }
        let seconds = u32::try_from(recording.seconds().max(1)).unwrap_or(u32::MAX);
        let saved = recording.save(cx);
        Some(cx.background_spawn(async move {
            let file = local_file(&saved.await.ok()?)?;
            let kind = Kind::Voice(seconds);
            Some(Attachment { kind, file })
        }))
    }

    /// Ends the recording and leaves it in the box of its chat, to be sent from there later.
    pub(super) fn keep_recording(&mut self, key: Key, cx: &mut App) {
        let store = self.frame.store().cloned();
        let Some((recorded, store)) = self.recorded(cx).zip(store) else {
            return;
        };
        cx.spawn(async move |cx| {
            let Some(recorded) = recorded.await else {
                return;
            };
            cx.update(|cx| {
                hold(&store, &recorded, cx);
                let draft = Draft {
                    file: Some(recorded),
                    ..Draft::default()
                };
                Drafts::give_back(&key, draft, cx);
            });
        })
        .detach();
    }

    /// Puts a file of this computer into the box. What it goes out as is read from its name,
    /// unless somebody said so in the menu.
    pub(super) fn take_file(
        &mut self,
        path: PathBuf,
        kind: Option<Attached>,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = local_file(&path) else {
            return;
        };
        let attachment = match kind {
            Some(kind) => Attachment {
                kind: Kind::File(kind),
                file,
            },
            None => Attachment::of(file),
        };
        self.attach(attachment, cx);
    }

    pub(super) fn attach(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        let (Some(key), Some(store)) = (self.key(), self.frame.store().cloned()) else {
            return;
        };
        hold(&store, &attachment, cx);
        let file = attachment.file.clone();
        let (mut old, mut fits) = (None, false);
        Drafts::change(&key, cx, |draft| {
            old = draft.file.replace(attachment);
            draft.refused.clear();
            fits = draft.file_refused().is_none();
        });
        let_go(&store, old.as_ref(), cx);
        if fits {
            let uploads = self.uploads.clone();
            uploads.update(cx, |uploads, cx| uploads.start(&file, cx));
        }
        self.hold = true;
        cx.notify();
    }

    pub(super) fn remove_file(&mut self, cx: &mut Context<Self>) {
        let (Some(key), Some(store)) = (self.key(), self.frame.store().cloned()) else {
            return;
        };
        let mut old = None;
        Drafts::change(&key, cx, |draft| old = draft.file.take());
        let_go(&store, old.as_ref(), cx);
    }

    /// Asks for a file to send as `kind`. Without one it is a photo or a video.
    pub(super) fn choose(&mut self, kind: Option<Attached>, cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        self.choosing = Some(cx.spawn(async move |this, cx| {
            let path = asked.await;
            this.update(cx, |this, cx| {
                if let Some(path) = path {
                    this.take_file(path, kind, cx);
                }
            })
            .ok();
        }));
    }

    /// Takes what was chosen in the menu of the paper clip.
    pub(super) fn add(&mut self, _: Entity<PlusMenu>, add: &Add, cx: &mut Context<Self>) {
        let Some(chat) = self.to() else {
            return;
        };
        let place = match *add {
            Add::PhotoOrVideo => return self.choose(None, cx),
            Add::Document => return self.choose(Some(Attached::Document), cx),
            Add::Sticker => return self.choose(Some(Attached::Sticker), cx),
            Add::Template => return self.choose_a_template(cx),
            Add::Say(what) => return self.say(chat, what, cx),
            Add::Flow => return self.send_flow(chat, cx),
            Add::Show(what) => return self.say(chat, Say::Show(what), cx),
            Add::Payment => Place::AskForPayment { chat, order: None },
        };
        self.frame.open(place, cx);
    }

    /// Opens the window for one kind of message. It answers what the box would answer.
    fn say(&mut self, chat: String, what: Say, cx: &mut Context<Self>) {
        let (frame, to, answers) = (self.frame.for_dialog(), chat.clone(), self.answers(cx));
        let dialog = cx.new(|cx| SayDialog::new(to, what, frame, cx).answering(answers));
        self.open_over(Place::Say { chat, what }, dialog, cx);
    }

    /// Opens the window that sends a flow. It answers what the box would answer.
    fn send_flow(&mut self, chat: String, cx: &mut Context<Self>) {
        let (frame, to, answers) = (self.frame.for_dialog(), chat.clone(), self.answers(cx));
        let dialog = cx.new(|cx| SendFlow::new(to, frame, cx).answering(answers));
        self.open_over(Place::SendFlow { chat }, dialog, cx);
    }

    /// The id of the message that the next one answers.
    fn answers(&self, cx: &App) -> Option<String> {
        let answers = self.draft(cx)?.answers.as_ref();
        answers.map(|(id, _)| id.to_string())
    }

    /// Opens a window that writes one message. Once it is sent, nothing is answered any more.
    fn open_over<V: PlaceView + EventEmitter<Sent>>(
        &mut self,
        place: Place,
        dialog: Entity<V>,
        cx: &mut Context<Self>,
    ) {
        let key = self.key();
        App::subscribe(cx, &dialog, move |_, _: &Sent, cx| {
            if let Some(key) = &key {
                Drafts::change(key, cx, |draft| draft.answers = None);
            }
        })
        .detach();
        self.frame.open_dialog(place, dialog, cx);
    }
}
