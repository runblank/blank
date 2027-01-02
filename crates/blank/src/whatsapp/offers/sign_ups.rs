//! What stands in the list of sign-up links.

use blank_protocol::{call, whatsapp::SignupLink};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{AnyElement, App, Div, IntoElement, div, prelude::*};

use crate::whatsapp::{
    Place,
    links::rows::{Kept, edited, in_one_line, line},
    parts::{
        ColumnWidth::{Fixed, Share},
        StateMark, StateTone, TableColumn,
        amount::count,
    },
};

/// The links where people sign up for offers.
pub struct SignUps;

/// Whether people can sign up through the link.
pub(super) fn stands(on: bool) -> StateMark {
    match on {
        true => StateMark::new(StateTone::Good, "On"),
        false => StateMark::new(StateTone::Still, "Off"),
    }
}

impl Kept for SignUps {
    type Row = SignupLink;
    type Call = call::WhatsAppSignupLinks;
    const EMPTY: &'static str = "No sign-up links yet.";

    fn columns(beside: bool) -> Vec<TableColumn> {
        let columns = [
            Some(TableColumn::new("name", "Name", Share(1.0)).at_least(150.0)),
            (!beside).then(|| {
                TableColumn::new("text", "Message", Share(1.5))
                    .at_least(120.0)
                    .goes(1)
            }),
            Some(TableColumn::new("is_on", "Status", Fixed(62.0)).goes(4)),
            Some(
                TableColumn::new("signed_up", "Signed up", Fixed(84.0))
                    .at_right()
                    .goes(3),
            ),
            Some(
                TableColumn::new("edited_at", "Last edited", Fixed(112.0))
                    .at_right()
                    .goes(2),
            ),
        ];
        let columns = columns.into_iter().flatten();
        columns.map(TableColumn::without_order).collect()
    }

    fn name(row: &SignupLink) -> &str {
        &row.name
    }

    fn panel(name: String) -> Place {
        Place::SignUpLink { name }
    }

    fn cells(row: &SignupLink, beside: bool, _searched: &str, cx: &App) -> Vec<AnyElement> {
        let message = line().text_color(cx.theme().colors.soft);
        let cells = [
            Some(line().text_name().child(row.name.clone())),
            (!beside).then(|| message.child(in_one_line(&row.sign_up_for))),
            Some(div().child(stands(row.on))),
            Some(div().child(count(row.signed_up))),
            Some(edited(row.edited_at, cx)),
        ];
        let cells = cells.into_iter().flatten();
        cells.map(Div::into_any_element).collect()
    }
}
