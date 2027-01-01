//! Choosing products: what opens under a button, with a search line and the products below it.

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::{
    call,
    whatsapp::{ListOf, Listed, ProductLine, ProductState},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextInput, TextInputEvent};
use blank_whatsapp::Product;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, MouseDownEvent, Pixels, Point, Render, ScrollHandle, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    picture::row_picture,
    read_products::{is_sold_out, shown},
    rows::{SOLD_OUT, price, state_word},
};
use crate::{
    actions::Dismiss,
    whatsapp::{
        Frame,
        chats::Files,
        parts::{
            amount::count, ask, find_box, found, popup_frame, popup_line, popup_under, pressed_at,
            tick_mark,
        },
    },
};

/// How many products are shown at once.
const AT_ONCE: u64 = 50;

const WIDTH: f32 = 344.0;
const LIST_HEIGHT: f32 = 290.0;
const ROW_HEIGHT: f32 = 38.0;

/// These products were chosen, in the order somebody took them.
pub struct ProductsChosen(pub Vec<Product>);

/// How many products can be chosen together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Many {
    pub least: usize,
    /// Missing when there is no end to it.
    pub most: Option<usize>,
}

/// The products to choose from. Put it beside its button, in a box that is `relative()`, and
/// call [`ProductPicker::toggle`] from the button.
pub struct ProductPicker {
    frame: Frame,
    files: Entity<Files>,
    /// How high the button is.
    under: f32,
    /// Missing when the first one that is taken closes it.
    many: Option<Many>,
    open: bool,
    search: Entity<TextInput>,
    /// What is found for the words in the search line, once that is read.
    found: Option<Listed<ProductLine>>,
    reading: Option<Task<()>>,
    chosen: Vec<Product>,
    /// The row the keys are on.
    lit: Option<usize>,
    scroll: ScrollHandle,
    /// What held the keys before it opened. They go back there when it closes.
    before: Option<FocusHandle>,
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
        let typed = cx.subscribe(&search, |this, _, event, cx| match event {
            TextInputEvent::Changed if this.open => this.read(cx),
            TextInputEvent::Changed => {}
            TextInputEvent::Submitted(_) => this.take_lit(cx),
        });
        let drawn = cx.observe(&files, |_, _, cx| cx.notify());
        Self {
            frame,
            files,
            under,
            many: None,
            open: false,
            search,
            found: None,
            reading: None,
            chosen: Vec::new(),
            lit: None,
            scroll: ScrollHandle::new(),
            before: None,
            closed_by: None,
            _heard: [typed, drawn],
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens it with these products chosen, or closes it when it is open.
    pub fn toggle(
        &mut self,
        chosen: Vec<Product>,
        many: Option<Many>,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let press = self.closed_by.take();
        if self.open || press.is_some_and(|press| pressed_at(click) == Some(press)) {
            self.close(cx);
            return;
        }
        self.many = many;
        self.chosen = chosen;
        self.found = None;
        self.search.update(cx, |search, cx| search.clear(cx));
        self.open = true;
        self.read(cx);
        self.before = window.focused(cx);
        window.focus(&self.search.focus_handle(cx), cx);
    }

    /// Gives the keys back, unless somebody clicked into something else meanwhile.
    fn give_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.search.focus_handle(cx).is_focused(window);
        if let Some(before) = self.before.take().filter(|_| held) {
            window.focus(&before, cx);
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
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
            let typed = !this.search.read(cx).is_empty();
            this.lit = typed.then(|| this.takeable().first().copied()).flatten();
            this.scroll.scroll_to_item(0);
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppCatalog, _>(&self.frame, asked, cx, came);
        cx.notify();
    }

    fn rows(&self) -> &[ProductLine] {
        self.found.as_ref().map_or(&[], |found| &found.rows)
    }

    fn is_chosen(&self, product: &ProductLine) -> bool {
        self.chosen.iter().any(|it| it.code == product.code)
    }

    fn can_take(&self, product: &ProductLine) -> bool {
        let most = self.many.and_then(|many| many.most);
        let full = most.is_some_and(|most| self.chosen.len() >= most);
        can_sell(product) && (!full || self.is_chosen(product))
    }

    /// The places of the rows that can be taken.
    fn takeable(&self) -> Vec<usize> {
        let rows = self.rows().iter().enumerate();
        rows.filter(|(_, row)| self.can_take(row))
            .map(|(at, _)| at)
            .collect()
    }

    fn take_lit(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.lit {
            self.take(at, cx);
        }
    }

    fn take(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows().get(at).filter(|row| self.can_take(row)) else {
            return;
        };
        let product = shown(row);
        if self.many.is_none() {
            self.chosen = vec![product];
            return self.done(cx);
        }
        match self.chosen.iter().position(|it| it.code == product.code) {
            Some(place) => {
                self.chosen.remove(place);
            }
            None => self.chosen.push(product),
        }
        cx.notify();
    }

    fn done(&mut self, cx: &mut Context<Self>) {
        self.close(cx);
        cx.emit(ProductsChosen(std::mem::take(&mut self.chosen)));
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let places = self.takeable();
        let last = places.len().saturating_sub(1);
        let now = self
            .lit
            .and_then(|lit| places.iter().position(|at| *at == lit));
        let next = match event.keystroke.key.as_str() {
            // The search line keeps the key for itself once something is typed.
            "enter" => {
                self.take_lit(cx);
                cx.stop_propagation();
                return;
            }
            "down" => now.map_or(0, |now| (now + 1).min(last)),
            "up" => now.map_or(last, |now| now.saturating_sub(1)),
            _ => return,
        };
        self.lit = places.get(next).copied();
        if let Some(lit) = self.lit {
            self.scroll.scroll_to_item(lit);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn pressed_outside(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.closed_by = Some(event.position);
        self.close(cx);
    }

    fn row(&self, at: usize, product: &ProductLine, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let (chosen, can_take) = (self.is_chosen(product), self.can_take(product));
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
            self.many.map(|_| tick_mark(chosen, cx)),
            Some(picture.when(!can_take, |this| this.opacity(0.45))),
            Some(name.child(found(product.name.clone(), &typed, cx))),
            Some(div().flex_none().text_color(quiet).child(says)),
        ];
        let what = what.into_iter().flatten();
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
        popup_line(("product", at), self.lit == Some(at), cx)
            .h(px(ROW_HEIGHT))
            .when(chosen && self.many.is_none(), |this| this.bg(colors.pick))
            .children(what)
            .on_click(cx.listener(move |this, _, _, cx| this.take(at, cx)))
            .into_any_element()
    }

    /// What stands under the rows when they aren't all there is.
    fn rest(&self) -> Option<String> {
        let found = self.found.as_ref()?;
        if found.rows.is_empty() {
            return Some("Nothing found.".to_string());
        }
        let all = count(found.total);
        (found.total > AT_ONCE)
            .then(|| format!("Showing {AT_ONCE} of {all}. Search to find the rest."))
    }

    /// How many are chosen, and the button that takes them.
    fn footer(&self, many: Many, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let chosen = self.chosen.len();
        let words = match many.most {
            Some(most) => format!("{chosen} of {most}"),
            None => chosen.to_string(),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .mt(px(4.0))
            .pt(px(6.0))
            .pr(px(4.0))
            .pb(px(2.0))
            .pl(px(9.0))
            .border_t_1()
            .border_color(colors.line)
            .child(div().flex_1().text_color(colors.soft).child(words))
            .child(
                Button::new("products-chosen", "Done")
                    .disabled(chosen < many.least)
                    .on_click(cx.listener(|this, _, _, cx| this.done(cx))),
            )
    }
}

/// Whether a message can show the product: people see it, and some are left.
pub fn can_sell(product: &ProductLine) -> bool {
    product.state == ProductState::Shown && !is_sold_out(product)
}

impl Render for ProductPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            self.give_back(window, cx);
            return div().into_any_element();
        }
        let products = self.rows().to_vec();
        let rows: Vec<AnyElement> = products
            .iter()
            .enumerate()
            .map(|(at, product)| self.row(at, product, cx))
            .collect();
        let rest = self.rest().map(|rest| {
            let rest = div().p(px(9.0)).child(rest);
            rest.text_color(cx.theme().colors.soft)
        });
        let footer = self.many.map(|many| self.footer(many, cx));
        let search = find_box(&self.search, cx);
        let frame = popup_frame(cx)
            .id("product-picker")
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(cx)))
            .on_key_down(cx.listener(Self::key_down))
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
                    .track_scroll(&self.scroll)
                    .children(rows)
                    .children(rest),
            )
            .children(footer);
        popup_under(self.under, frame).into_any_element()
    }
}
