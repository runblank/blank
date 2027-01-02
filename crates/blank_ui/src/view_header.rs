use blank_theme::ActiveTheme;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, Hsla, IntoElement, Pixels, RenderOnce,
    ScrollHandle, SharedString, TextRun, Window, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};

use crate::TextStyles;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

// Boxes line up by their edges, not by the text inside them, so smaller text beside
// larger text needs a lift to share its baseline. In the system UI font a baseline sits
// (line height / 2 - 0.369 x size) above the bottom of its line.

/// Lifts 13 px text in an 18 px line onto the baseline of the 20 px title in its 26 px line.
const SCOPE_LIFT: f32 = 1.42;

/// Lifts 12 px text in a 16 px line onto the baseline of 13 px text in an 18 px line.
const COUNT_LIFT: f32 = 0.63;

/// A line of context that needs more room than this may be cut short. A shorter one shows whole
/// or not at all, because half a figure says something wrong.
const ASIDE_LEAST: f32 = 160.0;

/// How wide the edge is at which processes that are cut off fade out.
const FADE: f32 = 28.0;

/// Where the processes of a header are scrolled to, and the one they were last brought into
/// sight for.
#[derive(Default)]
struct ScopeScroll {
    scroll: ScrollHandle,
    stood: Option<(SharedString, usize)>,
}

/// The header at the top of a view: its title in large type, beside it one line of context,
/// the processes the view is split into in the tab look, and at the far end a field and an
/// action.
#[derive(IntoElement)]
pub struct ViewHeader {
    title: SharedString,
    scopes: Vec<HeaderScope>,
    views: Vec<HeaderScope>,
    aside: Option<SharedString>,
    field: Option<AnyElement>,
    action: Option<AnyElement>,
}

impl ViewHeader {
    /// Creates a new view header with the given title.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            scopes: Vec::new(),
            views: Vec::new(),
            aside: None,
            field: None,
            action: None,
        }
    }

    /// Appends one of the processes the view is split into.
    pub fn scope(mut self, scope: HeaderScope) -> Self {
        self.scopes.push(scope);
        self
    }

    /// Appends one of the saved views offered beside the processes.
    pub fn view(mut self, view: HeaderScope) -> Self {
        self.views.push(view);
        self
    }

    /// One line of context beside the title: the day, or what a list adds up to.
    pub fn aside(mut self, aside: impl Into<SharedString>) -> Self {
        self.aside = Some(aside.into());
        self
    }

    /// A control at the far end of the header, before the action.
    pub fn field(mut self, field: impl IntoElement) -> Self {
        self.field = Some(field.into_any_element());
        self
    }

    /// An action at the far end of the header, 12 after the field.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for ViewHeader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let ViewHeader {
            title,
            scopes,
            views,
            aside,
            field,
            action,
        } = self;
        let has_scopes = !scopes.is_empty();
        let has_views = !views.is_empty();
        let has_end = field.is_some() || action.is_some();

        let state = window.use_keyed_state("view-header-scopes", cx, |_, _| ScopeScroll::default());
        // A line stands between the processes and the views, and counts as one of them.
        let scope = scopes.iter().position(|scope| scope.chosen);
        let view = views.iter().position(|view| view.chosen);
        let before_views = scopes.len() + usize::from(has_scopes);
        let chosen = scope.or(view.map(|at| at + before_views));
        let stands = chosen.map(|at| (title.clone(), at));
        let scroll = state.read(cx).scroll.clone();
        if state.read(cx).stood != stands {
            if let Some(at) = chosen {
                scroll.scroll_to_item(at);
            }
            state.update(cx, |state, _| state.stood = stands);
        }

        div()
            .flex()
            .flex_row()
            .items_end()
            .gap(px(20.0))
            .pt(px(16.0))
            .pl(px(26.0))
            .pr(px(16.0))
            .pb(px(12.0))
            .child(
                div()
                    .flex_none()
                    .text_title()
                    .text_color(colors.ink)
                    .whitespace_nowrap()
                    .child(title),
            )
            .when_some(aside, |this, aside| {
                let wide = aside_width(&aside, window);
                // Where the words don't fit beside the empty start of their line, they wrap
                // onto a second line, which doesn't show.
                this.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .flex_basis(wide)
                        .flex_shrink(1000.0)
                        .min_w_0()
                        .h(px(18.0 + SCOPE_LIFT))
                        .overflow_hidden()
                        // 12 px from the title, where the rest of the header keeps 20.
                        .ml(px(-8.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child(div().flex_none().h_full())
                        .child(
                            div()
                                .flex_grow(1.0)
                                .flex_shrink(0.0)
                                .flex_basis(wide.min(px(ASIDE_LEAST)))
                                .min_w_0()
                                .truncate()
                                .child(aside),
                        ),
                )
            })
            .when(has_scopes || has_views, |this| {
                let strip = div()
                    .id("view-header-scopes")
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap(px(22.0))
                    .overflow_x_scroll()
                    .track_scroll(&scroll)
                    .pb(px(SCOPE_LIFT))
                    .children(scopes)
                    .when(has_scopes && has_views, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .h(px(18.0))
                                .child(div().w(px(1.0)).h(px(16.0)).bg(colors.line)),
                        )
                    })
                    .children(views);
                this.child(
                    div()
                        .relative()
                        .min_w_0()
                        .child(strip)
                        .child(fades(scroll, colors.bg)),
                )
            })
            .when(has_end, |this| {
                this.child(
                    div()
                        .ml_auto()
                        .flex()
                        .flex_none()
                        .flex_row()
                        .items_end()
                        .gap(px(12.0))
                        .when_some(field, |this, field| this.child(field))
                        .when_some(action, |this, action| this.child(action)),
                )
            })
    }
}

/// How wide the line of context is when all of it shows.
fn aside_width(aside: &SharedString, window: &Window) -> Pixels {
    let run = TextRun {
        len: aside.len(),
        font: window.text_style().font(),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = window.text_system();
    let line = text.shape_line(aside.clone(), px(13.0), &[run], None);
    line.width().ceil() + px(1.0)
}

/// A layer over the processes that lets those fade into the ground that are cut off.
fn fades(scroll: ScrollHandle, ground: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |strip: Bounds<Pixels>, _, window, _| {
            let (at, most) = (scroll.offset().x, scroll.max_offset().x);
            let edge = |angle, left| {
                let clear = linear_color_stop(ground.opacity(0.0), 0.0);
                let full = linear_color_stop(ground, 1.0);
                let bounds = Bounds {
                    origin: point(left, strip.top()),
                    size: size(px(FADE), strip.size.height),
                };
                fill(bounds, linear_gradient(angle, clear, full))
            };
            if at < px(-0.5) {
                window.paint_quad(edge(270.0, strip.left()));
            }
            if -at < most - px(0.5) {
                window.paint_quad(edge(90.0, strip.right() - px(FADE)));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// One of the processes a view is split into, as its header offers it.
#[derive(IntoElement)]
pub struct HeaderScope {
    id: ElementId,
    label: SharedString,
    count: Option<SharedString>,
    note: Option<SharedString>,
    chosen: bool,
    on_click: Option<ClickHandler>,
}

impl HeaderScope {
    /// Creates a new process with an element ID and its name.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            count: None,
            note: None,
            chosen: false,
            on_click: None,
        }
    }

    /// The small number after the name.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    /// A quiet word after the name, such as `changed`.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Marks the process whose rows are shown.
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    /// Registers a click handler for the process.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for HeaderScope {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let HeaderScope {
            id,
            label,
            count,
            note,
            chosen,
            on_click,
        } = self;
        let text_color = if chosen { colors.ink } else { colors.soft };

        div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .gap(px(4.0))
            .whitespace_nowrap()
            .text_color(text_color)
            .cursor_pointer()
            .hover(move |style| style.text_color(colors.ink))
            .when_some(on_click, |this, handler| {
                this.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .child(div().text_strong().child(label))
            .when_some(note, |this, note| {
                this.child(
                    div()
                        .pb(px(COUNT_LIFT))
                        .text_meta()
                        .text_color(colors.soft)
                        .child(note),
                )
            })
            .when_some(count, |this, count| {
                this.child(
                    div()
                        .pb(px(COUNT_LIFT))
                        .text_meta()
                        .text_color(colors.soft)
                        .child(count),
                )
            })
            .when(chosen, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .right(px(0.0))
                        .bottom(px(-1.0))
                        .h(px(2.0))
                        .bg(colors.ink),
                )
            })
    }
}
