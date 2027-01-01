//! One product beside the list: what Meta says about it, and what people see of it.

use blank_protocol::{
    Nothing, call,
    whatsapp::{CatalogFrom, Part, ProductLine, ProductState, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::sizes::CORNER_CONTROL;
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::{
    picture::{product_files, product_picture},
    read_products::read_products,
    rows::{price, state_mark, stock},
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    chats::Files,
    parts::{Notice, NoticeSign, SIDE_PANEL_WIDTH, SidePanel, When, ask},
};

/// How large the picture is: as wide as the panel leaves it, and two thirds as high.
const PICTURE: (f32, f32) = (SIDE_PANEL_WIDTH - 41.0, (SIDE_PANEL_WIDTH - 41.0) / 1.5);

/// The side panel of one product.
pub struct ProductPanel {
    code: String,
    frame: Frame,
    product: Option<ProductLine>,
    /// Where the products come from.
    from: Option<CatalogFrom>,
    files: Entity<Files>,
    reading: Option<Task<()>>,
    reading_from: Option<Task<()>>,
    _files: Subscription,
}

impl ProductPanel {
    pub fn new(code: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = product_files(&frame, PICTURE.0, PICTURE.1, cx);
        let mut this = Self {
            code,
            frame,
            product: None,
            from: None,
            _files: cx.observe(&files, |_, _, cx| cx.notify()),
            files,
            reading: None,
            reading_from: None,
        };
        this.read(cx);
        this.read_from(cx);
        this
    }

    /// Reads the product. One that is gone closes the panel.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, codes) = (self.frame.clone(), vec![self.code.clone()]);
        self.reading = read_products(&frame, codes, cx, |this, products, cx| {
            this.product = products.into_iter().next();
            if this.product.is_none() {
                this.frame.close_side(cx);
            }
            cx.notify();
        });
    }

    fn read_from(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        let asked =
            ask::<call::WhatsAppCatalogSetup, _>(&frame, Nothing {}, cx, |this, now, cx| {
                this.from = now.map(|setup| setup.products);
                cx.notify();
            });
        self.reading_from = asked;
    }

    /// Says how Meta sees the product, where that needs more than a word.
    fn stands(&self, panel: SidePanel, product: &ProductLine, cx: &App) -> SidePanel {
        let day = When::at(product.changed_at).full_date();
        match product.state {
            ProductState::Shown => panel,
            ProductState::InReview => {
                let words = format!(
                    "Meta has been checking this product since {day}. People will see it once \
                     it's approved."
                );
                panel.notice(Notice::new(words).sign(NoticeSign::Clock))
            }
            ProductState::Rejected => {
                let why = product.why.as_deref();
                let why = why.unwrap_or("It may not follow Meta's Commerce Policy.");
                panel.reason(format!("Meta rejected this product on {day}. {why}"), cx)
            }
            ProductState::NotSent => match (missing(product), &self.from) {
                (Some(missing), Some(CatalogFrom::List { name, .. })) => {
                    let words = format!(
                        "This product has {missing}. Add it in {name} and Blank will send the \
                         product to Meta."
                    );
                    panel.notice(Notice::new(words))
                }
                _ => panel,
            },
        }
    }
}

/// What the product lacks to be sent to Meta.
fn missing(product: &ProductLine) -> Option<&'static str> {
    match (&product.picture, &product.price) {
        (None, None) => Some("no picture and no price"),
        (None, Some(_)) => Some("no picture"),
        (Some(_), None) => Some("no price"),
        (Some(_), Some(_)) => None,
    }
}

/// What is known of the product, each with its name before it.
fn facts(product: &ProductLine, cx: &App) -> Div {
    let price = product.price.as_ref().map(price);
    let price = div().child(price.unwrap_or_else(|| "None".into()));
    let facts: [(&str, Option<AnyElement>); 4] = [
        ("Price", Some(price.into_any_element())),
        (
            "In stock",
            product
                .in_stock
                .map(|left| stock(Some(left), cx).text_color(cx.theme().colors.ink))
                .map(Div::into_any_element),
        ),
        ("Code", Some(product.code.clone().into_any_element())),
        (
            "Description",
            (!product.description.is_empty())
                .then(|| product.description.clone().into_any_element()),
        ),
    ];
    let known = facts.into_iter();
    let (names, values): (Vec<_>, Vec<_>) = known
        .filter_map(|(name, value)| Some((div().child(name), div().child(value?))))
        .unzip();
    let column = || div().flex().flex_col().gap(px(6.0));
    div()
        .flex()
        .gap(px(20.0))
        .mt(px(14.0))
        .child(
            column()
                .flex_none()
                .text_color(cx.theme().colors.soft)
                .children(names),
        )
        .child(column().flex_1().min_w_0().children(values))
}

impl PlaceView for ProductPanel {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::Product { code } = place else {
            return false;
        };
        if self.code != *code {
            self.code = code.clone();
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Catalog) {
            self.read(cx);
            self.read_from(cx);
        }
    }
}

impl Render for ProductPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some(product) = self.product.clone() else {
            return SidePanel::new(SharedString::default(), close);
        };
        let panel = SidePanel::new(product.name.clone(), close).mark(state_mark(product.state));
        let panel = self.stands(panel, &product, cx);
        let picture = product_picture(
            &self.files,
            product.picture.as_ref(),
            PICTURE,
            CORNER_CONTROL,
            cx,
        );
        let body = div()
            .id("product-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.0))
            .py(px(14.0))
            .child(picture)
            .child(facts(&product, cx));
        panel.child(body)
    }
}
