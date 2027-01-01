//! Reading one link or one greeting by its name, for its side panel and its form.

use blank_core::{Filter, ListQuery};
use blank_protocol::{Nothing, call, whatsapp::ListOf};
use gpui::{Context, Task};

use super::rows::Kept;
use crate::whatsapp::{Frame, parts::ask, template_form::beside::business_name};

/// Reads the row of `name`. `then` hears it, or nothing when there is none of this name any
/// more, as long as the task is kept.
pub fn read_one<K: Kept, V: 'static>(
    frame: &Frame,
    name: &str,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Option<K::Row>, &mut Context<V>) + 'static,
) -> Option<Task<()>> {
    let by_name = Filter {
        column: "name".to_string(),
        keep: vec![name.to_string()],
        from: None,
        to: None,
    };
    let asked = ListOf {
        find: ListQuery {
            sort: None,
            search: None,
            filters: vec![by_name],
        },
        from: 0,
        count: 1,
    };
    ask::<K::Call, _>(frame, asked, cx, |this, read, cx| {
        then(this, read.rows.into_iter().next(), cx);
    })
}

/// Reads the name customers see above a chat with `number`, or with the first number. `then`
/// hears it, as long as the task is kept.
pub fn read_shown_name<V: 'static>(
    frame: &Frame,
    number: Option<String>,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, String, &mut Context<V>) + 'static,
) -> Option<Task<()>> {
    ask::<call::WhatsAppAccount, _>(frame, Nothing {}, cx, move |this, account, cx| {
        if let Some(account) = account {
            let mut numbers = account.numbers.iter();
            let found = numbers.find(|it| Some(&it.number.name) == number.as_ref());
            let shown = found.and_then(|it| it.shown_name.clone());
            then(this, shown.unwrap_or_else(|| business_name(&account)), cx);
        }
    })
}
