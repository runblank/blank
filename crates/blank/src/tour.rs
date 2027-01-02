//! The guided tour shown after a first run's approval.

use std::cell::RefCell;
use std::rc::Rc;

use blank_core::{Place, TodayItem, Workspace};
use blank_theme::ActiveTheme;
use blank_ui::motion::{Appear, GlideValue, OPEN, QUICK};
use blank_ui::sizes::{CORNER_CONTAINER, TOP_BAR_HEIGHT};
use blank_ui::{Button, TextStyles, TopBarBounds, icons};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, Div, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, Hsla, IntoElement, Pixels, Render, Size, Window, WindowControlArea, canvas, div,
    fill, point, prelude::*, px, size,
};

use crate::actions::{TourClose, TourNext};
use crate::bar::Bar;

/// How wide a card beside a part is, and how wide the card with nothing lit is.
const CARD_WIDTH: f32 = 292.0;
const MIDDLE_CARD_WIDTH: f32 = 320.0;
/// How close a card or bright part may come to the window's edge.
const WINDOW_MARGIN: f32 = 8.0;
/// A tab's box reaches this far past its name and count, and is this tall.
const TAB_BOX_SIDE: f32 = 8.0;
const TAB_BOX_HEIGHT: f32 = 28.0;
/// How far the box grows past the bar's field and the plus.
const FIELD_BOX_GROW: f32 = 4.0;
const PLUS_BOX_GROW: f32 = 3.0;
/// How close a box may come to the window's edge.
const BOX_MARGIN: f32 = 4.0;
/// How wide the box's line is, on its own edge.
const BOX_LINE: f32 = 2.0;
/// A card under a tab sits this far under the top bar.
const TAB_CARD_GAP: f32 = 12.0;
/// A card above the bar or its plus sits this far above the bright part.
const BAR_CARD_GAP: f32 = 10.0;
/// How many frames the tour waits for a part that has not been drawn yet before leaving its
/// card out.
const BOUNDS_WAIT_FRAMES: u32 = 6;
/// The bar's strip around its one-line field: 16 px at each side, a 1 px top line and 8 px
/// above the field, and 12 px under it.
const BAR_SIDE_PADDING: f32 = 16.0;
const BAR_TOP_PADDING: f32 = 9.0;
const BAR_BOTTOM_PADDING: f32 = 12.0;

/// What the tour tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourEvent {
    /// The tour is over.
    Ended,
}

/// What one card of the tour lights up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// A mark in the top bar: Today is 0, then the pages, then the lists.
    Tab(usize),
    /// The email mark at the right end of the top bar.
    Email,
    /// The one-line field at the bottom of the window.
    BarField,
    /// The plus in the bar, or its field when the plus gives no bounds.
    Plus,
    /// Nothing; the card sits in the middle of the window.
    Middle,
}

/// One card of the tour: where it points, its title and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TourCard {
    pub spot: Spot,
    pub title: String,
    pub words: String,
}

impl TourCard {
    /// Creates a tour card.
    pub fn new(spot: Spot, title: impl Into<String>, words: impl Into<String>) -> Self {
        Self {
            spot,
            title: title.into(),
            words: words.into(),
        }
    }

    /// The word on the card's button.
    pub fn button(&self) -> &'static str {
        match self.spot {
            Spot::Middle => "Done",
            _ => "Next",
        }
    }
}

/// Blank's own cards at the end of every tour. The two about the bar are left out when it
/// is not on screen.
pub fn own_cards(bar_shown: bool) -> Vec<TourCard> {
    let mut cards = vec![TourCard::new(
        Spot::Email,
        "Read and answer your email",
        "Press the envelope to open your Gmail or Outlook email here. Only you can see it.",
    )];
    if bar_shown {
        cards.push(TourCard::new(
            Spot::BarField,
            "Change anything from here",
            "Type what you want in plain words, like \"add a due date\". It waits on Today until you approve it.",
        ));
        cards.push(TourCard::new(
            Spot::Plus,
            "Open your files",
            "Press the plus to open a PDF, Excel or Word file, or start a new one. You edit and save it in Blank.",
        ));
    }
    cards.push(TourCard::new(
        Spot::Middle,
        "Bring in your old data",
        "Records from a spreadsheet or another app can move into your lists. Ask in the bar and say where they are.",
    ));
    cards
}

/// The cards a tour starts with: the steps of the newest approved item on Today that
/// has any, for tabs in the workspace, then Blank's own.
pub fn first_run_cards(
    workspace: &Workspace,
    today: &[TodayItem],
    bar_shown: bool,
) -> Vec<TourCard> {
    let mut cards = Vec::new();
    let steps = today
        .iter()
        .rev()
        .find(|item| item.state == blank_core::ItemState::Approved && !item.tour.is_empty())
        .map(|item| item.tour.as_slice())
        .unwrap_or(&[]);
    for step in steps {
        if let Some(index) = mark_index(workspace, &step.at) {
            cards.push(TourCard::new(
                Spot::Tab(index),
                step.title.clone(),
                step.words.clone(),
            ));
        }
    }
    if !cards.iter().any(|card| card.spot == Spot::Tab(0)) {
        cards.insert(
            0,
            TourCard::new(
                Spot::Tab(0),
                "Approve what waits here",
                "Changes you ask for and work Blank prepares wait here, one row each. Nothing happens until you press a row's button.",
            ),
        );
    }
    cards.extend(own_cards(bar_shown));
    cards
}

/// The mark in the top bar that `place` names, when the workspace has it.
fn mark_index(workspace: &Workspace, place: &Place) -> Option<usize> {
    match place {
        Place::Today => Some(0),
        Place::Scheduled => Some(1 + workspace.pages.len() + workspace.lists.len()),
        Place::Page(id) => workspace
            .pages
            .iter()
            .position(|page| &page.id == id)
            .map(|index| index + 1),
        Place::List(id) => workspace
            .lists
            .iter()
            .position(|list| &list.id == id)
            .map(|index| index + 1 + workspace.pages.len()),
    }
}

/// Whether a tab's bounds are wholly inside the clipped marks row and the window.
pub fn tab_on_screen(mark: Bounds<Pixels>, row: Bounds<Pixels>, viewport: Size<Pixels>) -> bool {
    let window = Bounds::new(point(px(0.0), px(0.0)), viewport);
    inside(mark, row) && inside(mark, window)
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

/// Where the card sits in the window.
enum Placement {
    Tab { left: f32, top: f32 },
    Bar { left: f32, bottom: f32 },
    Middle,
}

/// The tour shown over the window.
pub struct Tour {
    cards: Vec<TourCard>,
    at: usize,
    /// Whether the AI's tab steps have been checked against what is on screen.
    filtered: bool,
    /// Whether a redraw is already asked for once bounds have been drawn.
    waiting: bool,
    /// How many frames in a row the tour has waited for missing bounds.
    waits: u32,
    tabs: TopBarBounds,
    bar_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    bar: Entity<Bar>,
    focus_handle: FocusHandle,
    /// The light spot's left, top, width and height as shown now.
    spot: [GlideValue; 4],
}

impl Tour {
    /// Creates a tour showing `cards`, starting at `at`.
    pub fn new(
        cards: Vec<TourCard>,
        at: usize,
        tabs: TopBarBounds,
        bar_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
        bar: Entity<Bar>,
        cx: &mut Context<Self>,
    ) -> Self {
        let at = at.min(cards.len().saturating_sub(1));
        let filtered = !cards.iter().any(|card| matches!(card.spot, Spot::Tab(_)));
        Self {
            cards,
            at,
            filtered,
            waiting: false,
            waits: 0,
            tabs,
            bar_bounds,
            bar,
            focus_handle: cx.focus_handle(),
            spot: [
                GlideValue::new(0.0),
                GlideValue::new(0.0),
                GlideValue::new(0.0),
                GlideValue::new(0.0),
            ],
        }
    }

    /// Moves to the next card, or ends the tour after the last one.
    fn next(&mut self, cx: &mut Context<Self>) {
        if self.at + 1 < self.cards.len() {
            self.at += 1;
            cx.notify();
        } else {
            cx.emit(TourEvent::Ended);
        }
    }

    /// Ends the tour.
    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(TourEvent::Ended);
    }

    /// Asks for one more frame so that bounds drawn this frame can be read.
    fn ask_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting {
            return;
        }
        self.waiting = true;
        let entity = cx.entity().downgrade();
        window.defer(cx, move |_window, cx| {
            entity
                .update(cx, |tour, cx| {
                    tour.waiting = false;
                    cx.notify();
                })
                .ok();
        });
    }

    /// The bar's one-line field, from where the bar was drawn.
    fn bar_field(&self) -> Option<Bounds<Pixels>> {
        let bar = self.bar_bounds.borrow().as_ref().copied()?;
        let left = bar.left() + px(BAR_SIDE_PADDING);
        let right = bar.right() - px(BAR_SIDE_PADDING);
        let top = bar.top() + px(BAR_TOP_PADDING);
        let bottom = bar.bottom() - px(BAR_BOTTOM_PADDING);
        Some(Bounds::new(
            point(left, top),
            size((right - left).max(px(0.0)), (bottom - top).max(px(0.0))),
        ))
    }

    fn layer(
        &self,
        bright: Option<Bounds<Pixels>>,
        card: Option<(AnyElement, Placement)>,
        viewport: Size<Pixels>,
        scrim: Hsla,
        line: Hsla,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let placed = card.map(|(body, placement)| match placement {
            Placement::Middle => div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(body)
                .into_any_element(),
            Placement::Tab { left, top } => div()
                .absolute()
                .left(px(clamp_left(left, CARD_WIDTH, width)))
                .top(px(top.max(WINDOW_MARGIN)))
                .child(body)
                .into_any_element(),
            Placement::Bar { left, bottom } => div()
                .absolute()
                .left(px(clamp_left(left, CARD_WIDTH, width)))
                .bottom(px(
                    (height - bottom.min(height - WINDOW_MARGIN)).max(WINDOW_MARGIN)
                ))
                .child(body)
                .into_any_element(),
        });
        div()
            .id("blank-tour")
            .occlude()
            .track_focus(&self.focus_handle)
            .key_context("Tour")
            .on_action(cx.listener(|this, _: &TourNext, _, cx| this.next(cx)))
            .on_action(cx.listener(|this, _: &TourClose, _, cx| this.close(cx)))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        paint_scrim(bounds, bright, scrim, line, window);
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(
                div()
                    .id("blank-tour-drag")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(TOP_BAR_HEIGHT))
                    .window_control_area(WindowControlArea::Drag),
            )
            .when_some(placed, |this, card| this.child(card))
    }

    fn render_card(
        &self,
        card: &TourCard,
        width: f32,
        entity: EntityId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .w(px(width))
            .pt(px(13.0))
            .pr(px(14.0))
            .pb(px(12.0))
            .pl(px(16.0))
            .rounded(px(CORNER_CONTAINER))
            .bg(colors.raise)
            .border_1()
            .border_color(colors.edge)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(10.0), colors.shade).blur_radius(px(28.0)),
            ])
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_strong()
                            .text_color(colors.ink)
                            .child(card.title.clone()),
                    )
                    .child(
                        Button::new(("tour-close", entity), "")
                            .quiet()
                            .icon_only(icons::X)
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .mt(px(5.0))
                    .text_body()
                    .text_color(colors.ink)
                    .child(card.words.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .mt(px(12.0))
                    .child(div().text_meta().text_color(colors.hint).child(format!(
                        "{} of {}",
                        self.at + 1,
                        self.cards.len()
                    )))
                    .child(
                        Button::new(("tour-next", entity), card.button())
                            .on_click(cx.listener(|this, _, _, cx| this.next(cx))),
                    ),
            )
            .into_any_element()
    }
}

impl Focusable for Tour {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<TourEvent> for Tour {}

impl Render for Tour {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let scrim = colors.scrim;
        let line = colors.focus;
        let viewport = window.viewport_size();

        if !self.filtered {
            let row = self.tabs.row();
            let missing = row.is_none()
                || self.cards.iter().any(|card| match card.spot {
                    Spot::Tab(index) => self.tabs.mark(index).is_none(),
                    _ => false,
                });
            if missing && self.waits < BOUNDS_WAIT_FRAMES {
                self.waits += 1;
                self.ask_again(window, cx);
                return Appear::new(
                    "tour-layer",
                    self.layer(None, None, viewport, scrim, line, cx),
                )
                .duration(OPEN);
            }
            self.cards.retain(|card| match card.spot {
                Spot::Tab(index) => row.is_some_and(|row| {
                    self.tabs
                        .mark(index)
                        .is_some_and(|mark| tab_on_screen(mark, row, viewport))
                }),
                _ => true,
            });
            self.filtered = true;
            self.at = self.at.min(self.cards.len().saturating_sub(1));
            self.waits = 0;
        }

        let Some(card) = self.cards.get(self.at).cloned() else {
            return Appear::new(
                "tour-layer",
                self.layer(None, None, viewport, scrim, line, cx),
            )
            .duration(OPEN);
        };
        let width = if card.spot == Spot::Middle {
            MIDDLE_CARD_WIDTH
        } else {
            CARD_WIDTH
        };
        let entity = cx.entity_id();
        let body = self.render_card(&card, width, entity, cx);
        let body = Appear::new(("tour-card", self.at), div().child(body))
            .duration(QUICK)
            .into_any_element();

        let mut target: Option<Bounds<Pixels>> = None;
        let mut tab_top: Option<Pixels> = None;
        let region: Option<u8> = match card.spot {
            Spot::Middle => Some(0),
            Spot::Tab(index) => match (self.tabs.mark(index), self.tabs.bar()) {
                (Some(tab), Some(bar)) => {
                    target = Some(inside_window(tab_box(tab, bar), viewport));
                    tab_top = Some(bar.bottom());
                    Some(1)
                }
                _ => None,
            },
            Spot::Email => match (self.tabs.email(), self.tabs.bar()) {
                (Some(mark), Some(bar)) => {
                    target = Some(inside_window(mark_box(mark, bar), viewport));
                    tab_top = Some(bar.bottom());
                    Some(1)
                }
                _ => None,
            },
            Spot::BarField | Spot::Plus => {
                let raw = if card.spot == Spot::Plus {
                    self.bar
                        .read(cx)
                        .plus_bounds()
                        .map(|bounds| grown(bounds, PLUS_BOX_GROW))
                        .or_else(|| self.bar_field().map(|bounds| grown(bounds, FIELD_BOX_GROW)))
                } else {
                    self.bar_field().map(|bounds| grown(bounds, FIELD_BOX_GROW))
                };
                raw.map(|raw| {
                    target = Some(inside_window(raw, viewport));
                    2
                })
            }
        };
        let Some(region) = region else {
            if self.waits < BOUNDS_WAIT_FRAMES {
                self.waits += 1;
                self.ask_again(window, cx);
                return Appear::new(
                    "tour-layer",
                    self.layer(None, None, viewport, scrim, line, cx),
                )
                .duration(OPEN);
            }
            self.cards.remove(self.at);
            self.at = self.at.min(self.cards.len().saturating_sub(1));
            self.waits = 0;
            if self.cards.is_empty() {
                cx.emit(TourEvent::Ended);
                return Appear::new(
                    "tour-layer",
                    self.layer(None, None, viewport, scrim, line, cx),
                )
                .duration(OPEN);
            }
            self.ask_again(window, cx);
            return Appear::new(
                "tour-layer",
                self.layer(None, None, viewport, scrim, line, cx),
            )
            .duration(OPEN);
        };
        self.waits = 0;

        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let bright = target.map(|target| {
            let values = [
                f32::from(target.left()),
                f32::from(target.top()),
                f32::from(target.size.width),
                f32::from(target.size.height),
            ];
            let mut moving = false;
            for (value, next) in self.spot.iter_mut().zip(values) {
                if value.set(next, now, reduce) {
                    moving = true;
                }
            }
            if moving {
                window.request_animation_frame();
            }
            let [left, top, width, height] = self.spot;
            Bounds::new(
                point(px(left.value().max(0.0)), px(top.value().max(0.0))),
                size(px(width.value().max(0.0)), px(height.value().max(0.0))),
            )
        });

        let placement = match region {
            0 => Some(Placement::Middle),
            1 => target.zip(tab_top).map(|(lit, bottom)| Placement::Tab {
                left: f32::from(lit.left()),
                top: f32::from(bottom) + TAB_CARD_GAP,
            }),
            _ => target.map(|lit| Placement::Bar {
                left: f32::from(lit.left()),
                bottom: f32::from(lit.top()) - BAR_CARD_GAP,
            }),
        };
        Appear::new(
            "tour-layer",
            self.layer(
                bright,
                placement.map(|placement| (body, placement)),
                viewport,
                scrim,
                line,
                cx,
            ),
        )
        .duration(OPEN)
    }
}

/// A tab's box: 8 px either side of its name and count, 28 px tall, centred in the top bar.
fn tab_box(tab: Bounds<Pixels>, bar: Bounds<Pixels>) -> Bounds<Pixels> {
    let height = px(TAB_BOX_HEIGHT);
    let top = bar.top() + px((f32::from(bar.size.height) - TAB_BOX_HEIGHT) * 0.5);
    Bounds::new(
        point(tab.left() - px(TAB_BOX_SIDE), top),
        size(tab.size.width + px(TAB_BOX_SIDE * 2.0), height),
    )
}

/// The email mark's box: as wide as the mark, as tall as a tab's box.
fn mark_box(mark: Bounds<Pixels>, bar: Bounds<Pixels>) -> Bounds<Pixels> {
    let tab = tab_box(mark, bar);
    Bounds::new(
        point(mark.left(), tab.top()),
        size(mark.size.width, tab.size.height),
    )
}

/// Grows a part's bounds by the box's margin.
fn grown(bounds: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(bounds.left() - px(by), bounds.top() - px(by)),
        size(
            bounds.size.width + px(by * 2.0),
            bounds.size.height + px(by * 2.0),
        ),
    )
}

/// Keeps a box at least 4 px inside the window.
fn inside_window(box_: Bounds<Pixels>, viewport: Size<Pixels>) -> Bounds<Pixels> {
    let width = f32::from(viewport.width);
    let height = f32::from(viewport.height);
    let box_width = f32::from(box_.size.width);
    let box_height = f32::from(box_.size.height);
    let left =
        f32::from(box_.left()).clamp(BOX_MARGIN, (width - box_width - BOX_MARGIN).max(BOX_MARGIN));
    let top = f32::from(box_.top()).clamp(
        BOX_MARGIN,
        (height - box_height - BOX_MARGIN).max(BOX_MARGIN),
    );
    Bounds::new(point(px(left), px(top)), box_.size)
}

fn clamp_left(left: f32, width: f32, viewport_width: f32) -> f32 {
    let max = (viewport_width - width - WINDOW_MARGIN).max(WINDOW_MARGIN);
    left.clamp(WINDOW_MARGIN, max)
}

/// Paints the dimming over the whole window, but not over `bright`, and lines `bright`'s
/// edge with `line`.
fn paint_scrim(
    bounds: Bounds<Pixels>,
    bright: Option<Bounds<Pixels>>,
    color: Hsla,
    line: Hsla,
    window: &mut Window,
) {
    let mut paint = |x: Pixels, y: Pixels, w: Pixels, h: Pixels| {
        if w > px(0.0) && h > px(0.0) {
            window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), color));
        }
    };
    let Some(bright) = bright else {
        paint(
            bounds.left(),
            bounds.top(),
            bounds.size.width,
            bounds.size.height,
        );
        return;
    };
    let left = bright.left().max(bounds.left()).min(bounds.right());
    let right = bright.right().max(bounds.left()).min(bounds.right());
    let top = bright.top().max(bounds.top()).min(bounds.bottom());
    let bottom = bright.bottom().max(bounds.top()).min(bounds.bottom());
    if left >= right || top >= bottom {
        paint(
            bounds.left(),
            bounds.top(),
            bounds.size.width,
            bounds.size.height,
        );
        return;
    }
    paint(
        bounds.left(),
        bounds.top(),
        bounds.size.width,
        top - bounds.top(),
    );
    paint(
        bounds.left(),
        bottom,
        bounds.size.width,
        bounds.bottom() - bottom,
    );
    paint(bounds.left(), top, left - bounds.left(), bottom - top);
    paint(right, top, bounds.right() - right, bottom - top);
    let width = right - left;
    let height = bottom - top;
    let line = |x: Pixels, y: Pixels, w: Pixels, h: Pixels, window: &mut Window| {
        if w > px(0.0) && h > px(0.0) {
            window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), line));
        }
    };
    let thickness = px(BOX_LINE).min(width * 0.5).min(height * 0.5);
    line(left, top, width, thickness, window);
    line(left, bottom - thickness, width, thickness, window);
    line(
        left,
        top + thickness,
        thickness,
        height - thickness * 2.0,
        window,
    );
    line(
        right - thickness,
        top + thickness,
        thickness,
        height - thickness * 2.0,
        window,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use blank_core::{ItemState, ListSummary, TourStep};
    use gpui::size;

    fn list(id: &str) -> ListSummary {
        ListSummary {
            id: id.to_string(),
            name: id.to_string(),
            count: None,
            aside: None,
            scopes: Vec::new(),
            tiles: Vec::new(),
            views: Vec::new(),
            group: None,
            order: None,
        }
    }

    fn item(id: i64, state: ItemState, tour: Vec<TourStep>) -> TodayItem {
        TodayItem {
            id,
            state,
            name: String::new(),
            about: None,
            meta: String::new(),
            plan: String::new(),
            done: None,
            amount: None,
            count: None,
            approved: None,
            refused: None,
            proof: None,
            step: None,
            for_good: false,
            at: None,
            again: false,
            tour,
            email: None,
            lines: Vec::new(),
        }
    }

    #[test]
    fn cards_follow_the_newest_approved_tour_and_the_workspace() {
        let workspace = Workspace {
            pages: Vec::new(),
            lists: vec![list("leads"), list("jobs")],
            day: None,
        };
        let today = vec![
            item(
                1,
                ItemState::Approved,
                vec![TourStep {
                    at: Place::List("leads".to_string()),
                    title: "Old".to_string(),
                    words: "Old words".to_string(),
                }],
            ),
            item(
                2,
                ItemState::Waiting,
                vec![TourStep {
                    at: Place::List("jobs".to_string()),
                    title: "Waiting".to_string(),
                    words: "Waiting words".to_string(),
                }],
            ),
            item(
                3,
                ItemState::Approved,
                vec![
                    TourStep {
                        at: Place::Today,
                        title: "Start on Today".to_string(),
                        words: "Today words".to_string(),
                    },
                    TourStep {
                        at: Place::List("jobs".to_string()),
                        title: "Jobs".to_string(),
                        words: "Jobs words".to_string(),
                    },
                    TourStep {
                        at: Place::List("gone".to_string()),
                        title: "Gone".to_string(),
                        words: "Gone words".to_string(),
                    },
                ],
            ),
        ];
        let cards = first_run_cards(&workspace, &today, true);
        assert_eq!(cards.len(), 6);
        assert_eq!(cards[0].spot, Spot::Tab(0));
        assert_eq!(cards[0].title, "Start on Today");
        assert_eq!(cards[1].spot, Spot::Tab(2));
        assert_eq!(cards[1].title, "Jobs");
        assert_eq!(cards[2].spot, Spot::Email);
        assert_eq!(cards[3].spot, Spot::BarField);
        assert_eq!(cards[5].spot, Spot::Middle);
        assert_eq!(cards[5].button(), "Done");

        let without_today = first_run_cards(&workspace, &today[..1], true);
        assert_eq!(without_today.len(), 6);
        assert_eq!(without_today[0].spot, Spot::Tab(0));
        assert_eq!(without_today[0].title, "Approve what waits here");
        assert_eq!(
            without_today[0].words,
            "Changes you ask for and work Blank prepares wait here, one row each. Nothing happens until you press a row's button."
        );
        assert_eq!(without_today[1].spot, Spot::Tab(1));
        assert_eq!(without_today[1].title, "Old");
    }

    #[test]
    fn a_tab_is_kept_only_when_whole_inside_the_row_and_window() {
        let row = Bounds::new(point(px(0.0), px(0.0)), size(px(300.0), px(40.0)));
        let viewport = size(px(400.0), px(300.0));
        let whole = Bounds::new(point(px(100.0), px(0.0)), size(px(80.0), px(40.0)));
        let cut = Bounds::new(point(px(250.0), px(0.0)), size(px(80.0), px(40.0)));
        assert!(tab_on_screen(whole, row, viewport));
        assert!(!tab_on_screen(cut, row, viewport));
    }
}
