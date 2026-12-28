//! The person's mailbox as the store knows it, and the calls that read and change it.

use blank_protocol::{Mailbox, Nothing, call};
use gpui::{App, AppContext, Context, Task};

use crate::store::Store;

/// What the store holds of the mailbox it belongs to.
#[derive(Default)]
pub(crate) struct MailState {
    /// The mailbox as the server last said. `None` until the server has said.
    mailbox: Option<Mailbox>,
    /// The ask for how the mailbox stands that is under way.
    reading: Option<Task<()>>,
}

impl MailState {
    /// Forgets the mailbox, so that nothing from another workspace or server stays shown.
    pub(crate) fn clear(&mut self) {
        self.mailbox = None;
        self.reading = None;
    }
}

impl Store {
    /// The person's mailbox as last heard from the server, or `None` until it has said.
    pub fn mailbox(&self) -> Option<&Mailbox> {
        self.mail_state.mailbox.as_ref()
    }

    /// How many threads in the person's mailbox have anything unread.
    pub fn mail_unread(&self) -> u64 {
        match self.mailbox() {
            Some(Mailbox::Connected { unread, .. }) => *unread,
            _ => 0,
        }
    }

    /// Takes how the mailbox stands, as the notice `mail` or a call says, and tells the
    /// windows when it changed.
    pub(crate) fn mail_changed(&mut self, mailbox: Mailbox, cx: &mut Context<Self>) {
        if self.mail_state.mailbox.as_ref() != Some(&mailbox) {
            self.mail_state.mailbox = Some(mailbox);
            cx.notify();
        }
    }

    /// Asks the server how the mailbox stands. Does nothing while the workspace is not
    /// open.
    pub(crate) fn read_mail(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.open_link().cloned() else {
            return;
        };
        let asked = link.call::<call::Mail>(Nothing {});
        self.mail_state.reading = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                store.mail_state.reading = None;
                if let Ok(mailbox) = result {
                    store.mail_changed(mailbox, cx);
                }
            })
            .ok();
        }));
    }

    /// Asks how the mailbox stands. `None` while the workspace is not open.
    pub fn mail(&self, cx: &App) -> Option<Task<anyhow::Result<Mailbox>>> {
        let asked = self.open_link()?.call::<call::Mail>(Nothing {});
        Some(cx.background_spawn(asked))
    }
}
