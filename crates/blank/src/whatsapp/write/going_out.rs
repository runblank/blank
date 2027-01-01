//! Messages on their way out of the box: what was written leaves the box at once, and comes
//! back when it is refused.

use blank_whatsapp::{Content, Refusal, SendMessage};
use gpui::Context;

use super::{
    drafts::Drafts,
    send::run,
    write_box::{Beside, WriteBox},
};

/// A message that left the box.
#[derive(Clone)]
pub(super) struct GoingOut {
    /// The chat it was written in, as its words are kept.
    key: String,
    to: String,
    from: String,
    text: String,
    beside: Beside,
}

impl WriteBox {
    /// Sends what stands in the box.
    pub(super) fn send(&mut self, cx: &mut Context<Self>) {
        if !self.can_send(cx) {
            return;
        }
        let text = self.text(cx).trim().to_string();
        let beside = std::mem::take(&mut self.beside);
        if let Some(going) = self.going_out(text, beside) {
            Drafts::keep(&going.key, "", cx);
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

    fn hand_out(&mut self, going: GoingOut, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let content = Content::Text {
            text: going.text.clone(),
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
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts a message that didn't go out back into the box of its chat, in front of what was
    /// written there since.
    fn take_back(&mut self, going: GoingOut, refused: Vec<Refusal>, cx: &mut Context<Self>) {
        let since = Drafts::of(&going.key, cx);
        let parts = [going.text, since];
        let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        Drafts::keep(&going.key, &parts.join("\n"), cx);
        let here = self.beside_of(&going.key);
        here.answers = here.answers.take().or(going.beside.answers);
        if self.key().as_ref() == Some(&going.key) {
            self.show_draft(cx);
            self.refused = refused;
        }
        cx.notify();
    }
}
