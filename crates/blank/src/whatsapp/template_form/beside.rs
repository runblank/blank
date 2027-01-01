//! What the form has to know beside the template: whose phone shows it.

use blank_protocol::{Nothing, call, whatsapp::Account};
use blank_whatsapp::rules::address::COUNTRIES;
use gpui::Context;

use super::{TemplateForm, asking::ask};

#[derive(Default)]
pub struct Beside {
    /// The name customers see.
    pub business: String,
    /// The calling code of the business, such as 44, when the form knows that country.
    pub country: String,
}

impl TemplateForm {
    pub(super) fn read_business(&mut self, cx: &mut Context<Self>) {
        ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, account, cx| {
            if let Some(account) = account {
                this.beside.business = business_name(&account);
                this.beside.country = country_code(&account).unwrap_or_default().to_string();
                this.check();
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

/// The calling code of the first number, when the form knows its country.
pub fn country_code(account: &Account) -> Option<&'static str> {
    let phone = account.numbers.first()?.number.phone.strip_prefix('+')?;
    let codes = COUNTRIES.iter().map(|country| country.code);
    codes
        .filter(|code| phone.starts_with(code))
        .max_by_key(|code| code.len())
}
