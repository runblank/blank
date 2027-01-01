use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_whatsapp::{FileRef, Flow, Product};
use gpui::{
    AnyElement, App, BoxShadow, Div, ElementId, FontWeight, Hsla, ImageSource, IntoElement,
    RenderOnce, SharedString, Stateful, Svg, Window, container_query, div, prelude::*, px, svg,
};

use super::{
    Said, Words,
    brush::{Brush, OnScreen, Pictures},
    colors,
    flow::{flow_screen, response_sent},
    offer::{SignUp, sign_up_sheet},
    page::{Page, page},
    touched::Touched,
    writing::{commands, questions, writing_box},
    zoom::{PHONE_HEIGHT, Zoom},
};
use crate::icons;

/// The width of the phone at its full size.
const PHONE_WIDTH: f32 = 268.0;

/// The thickness of the phone around its screen.
const EDGE: f32 = 7.0;

/// The height of the chat, from the head down to the bottom of the screen.
const CHAT_HEIGHT: f32 = 414.0;

/// WhatsApp's pattern behind a chat, already in the size and with the corners of the screen.
const WALLPAPER: &[u8] = include_bytes!("../../assets/whatsapp/wallpaper.svg");

/// A customer's phone with the chat of a business open in it. It fills the room it is given:
/// it stands in the middle at the top, at its full size or as much smaller as the height
/// asks for.
#[derive(IntoElement)]
pub struct Phone {
    id: ElementId,
    name: SharedString,
    letters: SharedString,
    said: Vec<Said>,
    words: Option<Words>,
    pictures: Option<Pictures>,
    catalog: Rc<[Product]>,
    page: Option<Page>,
    typed: SharedString,
    questions: Vec<SharedString>,
    /// The card that is brought into sight.
    card: Option<usize>,
    /// The commands of the business and what each does.
    commands: Vec<(SharedString, SharedString)>,
    /// What the group is for whose invite is open.
    joins: Option<SharedString>,
    sign_up: Option<SignUp>,
    flow: Option<Rc<Flow>>,
    /// The open screen of the flow and who is told to change it, when the phone doesn't
    /// decide itself.
    screen: Option<(Option<usize>, OnScreen)>,
}

impl Phone {
    /// The chat of the business `name`, whose picture is its `letters`.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        letters: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            letters: letters.into(),
            said: Vec::new(),
            words: None,
            pictures: None,
            catalog: Rc::new([]),
            page: None,
            typed: SharedString::default(),
            questions: Vec::new(),
            card: None,
            commands: Vec::new(),
            joins: None,
            sign_up: None,
            flow: None,
            screen: None,
        }
    }

    /// Adds what stands in the chat, from top to bottom.
    pub fn says<S: Into<Said>>(mut self, said: impl IntoIterator<Item = S>) -> Self {
        self.said.extend(said.into_iter().map(Into::into));
        self
    }

    /// How amounts and dates in the chat are written.
    pub fn words(mut self, words: Words) -> Self {
        self.words = Some(words);
        self
    }

    /// Where the pictures in the chat come from, after the places named before. An icon
    /// stands where there is none.
    pub fn pictures(
        mut self,
        pictures: impl Fn(&FileRef) -> Option<ImageSource> + 'static,
    ) -> Self {
        self.pictures = Some(match self.pictures.take() {
            Some(before) => Rc::new(move |file| before(file).or_else(|| pictures(file))),
            None => Rc::new(pictures),
        });
        self
    }

    /// The first products of the catalog, for a message that opens it.
    pub fn catalog(mut self, products: impl Into<Rc<[Product]>>) -> Self {
        self.catalog = products.into();
        self
    }

    /// Slides the cards of a message to the one at `place`, each time it is another one.
    pub fn card(mut self, place: usize) -> Self {
        self.card = Some(place);
        self
    }

    /// Shows something else than the chat.
    pub fn page(mut self, page: Page) -> Self {
        self.page = Some(page);
        self
    }

    /// Words that already stand in the box for writing.
    pub fn typed(mut self, words: impl Into<SharedString>) -> Self {
        self.typed = words.into();
        self
    }

    /// Questions a person can tap instead of writing.
    pub fn questions<S: Into<SharedString>>(
        mut self,
        questions: impl IntoIterator<Item = S>,
    ) -> Self {
        self.questions = questions.into_iter().map(Into::into).collect();
        self
    }

    /// Shows the commands of the business, as names without the slash and what each does.
    /// A slash stands in the box for writing.
    pub fn commands<S: Into<SharedString>>(
        mut self,
        commands: impl IntoIterator<Item = (S, S)>,
    ) -> Self {
        let commands = commands.into_iter();
        self.commands = commands
            .map(|(name, note)| (name.into(), note.into()))
            .collect();
        self.typed("/")
    }

    /// Opens the invite of the group whose link stands in the chat. `about` is what the
    /// group is for.
    pub fn joins(mut self, about: impl Into<SharedString>) -> Self {
        self.joins = Some(about.into());
        self
    }

    /// Opens the form in which a person signs up for offers.
    pub fn signs_up(mut self, form: SignUp) -> Self {
        self.sign_up = Some(form);
        self
    }

    /// The flow that opens from a button in the chat.
    pub fn flow(mut self, flow: impl Into<Rc<Flow>>) -> Self {
        self.flow = Some(flow.into());
        self
    }

    /// Opens the flow at `screen`, or shows the chat. `act` hears where a person goes from
    /// there and has to draw the phone again. Without it the phone keeps the screen itself.
    pub fn screen(
        mut self,
        screen: Option<usize>,
        act: impl Fn(Option<usize>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.screen = Some((screen, Rc::new(act)));
        self
    }

    /// The open screen of the flow.
    fn open_screen(&self, brush: &Brush, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let at = match &self.screen {
            Some((at, _)) => *at,
            None => brush.touched.read(cx).screen,
        };
        flow_screen(self.flow.as_ref()?, at?, brush, window, cx)
    }

    /// The sheet that is open without a tap in the chat.
    fn own_sheet(&self, brush: &Brush, cx: &App) -> Option<AnyElement> {
        if let Some(form) = &self.sign_up {
            let signed = brush.touched.read(cx).signed;
            return (!signed).then(|| sign_up_sheet(form, &self.letters, brush));
        }
        let about = self.joins.as_ref()?;
        let mut said = self.said.iter();
        said.find_map(|said| said.group_sheet(about, brush))
    }

    /// The phone at one size.
    fn frame(
        self,
        mut brush: Brush,
        shade: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let zoom = brush.zoom;
        let screen = self.open_screen(&brush, window, cx);
        let opened = brush.touched.read(cx).opened();
        let sheet = opened.and_then(|(message, card)| {
            brush.message = message;
            self.said.get(message)?.sheet(card, &brush)
        });
        let sheet = sheet.or_else(|| self.own_sheet(&brush, cx));
        let calls = self.page == Some(Page::Calling);
        let shown = match &self.page {
            Some(shown) => vec![page(shown, &self.name, &self.letters, &brush)],
            None => vec![
                self.head(zoom).into_any_element(),
                self.chat(brush, cx).into_any_element(),
            ],
        };
        div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .w(zoom.px(PHONE_WIDTH))
            .h(zoom.px(PHONE_HEIGHT))
            .child(
                div()
                    .absolute()
                    .inset(zoom.px(-1.0))
                    .rounded(zoom.px(39.0))
                    .bg(colors::frame_line())
                    .shadow(vec![
                        BoxShadow::new(px(0.0), zoom.px(10.0), shade).blur_radius(zoom.px(28.0)),
                    ]),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(zoom.px(38.0))
                    .bg(colors::frame()),
            )
            .text_color(colors::ink())
            .text_size(zoom.px(13.0))
            .line_height(zoom.px(20.0))
            .child(
                div()
                    .absolute()
                    .inset(zoom.px(EDGE))
                    .flex()
                    .flex_col()
                    .child(status_bar(calls, zoom))
                    .children(shown)
                    .children(sheet)
                    .children(screen),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(zoom.px(38.0))
                    .border(zoom.px(EDGE))
                    .border_color(colors::frame()),
            )
    }

    /// The head of the chat: back, the business, a video call and a call.
    fn head(&self, zoom: Zoom) -> Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(zoom.px(7.0))
            .h(zoom.px(46.0))
            .pl(zoom.px(5.0))
            .pr(zoom.px(10.0))
            .bg(colors::paper())
            .border_b(zoom.px(1.0))
            .border_color(colors::line())
            .child(icon(icons::CHEVRON_LEFT, 18.0, colors::head_icon(), zoom))
            .child(letters(self.letters.clone(), 30.0, 11.0, zoom))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(zoom.px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.name.clone()),
            )
            .child(icon(icons::VIDEO, 18.0, colors::head_icon(), zoom))
            .child(icon(icons::PHONE, 16.0, colors::head_icon(), zoom).ml(zoom.px(5.0)))
    }

    /// The chat on its wallpaper, with the box for writing over its lower end.
    fn chat(&self, mut brush: Brush, cx: &mut App) -> Div {
        let zoom = brush.zoom;
        let mut said = Vec::new();
        for (message, one) in self.said.iter().enumerate() {
            brush.message = message;
            said.extend(one.draw(&brush, cx));
        }
        if brush.touched.read(cx).answered {
            said.push(response_sent(&brush));
        }
        if !self.questions.is_empty() {
            said.push(questions(&self.questions, zoom).into_any_element());
        }
        if !self.commands.is_empty() {
            said.push(commands(&self.commands, zoom).into_any_element());
        }
        div()
            .relative()
            .flex_none()
            .h(zoom.px(CHAT_HEIGHT))
            .rounded_b(zoom.px(31.0))
            .bg(colors::wallpaper())
            .child(
                svg()
                    .data(WALLPAPER)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .text_color(colors::paper().opacity(0.48)),
            )
            .child(
                div()
                    .id("chat")
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(zoom.px(6.0))
                    .pt(zoom.px(12.0))
                    .px(zoom.px(10.0))
                    .pb(zoom.px(58.0))
                    .children(said),
            )
            .child(writing_box(&self.typed, zoom))
    }
}

impl RenderOnce for Phone {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shade = cx.theme().colors.shade;
        let touched = window.use_keyed_state(self.id.clone(), cx, |_, _| Touched::default());
        touched.update(cx, |touched, _| {
            touched.show(&self.said, self.sign_up.as_ref());
            touched.bring(self.card);
        });
        container_query(move |room, window, cx| {
            let brush = Brush {
                zoom: Zoom::to_fit(room.height),
                business: self.name.clone(),
                words: self.words,
                pictures: self.pictures.clone(),
                catalog: self.catalog.clone(),
                flow: self.flow.clone(),
                on_screen: self.screen.as_ref().map(|(_, act)| act.clone()),
                touched: touched.clone(),
                message: 0,
            };
            div()
                .size_full()
                .flex()
                .justify_center()
                .items_start()
                .child(self.frame(brush, shade, window, cx))
        })
    }
}

/// The time and the battery at the top of the screen, beside the camera. It is dark during a
/// call.
fn status_bar(calls: bool, zoom: Zoom) -> Div {
    let (ground, ink) = if calls {
        (colors::call_ground(), colors::paper())
    } else {
        (colors::paper(), colors::ink())
    };
    div()
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .h(zoom.px(26.0))
        .pt(zoom.px(3.0))
        .px(zoom.px(20.0))
        .rounded_t(zoom.px(31.0))
        .bg(ground)
        .text_color(ink)
        .text_size(zoom.px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child("11:59")
        .child(
            div()
                .w(zoom.px(19.0))
                .h(zoom.px(9.0))
                .p(zoom.px(1.0))
                .border(zoom.px(1.0))
                .border_color(colors::battery())
                .rounded(zoom.px(3.0))
                .child(
                    div()
                        .w(zoom.px(11.4))
                        .h_full()
                        .rounded(zoom.px(1.0))
                        .bg(colors::ink()),
                ),
        )
        .child(
            div()
                .absolute()
                .top(zoom.px(8.0))
                .left(zoom.px(98.0))
                .w(zoom.px(58.0))
                .h(zoom.px(15.0))
                .rounded(zoom.px(9.0))
                .bg(colors::frame()),
        )
}

/// A business's letters in their round, `size` across, in letters of `text`.
pub(super) fn letters(letters: SharedString, size: f32, text: f32, zoom: Zoom) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(zoom.px(size))
        .rounded_full()
        .bg(colors::letters_fill())
        .text_color(colors::letters())
        .text_size(zoom.px(text))
        .font_weight(FontWeight(650.0))
        .child(letters)
}

/// An icon of the phone, `size` across.
pub(super) fn icon(drawing: &[u8], size: f32, color: Hsla, zoom: Zoom) -> Svg {
    svg()
        .data(drawing)
        .flex_none()
        .size(zoom.px(size))
        .text_color(color)
}
