//! One call: it rings, somebody talks, and asking for it first.

pub mod ask_to_call;
pub mod bar;
pub mod button;
mod row;
pub mod stopped;

use super::parts::written_phone;

/// The name of somebody, or their phone number when only that is known.
pub(super) fn name(person: &str, phone: Option<&str>) -> String {
    match person {
        "" => phone.map(written_phone).unwrap_or_default(),
        person => person.to_string(),
    }
}
