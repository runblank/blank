//! From what somebody filled in in a flow to the row it became in the owner's list.

use blank_core::ListQuery;
use blank_protocol::{
    call,
    whatsapp::{FlowAnswersOf, ListOf},
};
use blank_whatsapp::FlowAnswers;
use gpui::Context;

use super::open_chat::OpenChat;
use crate::whatsapp::parts::ask;

/// How many answers of one person to one flow are looked through.
const ANSWERS: u64 = 200;

impl OpenChat {
    /// Opens the list these answers were added to, and marks their row there. `at` is when
    /// they came.
    pub(super) fn open_row(&mut self, answers: FlowAnswers, at: i64, cx: &mut Context<Self>) {
        let (Some(chat), Some(saved_in)) = (&self.chat, answers.saved_in) else {
            return;
        };
        let asked = FlowAnswersOf {
            flow: answers.flow,
            list: ListOf {
                find: ListQuery {
                    search: chat.phone.clone(),
                    ..ListQuery::default()
                },
                from: 0,
                count: ANSWERS,
            },
        };
        let (frame, chat) = (self.frame.clone(), chat.id.clone());
        let found =
            ask::<call::WhatsAppFlowAnswers, _>(&frame, asked, cx, move |this, page, cx| {
                let theirs = page.rows.into_iter().filter(|line| line.chat == chat);
                let line = theirs.min_by_key(|line| line.at.abs_diff(at));
                let saved = line.and_then(|line| line.saved);
                if let Some(row) = saved.filter(|row| row.name == saved_in) {
                    return this.frame.open_list(row.list, Some(row.key), cx);
                }
                // The flow saves its answers somewhere else by now, or its name has changed.
                let store = this.frame.store().map(|store| store.read(cx));
                let mut lists = store.iter().flat_map(|store| store.lists());
                let list = lists.find(|list| list.name == saved_in);
                if let Some(list) = list.map(|list| list.id.clone()) {
                    this.frame.open_list(list, None, cx);
                }
            });
        self.finding_row = found;
    }
}
