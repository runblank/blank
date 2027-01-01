//! Choosing products: what opens under a button, with a search line and the products below it.

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::{
    call,
    whatsapp::{ListOf, Listed, ProductLine, ProductState},
};
use blank_theme::ActiveTheme;
use blank_ui::{TextInput, TextInputEvent};
use blank_whatsapp::Product;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, EventEmitter, Focusable, IntoElement, MouseDownEvent,
    Pixels, Point, Render, SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    picture::row_picture,
    read_products::{is_sold_out, shown},
    rows::{SOLD_OUT, price, state_word},
};
use crate::whatsapp::{
    Frame,
    chats::Files,
    parts::{ask, find_box, found, popup_frame, popup_line, popup_under, pressed_at},
};

/// How many products are shown at once.
const AT_ONCE: u64 = 50;

const WIDTH: f32 = 344.0;
const LIST_HEIGHT: f32 = 290.0;
const ROW_HEIGHT: f32 = 38.0;

/// These products were chosen, in the order somebody took them.
pub struct ProductsChosen(pub Vec<Product>);

/// The products to choose from. Put it beside its button, in a box that is `relative()`, and
/// call [`ProductPicker::toggle`] from the button.
pub struct ProductPicker {
    frame: Frame,
    files: Entity<Files>,
    /// How high the button is.
    under: f32,
    open: bool,
    search: Entity<TextInput>,
    /// What is found for the words in the search line, once that is read.
    found: Option<Listed<ProductLine>>,
    reading: Option<Task<()>>,
    /// Where the press was that closed it, so that the same press doesn't open it again.
    closed_by: Option<Point<Pixels>>,
    _heard: [Subscription; 2],
}

impl EventEmitter<ProductsChosen> for ProductPicker {}

impl ProductPicker {
    /// Closed, under a button `under` high. `files` hands out the small pictures.
    pub fn new(
        frame: Frame,
        files: Entity<Files>,
        under: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::new(window, cx).with_placeholder("Search products"));
        let typed = cx.subscribe(&search, |this, _, event, cx| {
            if matches!(event, TextInputEvent::Changed) && this.open {
                this.read(cx);
            }
        });
        let drawn = cx.observe(&files, |_, _, cx| cx.notify());
        Self {
            frame,
            files,
            under,
            open: false,
            search,
            found: None,
            reading: None,
            closed_by: None,
            _heard: [typed, drawn],
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens it, or closes it when it is open.
    pub fn toggle(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = self.closed_by.take();
        if self.open || press.is_some_and(|press| pressed_at(click) == Some(press)) {
            self.close(cx);
            return;
        }
        self.found = None;
        self.search.update(cx, |search, cx| search.clear(cx));
        self.open = true;
        self.read(cx);
        window.focus(&self.search.focus_handle(cx), cx);
    }

    /// Closes it. Returns whether it was open.
    pub fn close(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        std::mem::take(&mut self.open)
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let typed = self.search.read(cx).text().trim().to_string();
        // What Meta doesn't have can't be in a message.
        let at_meta = ["shown", "in review", "rejected"].map(str::to_string);
        let asked = ListOf {
            find: ListQuery {
                sort: Some(SortBy {
                    column: "code".to_string(),
                    descending: false,
                }),
                search: (!typed.is_empty()).then_some(typed),
                filters: vec![Filter {
                    column: "state".to_string(),
                    keep: at_meta.into(),
                    from: None,
                    to: None,
                }],
            },
            from: 0,
            count: AT_ONCE,
        };
        let came = |this: &mut Self, found, cx: &mut Context<Self>| {
            this.found = Some(found);
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppCatalog, _>(&self.frame, asked, cx, came);
        cx.notify();
    }

    fn rows(&self) -> &[ProductLine] {
        self.found.as_ref().map_or(&[], |found| &found.rows)
    }

    fn take(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows().get(at).filter(|row| can_sell(row)) else {
            return;
        };
        let product = shown(row);
        self.close(cx);
        cx.emit(ProductsChosen(vec![product]));
    }

    fn pressed_outside(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.closed_by = Some(event.position);
        self.close(cx);
    }

    fn row(&self, at: usize, product: &ProductLine, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let can_take = can_sell(product);
        let says: SharedString = match (product.state, &product.price) {
            (ProductState::Shown, _) if is_sold_out(product) => SOLD_OUT.into(),
            (ProductState::Shown, Some(costs)) => price(costs),
            (ProductState::Shown, None) => SharedString::default(),
            (state, _) => state_word(state).into(),
        };
        let typed = self.search.read(cx).text().trim().to_string();
        let name = div().flex_1().min_w_0().truncate();
        let picture = row_picture(&self.files, product.picture.as_ref(), cx);
        let quiet = if can_take { colors.soft } else { colors.off };
        let what = [
            picture.when(!can_take, |this| this.opacity(0.45)),
            name.child(found(product.name.clone(), &typed, cx)),
            div().flex_none().text_color(quiet).child(says),
        ];
        if !can_take {
            return div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(9.0))
                .h(px(ROW_HEIGHT))
                .px(px(9.0))
                .text_color(colors.off)
                .children(what)
                .into_any_element();
        }
        popup_line(("product", at), false, cx)
            .h(px(ROW_HEIGHT))
            .children(what)
            .on_click(cx.listener(move |this, _, _, cx| this.take(at, cx)))
            .into_any_element()
    }
}

/// Whether a message can show the product: people see it, and some are left.
pub fn can_sell(product: &ProductLine) -> bool {
    product.state == ProductState::Shown && !is_sold_out(product)
}

impl Render for ProductPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let products = self.rows().to_vec();
        let rows: Vec<AnyElement> = products
            .iter()
            .enumerate()
            .map(|(at, product)| self.row(at, product, cx))
            .collect();
        let search = find_box(&self.search, cx);
        let frame = popup_frame(cx)
            .id("product-picker")
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .p(px(4.0))
            .child(search.flex_none().mx(px(2.0)).mt(px(2.0)).mb(px(5.0)))
            .child(
                div()
                    .id("products")
                    .flex()
                    .flex_col()
                    .max_h(px(LIST_HEIGHT))
                    .overflow_y_scroll()
                    .children(rows),
            );
        popup_under(self.under, frame).into_any_element()
    }
}
