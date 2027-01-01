//! What the form has to know beside the template: whose phone shows it.

use blank_protocol::{Nothing, call, whatsapp::Account};
use gpui::Context;

use super::{TemplateForm, asking::ask};

#[derive(Default)]
pub struct Beside {
    /// The name customers see.
    pub business: String,
}

impl TemplateForm {
    pub(super) fn read_business(&mut self, cx: &mut Context<Self>) {
        ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, account, cx| {
            if let Some(account) = account {
                this.beside.business = business_name(&account);
                cx.notify();
            }
        });
    }
}

/// The name customers see above a chat: that of the first number, or else the one at Meta.
pub fn business_name(account: &Account) -> String {
    let mut shown = account
        .numbers
        .iter()
        .filter_map(|it| it.shown_name.as_ref());
    shown.next().unwrap_or(&account.business).clone()
}
