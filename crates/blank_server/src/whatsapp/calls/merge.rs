//! What a change makes of the settings for calls.

use blank_protocol::whatsapp::CallSettings;
use blank_whatsapp::SetCalls;

/// The settings as they will be. What is missing in the change stays as it is.
pub(super) fn merged(known: &CallSettings, with: &SetCalls) -> CallSettings {
    let mut now = known.clone();
    now.on = with.on.unwrap_or(known.on);
    now.offer_call_back = with.offer_call_back.unwrap_or(known.offer_call_back);
    now
}
