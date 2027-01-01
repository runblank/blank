//! Messages on their way out of the box: what was written leaves the box at once, waits for
//! its file, and comes back when it is refused.

use std::{mem, path::PathBuf};

use blank_whatsapp::{Content, FileRef, Refusal, SendMessage, rules::files::Attached};
use gpui::{AppContext, Context, Entity, EventEmitter, Task};

use super::{
    attached::{Attachment, Kind},
    drafts::{Drafts, Key},
    plus_menu::{Add, PlusMenu},
    say::{SayDialog, Sent},
    send::{did_not_work, run},
    upload::{UploadEvent, Uploads, choose_file, local_file},
    write_box::{Beside, WriteBox},
};
use crate::whatsapp::{Place, PlaceView, Say, flows::send_flow::SendFlow};

/// A message that left the box.
#[derive(Clone)]
pub(super) struct GoingOut {
    /// The chat it was written in, as its words are kept.
    key: Key,
    to: String,
    from: String,
    text: String,
    beside: Beside,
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
        let text = self.text(cx).trim().to_string();
        let beside = mem::take(&mut self.beside);
        if let Some(going) = self.going_out(text, beside) {
            Drafts::change(&going.key, cx, |draft| draft.words.clear());
            self.show_draft(cx);
            self.refused.clear();
            self.hand_out(going, cx);
        }
        cx.notify();
    }

    fn going_out(&self, text: String, beside: Beside) -> Option<GoingOut> {
        Some(GoingOut {
            key: self.key()?,
            to: self.to()?,
            from: self.from(),
            text,
            beside,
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
        let beside = Beside {
            answers: self.beside.answers.take(),
            file: None,
        };
        let Some(mut going) = self.going_out(String::new(), beside) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let recorded = recorded.await;
            this.update(cx, |this, cx| {
                if recorded.is_none() {
                    return this.take_back(going, vec![did_not_work()], cx);
                }
                going.beside.file = recorded;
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
            this.update(cx, |this, cx| {
                let here = this.beside_of(&key);
                here.file = here.file.take().or(recorded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Sends a message, or hands its file over first.
    fn hand_out(&mut self, going: GoingOut, cx: &mut Context<Self>) {
        let file = going.beside.file.as_ref().map(|file| file.file.clone());
        if let Some(file) = file.filter(|file| !self.uploads.read(cx).has(file)) {
            self.waiting.push(going);
            self.uploads
                .update(cx, |uploads, cx| uploads.start(&file, cx));
            return;
        }
        let Some(store) = self.frame.store() else {
            return;
        };
        let content = match &going.beside.file {
            Some(file) => file.content(going.text.clone()),
            None => Content::Text {
                text: going.text.clone(),
            },
        };
        let answers = going.beside.answers.as_ref();
        let message = SendMessage {
            to: going.to.clone(),
            from: Some(going.from.clone()),
            reply_to: answers.map(|(id, _)| id.to_string()),
            content: Some(Box::new(content)),
            ..SendMessage::default()
        };
        let sent = run::<SendMessage>(store, &message, cx);
        cx.spawn(async move |this, cx| {
            let refused = sent.await;
            this.update(cx, |this, cx| {
                if !refused.is_empty() {
                    this.take_back(going, refused, cx);
                } else if let Some(sent) = going.beside.file {
                    this.uploads
                        .update(cx, |uploads, _| uploads.stop(&sent.file));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts a message that didn't go out back into the box of its chat, in front of what was
    /// written there since.
    fn take_back(&mut self, going: GoingOut, refused: Vec<Refusal>, cx: &mut Context<Self>) {
        Drafts::change(&going.key, cx, |draft| {
            let parts = [going.text, mem::take(&mut draft.words)];
            let parts = parts.into_iter().filter(|part| !part.is_empty());
            draft.words = parts.collect::<Vec<_>>().join("\n");
        });
        let here = self.beside_of(&going.key);
        here.answers = here.answers.take().or(going.beside.answers);
        here.file = here.file.take().or(going.beside.file);
        if self.key().as_ref() == Some(&going.key) {
            self.show_draft(cx);
            self.refused = refused;
        }
        cx.notify();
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
        if let (true, Some(file), Some(here)) =
            (is_it(&self.beside.file), arrived, &mut self.beside.file)
        {
            here.file = file_named(file, &here.file);
        }
        let waiting = mem::take(&mut self.waiting);
        for mut going in waiting {
            if !is_it(&going.beside.file) {
                self.waiting.push(going);
                continue;
            }
            match (arrived, &mut going.beside.file) {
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
        self.remove_file(cx);
        let file = attachment.file.clone();
        self.beside.file = Some(attachment);
        let fits = self.file_refused(cx).is_none();
        self.uploads.update(cx, |uploads, cx| {
            uploads.look(&file, cx);
            if fits {
                uploads.start(&file, cx);
            }
        });
        self.refused.clear();
        self.hold = true;
        cx.notify();
    }

    pub(super) fn remove_file(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.beside.file.take() {
            self.uploads
                .update(cx, |uploads, _| uploads.stop(&old.file));
        }
        cx.notify();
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
        let (frame, to, answers) = (self.frame.for_dialog(), chat.clone(), self.answers());
        let dialog = cx.new(|cx| SayDialog::new(to, what, frame, cx).answering(answers));
        self.open_over(Place::Say { chat, what }, dialog, cx);
    }

    /// Opens the window that sends a flow. It answers what the box would answer.
    fn send_flow(&mut self, chat: String, cx: &mut Context<Self>) {
        let (frame, to, answers) = (self.frame.for_dialog(), chat.clone(), self.answers());
        let dialog = cx.new(|cx| SendFlow::new(to, frame, cx).answering(answers));
        self.open_over(Place::SendFlow { chat }, dialog, cx);
    }

    /// The id of the message that the next one answers.
    fn answers(&self) -> Option<String> {
        let answers = self.beside.answers.as_ref();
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
        cx.subscribe(&dialog, move |this, _, _: &Sent, cx| {
            if let Some(key) = &key {
                this.beside_of(key).answers = None;
            }
            cx.notify();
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
