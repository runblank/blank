//! Messages on their way out of the box: what was written leaves the box at once, waits for
//! its file, and comes back when it is refused.

use std::path::PathBuf;

use blank_whatsapp::{FileRef, Refusal, SendMessage, rules::files::Attached};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Task};

use super::{
    attached::{Attachment, Kind},
    drafts::{Draft, Drafts, Key},
    plus_menu::{Add, PlusMenu},
    say::{SayDialog, Sent},
    send::{did_not_work, run},
    upload::{UploadEvent, Uploads, choose_file, local_file},
    write_box::WriteBox,
};
use crate::{
    store::Store,
    whatsapp::{Place, PlaceView, Say, flows::send_flow::SendFlow},
};

/// A message that left the box.
#[derive(Clone)]
pub(super) struct GoingOut {
    /// The chat it was written in, as its words are kept.
    key: Key,
    to: String,
    from: String,
    draft: Draft,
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
        if self.recording.is_some() {
            self.send_recording(cx);
            return;
        }
        if let Some(mut going) = self.going_out() {
            going.draft = Drafts::take(&going.key, cx);
            self.hand_out(going, cx);
        }
        cx.notify();
    }

    /// A message of this chat, with nothing in it yet.
    fn going_out(&self) -> Option<GoingOut> {
        Some(GoingOut {
            key: self.key()?,
            to: self.to()?,
            from: self.from(),
            draft: Draft::default(),
        })
    }

    /// Ends the recording and writes it into a file that a message can take.
    fn recorded(&mut self, cx: &mut Context<Self>) -> Option<Task<Option<Attachment>>> {
        let recording = self.recording.take()?;
        let recording = recording.read(cx);
        let seconds = u32::try_from(recording.seconds().max(1)).unwrap_or(u32::MAX);
        let saved = recording.save(cx);
        Some(cx.background_spawn(async move {
            let file = local_file(&saved.await.ok()?)?;
            let kind = Kind::Voice(seconds);
            Some(Attachment { kind, file })
        }))
    }

    /// Ends the recording and sends it as a voice message.
    fn send_recording(&mut self, cx: &mut Context<Self>) {
        let Some(recorded) = self.recorded(cx) else {
            return;
        };
        let Some(mut going) = self.going_out() else {
            return;
        };
        // What was written before somebody spoke stays in the box.
        Drafts::change(&going.key, cx, |draft| {
            going.draft.answers = draft.answers.take();
        });
        cx.spawn(async move |this, cx| {
            let recorded = recorded.await;
            this.update(cx, |this, cx| {
                if recorded.is_none() {
                    return this.take_back(going, vec![did_not_work()], cx);
                }
                going.draft.file = recorded;
                this.hand_out(going, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Ends the recording and leaves it in the box of its chat, to be sent from there later.
    pub(super) fn keep_recording(&mut self, key: Key, cx: &mut Context<Self>) {
        let Some(recorded) = self.recorded(cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let recorded = recorded.await;
            this.update(cx, |_, cx| {
                let draft = Draft {
                    file: recorded,
                    ..Draft::default()
                };
                Drafts::give_back(&key, draft, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Sends a message, or hands its file over first.
    fn hand_out(&mut self, going: GoingOut, cx: &mut Context<Self>) {
        let file = going.draft.file.as_ref().map(|file| file.file.clone());
        if let Some(file) = file.filter(|file| !self.uploads.read(cx).has(file)) {
            self.waiting.push(going);
            self.uploads
                .update(cx, |uploads, cx| uploads.start(&file, cx));
            return;
        }
        let Some(store) = self.frame.store() else {
            return;
        };
        let answers = going.draft.answers.as_ref();
        let message = SendMessage {
            to: going.to.clone(),
            from: Some(going.from.clone()),
            reply_to: answers.map(|(id, _)| id.to_string()),
            content: Some(Box::new(going.draft.content())),
            ..SendMessage::default()
        };
        let sent = run::<SendMessage>(store, &message, cx);
        cx.spawn(async move |this, cx| {
            let refused = sent.await;
            this.update(cx, |this, cx| {
                if !refused.is_empty() {
                    this.take_back(going, refused, cx);
                } else if let Some(store) = this.frame.store().cloned() {
                    let_go(&store, going.draft.file.as_ref(), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts a message that didn't go out back into the box of its chat, with what was wrong.
    fn take_back(&mut self, mut going: GoingOut, refused: Vec<Refusal>, cx: &mut App) {
        going.draft.refused = refused;
        Drafts::give_back(&going.key, going.draft, cx);
    }

    /// Takes what came of handing a file over.
    pub(super) fn uploaded(
        &mut self,
        _: Entity<Uploads>,
        event: &UploadEvent,
        cx: &mut Context<Self>,
    ) {
        let (local, arrived) = match event {
            UploadEvent::Arrived(local, file) => (local, Some(file)),
            UploadEvent::Failed(local) => (local, None),
        };
        let is_it = |file: &Option<Attachment>| {
            let path = file.as_ref().and_then(|file| file.file.path.as_ref());
            path == Some(local)
        };
        let here = self.draft(cx).is_some_and(|draft| is_it(&draft.file));
        if let (true, Some(file), Some(key)) = (here, arrived, self.key()) {
            Drafts::change(&key, cx, |draft| {
                if let Some(here) = &mut draft.file {
                    here.file = file_named(file, &here.file);
                }
            });
        }
        let waiting = std::mem::take(&mut self.waiting);
        for mut going in waiting {
            if !is_it(&going.draft.file) {
                self.waiting.push(going);
                continue;
            }
            match (arrived, &mut going.draft.file) {
                (Some(file), Some(here)) => {
                    here.file = file_named(file, &here.file);
                    self.hand_out(going, cx);
                }
                _ => self.take_back(going, vec![did_not_work()], cx),
            }
        }
        cx.notify();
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

/// The file the workspace has, with the name it had on this computer.
fn file_named(file: &FileRef, here: &FileRef) -> FileRef {
    FileRef {
        name: here.name.clone(),
        ..file.clone()
    }
}
