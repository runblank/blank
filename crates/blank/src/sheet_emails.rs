//! The emails a record shows, and how its actions write new ones.

use blank_core::ActionEmail;
use blank_protocol::MailParty;

use crate::mail_write::MailDraft;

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
