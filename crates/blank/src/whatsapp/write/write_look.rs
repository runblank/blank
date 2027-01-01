//! How the box under a chat looks.

use blank_protocol::whatsapp::Group;
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, TextStyles, icons,
    long_text::Paste,
    sizes::{CONTROL_HEIGHT, CORNER_CONTAINER},
};
use blank_whatsapp::{FileRef, refusals, rules::files::Attached};
use gpui::{
    AnyElement, ClipboardEntry, Context, Div, ExternalPaths, Focusable, FontWeight, ImageFormat,
    IntoElement, Render, Window, div, prelude::*, px, svg,
};

use super::{
    attached::{Attachment, Kind, answers_row, file_row},
    choose_template::ChooseTemplate,
    drafts::Drafts,
    recording::{NoSound, Recording, recording_row},
    upload::{keep_to_send, local_file},
    write_box::WriteBox,
};
use crate::{
    cloud_file::now_secs,
    voice_pill::SETTINGS_LABEL,
    whatsapp::{
        Place,
        parts::{Notice, NoticeSign, When, amount::count, ask_for_review},
    },
};

const DAY: i64 = 24 * 60 * 60;

impl WriteBox {
    /// The frame of the box, with what stands in it from top to bottom.
    fn frame(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .mt(px(4.0))
            .mx(px(14.0))
            .mb(px(12.0))
            .border_1()
            .border_color(colors.edge)
            .rounded(px(CORNER_CONTAINER))
            .bg(colors.field)
            .text_body()
            .text_color(colors.ink)
    }

    /// The line at the bottom, which begins with the number the message comes from.
    fn bottom(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let number = div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.ink);
        let number = number.child(self.from());
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(CONTROL_HEIGHT + 8.0))
            .pb(px(8.0))
            .pl(px(12.0))
            .pr(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(3.0))
                    .text_color(colors.soft)
                    .child("From")
                    .child(number)
                    .child(
                        svg()
                            .data(icons::CHEVRON_DOWN)
                            .size(px(15.0))
                            .text_color(colors.soft),
                    ),
            )
    }

    /// The same line with the one button of a closed box, which has a little more room under it.
    fn closed_bottom(&self, button: Button, cx: &mut Context<Self>) -> Div {
        let bottom = self.bottom(cx).h(px(CONTROL_HEIGHT + 10.0));
        bottom.pb(px(10.0)).child(button)
    }

    fn choose_template(&self, cx: &mut Context<Self>) -> Button {
        Button::new("choose-template", "Choose a template")
            .on_click(cx.listener(|this, _, _, cx| this.choose_a_template(cx)))
    }

    /// Opens the window that chooses a template for this chat.
    pub(super) fn choose_a_template(&self, cx: &mut Context<Self>) {
        let Some(chat) = self.to() else {
            return;
        };
        let (to, frame, new) = (chat.clone(), self.frame.for_dialog(), self.new.clone());
        let dialog = cx.new(|cx| ChooseTemplate::new(to, frame, cx).writing_to(new));
        self.frame
            .open_dialog(Place::ChooseTemplate { chat }, dialog, cx);
    }

    /// The box while only a template can be sent.
    fn closed(&self, cx: &mut Context<Self>) -> Div {
        if let Some(group) = &self.group {
            return self.closed_group(group, cx);
        }
        let chat = self.chat.as_ref();
        let wrote = chat.is_some_and(|chat| chat.customer_wrote_at.is_some());
        let why = match wrote {
            true => {
                "No message from them in the last 24 hours. Until they reply, you can only send a \
                 template."
            }
            false => {
                "They haven't written to you yet. Until they reply, you can only send a template."
            }
        };
        let notice = Notice::new(why).sign(NoticeSign::Clock).large();
        let bottom = self.closed_bottom(self.choose_template(cx), cx);
        self.frame(cx).child(over(notice)).child(bottom)
    }

    /// The same for a group, in which nobody has written for a while or nobody is yet.
    fn closed_group(&self, group: &Group, cx: &mut Context<Self>) -> Div {
        let empty = group.members.is_empty();
        let (why, button) = match empty {
            true => (refusals::groups::nobody_joined(), self.send_link(group, cx)),
            false => {
                let people = group.members.len() as u64;
                let why = refusals::groups::only_a_template(people);
                (why, self.choose_template(cx))
            }
        };
        let notice = Notice::new(why.why).sign(NoticeSign::Clock).large();
        let bottom = self.closed_bottom(button, cx);
        self.frame(cx).child(over(notice)).child(bottom)
    }

    /// Opens the window that sends the link to join. Meta makes the link with the group.
    fn send_link(&self, group: &Group, cx: &mut Context<Self>) -> Button {
        let id = group.line.id.clone();
        Button::new("send-link", "Send the link")
            .disabled(group.link.is_none())
            .on_click(cx.listener(move |this, _, _, cx| {
                let group = id.clone();
                this.frame.open(Place::SendGroupLink { group }, cx);
            }))
    }

    /// What has to be known before somebody writes here.
    fn notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.chat.as_ref()?;
        if self.without_template() {
            let Some(read) = chat.read_as_offer_at else {
                let words = "No message from them in the last 24 hours. You can still write \
                             about an order, a payment or a visit. An offer needs a template.";
                let notice = Notice::new(words).sign(NoticeSign::Clock).calm();
                let notice = notice.button(self.choose_template(cx));
                return Some(div().mb(px(8.0)).child(notice));
            };
            let words = format!(
                "Meta read your message from {} as an offer. If it happens again, you'll need a \
                 template every time.",
                When::at(read).full_date()
            );
            let review = Button::new("ask-review", "Ask Meta for a review");
            let (chat, frame) = (chat.id.clone(), self.frame.clone());
            let review = review.on_click(move |_, _, cx| {
                ask_for_review(Some(chat.clone()), &frame, cx);
            });
            return Some(over(Notice::new(words).button(review)));
        }
        let until = chat.ad.as_ref().filter(|_| chat.free_until.is_none())?.at + DAY;
        (until > now_secs() as i64).then(|| {
            let until = When::at(until).full_date_and_time();
            let words =
                format!("Reply before {until} and your messages to them are free for 7 days.");
            over(Notice::new(words).sign(NoticeSign::Clock))
        })
    }

    /// The file in the box, and under it why it can't go out.
    fn file(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let draft = self.draft(cx).cloned().unwrap_or_default();
        let Some(file) = &draft.file else {
            return Vec::new();
        };
        let off = cx.listener(|this, _, _, cx| this.remove_file(cx));
        if let Kind::Voice(seconds) = file.kind {
            return vec![recording_row(u64::from(seconds), false, off, cx).into_any_element()];
        }
        let picture = self.uploads.read(cx).picture(&file.file);
        let mut rows = vec![file_row(file, picture, off, cx).into_any_element()];
        rows.extend(draft.file_refused().map(|refusal| {
            let again = match file.kind {
                Kind::File(kind @ (Attached::Document | Attached::Sticker)) => Some(kind),
                _ => None,
            };
            let another = Button::new("choose-another", "Choose another")
                .on_click(cx.listener(move |this, _, _, cx| this.choose(again, cx)));
            over(Notice::new(refusal.why).button(another)).into_any_element()
        }));
        rows
    }

    fn start_recording(&mut self, cx: &mut Context<Self>) {
        self.no_microphone = false;
        if let Some(key) = self.key().filter(|key| Drafts::of(key, cx).is_some()) {
            Drafts::change(&key, cx, |draft| draft.refused.clear());
        }
        let recording = cx.new(Recording::start);
        cx.observe(&recording, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&recording, |this, recording, NoSound(problem), cx| {
            // What was heard before the microphone went away can still be sent.
            if recording.read(cx).is_empty() {
                this.recording = None;
                this.no_microphone = true;
                tracing::warn!(?problem, "the microphone is not available");
            }
            cx.notify();
        })
        .detach();
        self.recording = Some(recording);
        cx.notify();
    }

    /// A button with only an icon at the bottom of the box.
    fn tool(id: &'static str, icon: &'static [u8]) -> Button {
        Button::new(id, "").quiet().soft().icon_only(icon)
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let (emoji, menu) = (self.emoji.clone(), self.menu.clone());
        let smile = Self::tool("emoji", icons::SMILE).on_click(move |click, window, cx| {
            emoji.update(cx, |emoji, cx| emoji.toggle(click, window, cx));
        });
        let clip = Self::tool("attach", icons::PAPERCLIP).on_click(cx.listener(
            move |this, click, window, cx| {
                let offers = this.offers(cx);
                menu.update(cx, |menu, cx| menu.toggle(offers, click, window, cx));
            },
        ));
        let microphone = (!self.without_template()).then(|| {
            Self::tool("record", icons::MIC)
                .on_click(cx.listener(|this, _, _, cx| this.start_recording(cx)))
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().relative().child(smile).child(self.emoji.clone()))
            .child(div().relative().child(clip).child(self.menu.clone()))
            .children(microphone)
    }

    /// Takes a picture or a file from the clipboard. Words go the usual way.
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(copied) = cx.read_from_clipboard() else {
            return;
        };
        let file = copied.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => {
                Some(Attachment::of(local_file(paths.paths().first()?)?))
            }
            ClipboardEntry::Image(picture) => {
                let ending = match picture.format {
                    ImageFormat::Png => "png",
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    _ => return None,
                };
                let kept = keep_to_send(ending, &picture.bytes).ok()?;
                let name = format!("image.{ending}");
                Some(Attachment::of(FileRef {
                    name,
                    ..local_file(&kept)?
                }))
            }
            ClipboardEntry::String(_) => None,
        });
        if let Some(file) = file {
            cx.stop_propagation();
            self.attach(file, cx);
        }
    }

    /// The box while anything can be written.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = self.field(window, cx);
        if std::mem::take(&mut self.hold) {
            let focus = field.focus_handle(cx);
            window.focus(&focus, cx);
        }
        if let Some(draft) = self.draft(cx) {
            draft.unseen.set(false);
        }
        let draft = self.draft(cx).cloned().unwrap_or_default();
        let file = draft.file.as_ref();
        let takes_words = file.is_none_or(Attachment::takes_words);
        let placeholder = match file {
            Some(_) => "Add a message",
            None => "Write a message",
        };
        field.update(cx, |field, cx| field.set_placeholder(placeholder, cx));
        let recording = self.recording.as_ref().map(|recording| {
            let seconds = recording.read(cx).seconds();
            let delete = cx.listener(|this, _, _, cx| {
                this.recording = None;
                this.hold = true;
                cx.notify();
            });
            recording_row(seconds, true, delete, cx)
        });
        let answers = draft.answers.as_ref().map(|(_, quoted)| {
            let off = cx.listener(|this, _, _, cx| {
                if let Some(key) = this.key() {
                    Drafts::change(&key, cx, |draft| draft.answers = None);
                }
            });
            answers_row(quoted, off, cx)
        });
        let words = (recording.is_none() && takes_words)
            .then(|| div().pt(px(10.0)).px(px(12.0)).pb(px(8.0)).child(field));
        let refused = draft.refused.iter();
        let refused = refused.map(|refusal| over(Notice::new(refusal.why.clone())));
        let refused: Vec<Div> = refused.collect();
        let no_microphone = self.no_microphone.then(|| {
            let settings = Button::new("microphone-settings", SETTINGS_LABEL)
                .on_click(|_, _, _| blank_mic::open_privacy_page());
            over(Notice::new("The microphone is off for Blank.").button(settings))
        });
        let too_long = self.too_long(cx).map(|(letters, most)| {
            div()
                .text_size(px(12.0))
                .text_color(cx.theme().colors.bad)
                .child(format!(
                    "{} of {} letters",
                    count(letters as u64),
                    count(most as u64)
                ))
        });
        let send = Button::new("send-message", "Send")
            .disabled(!self.can_send(cx))
            .on_click(cx.listener(|this, _, window, cx| {
                this.send(cx);
                if let Some(words) = &this.words {
                    let focus = words.focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }));
        let bottom = self.bottom(cx);
        let spoken = file.is_some_and(|file| matches!(file.kind, Kind::Voice(_)));
        let bottom = match spoken || recording.is_some() {
            true => bottom,
            false => bottom.child(self.tools(cx)),
        };
        let notice = self.notice(cx);
        let file = self.file(cx);
        self.frame(cx)
            .capture_action(cx.listener(Self::paste))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                if let Some(path) = paths.paths().first() {
                    this.take_file(path.clone(), None, cx);
                }
            }))
            .children(notice)
            .children(answers)
            .children(file)
            .children(recording)
            .children(refused)
            .children(no_microphone)
            .children(words)
            .child(bottom.children(too_long).child(send))
    }
}

/// A notice with the room around it that it has in the box.
fn over(notice: Notice) -> Div {
    div().mt(px(8.0)).mx(px(8.0)).mb(px(10.0)).child(notice)
}

impl Render for WriteBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.to().is_none() {
            return div();
        }
        if self.is_open() || self.without_template() {
            return self.open(window, cx);
        }
        self.closed(cx)
    }
}
