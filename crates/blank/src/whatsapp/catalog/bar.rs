//! What stands over the products: that some aren't in the catalog, the search field with the
//! filters, and how many products there are and where they come from.

use blank_protocol::whatsapp::CatalogFrom;
use blank_theme::ActiveTheme;
use blank_ui::Button;
use gpui::{App, Context, Div, FontWeight, Window, div, prelude::*, px};

use super::list::{ProductList, STATE};
use crate::whatsapp::{
    Frame,
    parts::{Notice, amount::count, filter_bar, list_count},
};

/// The room the line over the products needs without how many there are.
const LINE: f32 = 420.0;

/// Whether the workspace's list with this id is there for the person to open.
pub(super) fn can_open(frame: &Frame, list: &str, cx: &App) -> bool {
    let store = frame.store().map(|store| store.read(cx));
    store.is_some_and(|store| store.lists().iter().any(|known| known.id == list))
}

impl ProductList {
    /// Says that some products aren't in the catalog, until the filter shows how they stand.
    pub(super) fn notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let not_sent = self.setup.as_ref()?.not_sent;
        if not_sent == 0 || self.filters.read(cx).picked(STATE).is_some() {
            return None;
        }
        let words = match not_sent {
            1 => "1 product isn't in the catalog because it has no picture or price.".to_string(),
            many => format!(
                "{} products aren't in the catalog because they have no picture or price.",
                count(many)
            ),
        };
        let show = Button::new("show-not-sent", "Show them");
        let show = show.on_click(cx.listener(|this, _, _, cx| this.show_not_sent(cx)));
        let room = div().flex_none().mt(px(10.0)).ml(px(26.0)).mr(px(20.0));
        Some(room.mb(px(12.0)).child(Notice::new(words).button(show)))
    }

    pub(super) fn bar(&self, window: &Window, cx: &App) -> Div {
        let find = vec![self.find().clone().into_any_element()];
        let room = self.table.read(cx).width(window);
        filter_bar(find, &self.filters, self.count(cx), room, LINE)
    }

    /// How many products there are, and the list they come from. The line with the pages says
    /// how many too, and stands instead of it.
    fn count(&self, cx: &App) -> Option<Div> {
        let read = self.read.as_ref()?;
        if self.pages.read(cx).is_shown() {
            return None;
        }
        let many = match read.total == read.all {
            true => count(read.all),
            false => format!("{} of {}", count(read.total), count(read.all)),
        };
        let Some(setup) = &self.setup else {
            return Some(list_count(many, cx));
        };
        let words = list_count(format!("{many} from"), cx).flex().gap(px(4.0));
        Some(words.child(self.from(&setup.products, cx)))
    }

    /// The name of where the products come from. The workspace's own list opens with a click.
    fn from(&self, products: &CatalogFrom, cx: &App) -> Div {
        let (list, name) = match products {
            CatalogFrom::List { list, name, .. } => (list, name),
            CatalogFrom::Meta { name } => return div().child(name.clone()),
        };
        if !can_open(&self.frame, list, cx) {
            return div().child(name.clone());
        }
        let (frame, list) = (self.frame.clone(), list.clone());
        let link = div()
            .id("products-list")
            .cursor_pointer()
            .text_color(cx.theme().colors.wait)
            .font_weight(FontWeight::MEDIUM)
            .hover(|style| style.underline())
            .on_click(move |_, _, cx| frame.open_list(list.clone(), None, cx))
            .child(name.clone());
        div().child(link)
    }
}
