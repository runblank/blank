//! Flows, the forms that open inside WhatsApp: making them, publishing them, and what comes
//! of the answers.

use blank_db::WhatsAppFlow;
use blank_whatsapp::{Flow, FlowScreen};
use serde::Deserialize;

/// A flow as the form holds it.
pub(super) fn flow(row: &WhatsAppFlow) -> Flow {
    Flow {
        name: row.name.clone(),
        answers_go_to: row.answers_go_to.clone(),
        text: row.text.clone(),
        label: row.button.clone(),
        screens: screens(row),
    }
}

/// The screens of a flow, and none that can't be read.
pub(super) fn screens(row: &WhatsAppFlow) -> Vec<FlowScreen> {
    let screens = row.screens.iter();
    screens
        .filter_map(|screen| FlowScreen::deserialize(screen).ok())
        .collect()
}
