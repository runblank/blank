//! The person's mailbox as the store knows it, and the calls that read and change it.

use blank_protocol::{
    GmailConnect, MailAiAddressOf, MailAttachmentFile, MailAttachmentOf, MailBeside, MailBesideOf,
    MailConnect, MailDeleteOf, MailMarkReadOf, MailOfAddresses, MailOfAddressesOf, MailReadByAiOf,
    MailSendOf, MailSent, MailThreadFound, MailThreadOf, MailThreadPage, MailThreadsOf, MailUrl,
    Mailbox, Nothing, OutlookBegin, OutlookFinish, call,
};
use gpui::{App, AppContext, Context, Task};

use crate::store::Store;

/// What the store holds of the mailbox it belongs to.
#[derive(Default)]
pub(crate) struct MailState {
    /// The mailbox as the server last said. `None` until the server has said.
    mailbox: Option<Mailbox>,
    /// Counts how often the server spoke of the mailbox. Emails can come and go while the
    /// mailbox itself stands as before.
    heard: u64,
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

    /// A count that moves each time the server says the person's emails changed.
    pub fn mail_heard(&self) -> u64 {
        self.mail_state.heard
    }

    /// How many threads in the person's mailbox have anything unread.
    pub fn mail_unread(&self) -> u64 {
        match self.mailbox() {
            Some(Mailbox::Connected { unread, .. }) => *unread,
            _ => 0,
        }
    }

    /// Takes how the mailbox stands, as the notice `mail` or a call says, and tells the
    /// windows.
    pub(crate) fn mail_changed(&mut self, mailbox: Mailbox, cx: &mut Context<Self>) {
        self.mail_state.mailbox = Some(mailbox);
        self.mail_state.heard = self.mail_state.heard.wrapping_add(1);
        cx.notify();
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

    /// Connects a Gmail mailbox with an app password. `None` while the workspace is not
    /// open.
    pub fn mail_connect_gmail(
        &self,
        asked: GmailConnect,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailConnect>>> {
        let call = self.open_link()?.call::<call::MailConnectGmail>(asked);
        Some(cx.background_spawn(call))
    }

    /// Begins connecting an Outlook mailbox through Microsoft sign-in. `None` while the
    /// workspace is not open.
    pub fn mail_outlook_begin(
        &self,
        asked: OutlookBegin,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailUrl>>> {
        let call = self.open_link()?.call::<call::MailOutlookBegin>(asked);
        Some(cx.background_spawn(call))
    }

    /// Ends connecting an Outlook mailbox with what the browser came back with. `None`
    /// while the workspace is not open.
    pub fn mail_outlook_finish(
        &self,
        asked: OutlookFinish,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailConnect>>> {
        let call = self.open_link()?.call::<call::MailOutlookFinish>(asked);
        Some(cx.background_spawn(call))
    }

    /// Disconnects the person's mailbox and takes their mail out of Blank. `None` while
    /// the workspace is not open.
    pub fn mail_disconnect(&self, cx: &App) -> Option<Task<anyhow::Result<Nothing>>> {
        let asked = self.open_link()?.call::<call::MailDisconnect>(Nothing {});
        Some(cx.background_spawn(asked))
    }

    /// Reads one page of the person's threads. `None` while the workspace is not open.
    pub fn mail_threads(
        &self,
        asked: MailThreadsOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailThreadPage>>> {
        let call = self.open_link()?.call::<call::MailThreads>(asked);
        Some(cx.background_spawn(call))
    }

    /// Reads one thread with all its emails. `None` while the workspace is not open.
    pub fn mail_thread(
        &self,
        asked: MailThreadOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailThreadFound>>> {
        let call = self.open_link()?.call::<call::MailThread>(asked);
        Some(cx.background_spawn(call))
    }

    /// Marks threads read or unread. `None` while the workspace is not open.
    pub fn mail_mark_read(
        &self,
        asked: MailMarkReadOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Nothing>>> {
        let call = self.open_link()?.call::<call::MailMarkRead>(asked);
        Some(cx.background_spawn(call))
    }

    /// Deletes threads, moving them to the provider's trash. `None` while the workspace
    /// is not open.
    pub fn mail_delete(
        &self,
        asked: MailDeleteOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Nothing>>> {
        let call = self.open_link()?.call::<call::MailDelete>(asked);
        Some(cx.background_spawn(call))
    }

    /// Sends an email and answers the thread it is in. `None` while the workspace is not
    /// open.
    pub fn mail_send(&self, asked: MailSendOf, cx: &App) -> Option<Task<anyhow::Result<MailSent>>> {
        let call = self.open_link()?.call::<call::MailSend>(asked);
        Some(cx.background_spawn(call))
    }

    /// Asks what stands beside one thread for the AI. `None` while the workspace is not
    /// open.
    pub fn mail_beside(
        &self,
        asked: MailBesideOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailBeside>>> {
        let call = self.open_link()?.call::<call::MailBeside>(asked);
        Some(cx.background_spawn(call))
    }

    /// Asks the AI to read the newest email of these threads now. `None` while the
    /// workspace is not open.
    pub fn mail_read_by_ai(
        &self,
        asked: MailReadByAiOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Nothing>>> {
        let call = self.open_link()?.call::<call::MailReadByAi>(asked);
        Some(cx.background_spawn(call))
    }

    /// Fetches one attachment's bytes. `None` while the workspace is not open.
    pub fn mail_attachment(
        &self,
        asked: MailAttachmentOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailAttachmentFile>>> {
        let call = self.open_link()?.call::<call::MailAttachment>(asked);
        Some(cx.background_spawn(call))
    }

    /// Reads the person's own threads with any of these addresses on an email. `None`
    /// while the workspace is not open.
    pub fn mail_of_addresses(
        &self,
        asked: MailOfAddressesOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<MailOfAddresses>>> {
        let call = self.open_link()?.call::<call::MailOfAddresses>(asked);
        Some(cx.background_spawn(call))
    }

    /// Turns one address on or off for the person's own mailbox. `None` while the
    /// workspace is not open.
    pub fn mail_ai_address(
        &self,
        asked: MailAiAddressOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Nothing>>> {
        let call = self.open_link()?.call::<call::MailAiAddress>(asked);
        Some(cx.background_spawn(call))
    }
}
