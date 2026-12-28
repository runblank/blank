//! The emails a record shows, and how its actions write new ones.

use blank_core::ActionEmail;
use blank_protocol::{MailOfAddresses, MailOfAddressesOf, MailParty, Mailbox};
use gpui::{Context, Entity, KeyBinding, actions};

use crate::mail_write::MailDraft;
use crate::sheet::SheetView;
use crate::store::Store;

/// How many threads show first.
const FIRST_PAGE: u32 = 5;

actions!(sheet_emails, [ToggleEmailRead, EmailsShowMore]);

/// The draft an action with `email` opens. Empty addresses are left out.
pub(crate) fn draft_of_email(email: &ActionEmail) -> MailDraft {
    let to = email.to.iter().filter_map(|raw| party_of(raw)).collect();
    MailDraft {
        to,
        subject: email.subject.clone(),
        text: email.text.clone(),
        ..MailDraft::default()
    }
}

/// One address as a draft holds it: `name <address>` or a plain address.
fn party_of(raw: &str) -> Option<MailParty> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((name, rest)) = raw.split_once('<') {
        let address = rest.trim().trim_end_matches('>').trim();
        if address.is_empty() {
            return None;
        }
        let name = name.trim().trim_matches('"').trim();
        return Some(MailParty {
            name: (!name.is_empty()).then(|| name.to_string()),
            address: address.to_string(),
        });
    }
    Some(MailParty {
        name: None,
        address: raw.to_string(),
    })
}

/// The record's email section as it stands now.
pub(crate) struct SheetEmails {
    /// The addresses of the record shown.
    addresses: Vec<String>,
    /// The mailbox as last seen, to tell when it changed.
    mailbox: Option<Mailbox>,
    /// Whether an answer for the record's addresses has arrived.
    loaded: bool,
    /// Whether a read is under way.
    loading: bool,
    /// The threads read so far.
    threads: Vec<blank_protocol::MailThreadLine>,
    /// How many threads the person has with these addresses.
    total: u64,
    /// Counts reads so an older answer is left out.
    generation: u64,
}

impl SheetEmails {
    /// A record with no emails read yet.
    pub(crate) fn new(_cx: &mut Context<SheetView>) -> Self {
        Self {
            addresses: Vec::new(),
            mailbox: None,
            loaded: false,
            loading: false,
            threads: Vec::new(),
            total: 0,
            generation: 0,
        }
    }

    /// Takes the record's addresses and the mailbox as they are now, reading again when
    /// the mailbox changed.
    pub(crate) fn sync(
        &mut self,
        addresses: Vec<String>,
        store: Option<Entity<Store>>,
        cx: &mut Context<SheetView>,
    ) {
        let addresses_changed = self.addresses != addresses;
        if addresses_changed {
            self.addresses = addresses;
            self.clear_data();
        }
        let Some(store) = store else {
            return;
        };
        let mailbox = store.read(cx).mailbox().cloned();
        let mailbox_changed = self.mailbox != mailbox;
        if mailbox_changed {
            self.mailbox = mailbox;
            if !matches!(self.mailbox, Some(Mailbox::Connected { .. })) {
                self.clear_data();
                return;
            }
        }
        let connected = matches!(self.mailbox, Some(Mailbox::Connected { .. }));
        if !connected || self.addresses.is_empty() {
            return;
        }
        if addresses_changed || mailbox_changed || (!self.loaded && !self.loading) {
            let limit = if addresses_changed {
                FIRST_PAGE
            } else {
                self.threads.len().max(FIRST_PAGE as usize) as u32
            };
            self.start_read(&store, 0, limit, false, cx);
        }
    }

    /// Forgets what was shown and stops applying answers on the way.
    fn clear_data(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.loaded = false;
        self.loading = false;
        self.threads.clear();
        self.total = 0;
    }

    /// Asks for one page of the record's threads.
    fn start_read(
        &mut self,
        store: &Entity<Store>,
        offset: u32,
        limit: u32,
        append: bool,
        cx: &mut Context<SheetView>,
    ) {
        if limit == 0 || self.addresses.is_empty() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let asked = MailOfAddressesOf {
            addresses: self.addresses.clone(),
            offset,
            limit,
        };
        let Some(task) = store.read(cx).mail_of_addresses(asked, cx) else {
            return;
        };
        self.loading = true;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |view, cx| {
                view.emails.finish_read(generation, append, result, cx)
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes one page of threads from the server.
    fn finish_read(
        &mut self,
        generation: u64,
        append: bool,
        result: anyhow::Result<MailOfAddresses>,
        cx: &mut Context<SheetView>,
    ) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        let Ok(page) = result else {
            cx.notify();
            return;
        };
        self.loaded = true;
        if append {
            let returned_none = page.threads.is_empty();
            for line in page.threads {
                if !self.threads.iter().any(|known| known.id == line.id) {
                    self.threads.push(line);
                }
            }
            let total = self.total.max(page.total).max(self.threads.len() as u64);
            self.total = if returned_none {
                self.threads.len() as u64
            } else {
                total
            };
        } else {
            self.total = page.total.max(page.threads.len() as u64);
            self.threads = page.threads;
        }
        cx.notify();
    }
}

/// Binds the keys of the record's email switch and `Show more`.
pub(crate) fn bind_keys(cx: &mut gpui::App) {
    cx.bind_keys([
        KeyBinding::new("space", ToggleEmailRead, Some("SheetEmailSwitch")),
        KeyBinding::new("enter", ToggleEmailRead, Some("SheetEmailSwitch")),
        KeyBinding::new("space", EmailsShowMore, Some("SheetEmailsMore")),
        KeyBinding::new("enter", EmailsShowMore, Some("SheetEmailsMore")),
    ]);
}
