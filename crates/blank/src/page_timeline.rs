//! A timeline block on a page: its title over the timeline part, which only shows.

use blank_core::{Block, Open, Page, SheetRef};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, StyleRefinement, Styled, Subscription,
    Window, div, prelude::*, px,
};

use crate::{
    page::{PageEvent, PageView},
    timeline_view::{TimelineBar, TimelineEvent, TimelineView},
};

/// How the timeline part takes the room its block gives it.
fn timeline_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

/// One timeline block of a page: its title over the timeline part.
pub struct PageTimeline {
    title: String,
    view: Entity<TimelineView>,
}

impl PageTimeline {
    /// Makes a timeline block for `block`, with `today` as the workspace's day (`YYYY-MM-DD`).
    pub fn new(block: &Block, today: Option<&str>, cx: &mut Context<Self>) -> Self {
        let (title, bars) = timeline_of(block);
        let view = cx.new(|cx| {
            let mut view = TimelineView::new(today.unwrap_or(""), "Name", cx);
            view.set_move_enabled(false, cx);
            view.set_start_stretch_enabled(false, cx);
            view.set_end_stretch_enabled(false, cx);
            view.show(&bars, cx);
            view
        });
        Self { title, view }
    }

    /// Gives the block a new title and bars, keeping the scale and where it is scrolled.
    pub fn show(&mut self, block: &Block, cx: &mut Context<Self>) {
        let (title, bars) = timeline_of(block);
        self.title = title;
        self.view.update(cx, |view, cx| view.show(&bars, cx));
        cx.notify();
    }

    /// The timeline part, for the page to hear what it opens.
    pub fn view(&self) -> &Entity<TimelineView> {
        &self.view
    }
}

/// The title and bars a timeline block gives the part.
fn timeline_of(block: &Block) -> (String, Vec<TimelineBar>) {
    let Block::Timeline { title, bars } = block else {
        return (String::new(), Vec::new());
    };
    (
        title.clone(),
        bars.iter()
            .map(|bar| TimelineBar {
                row: None,
                id: bar.id.clone(),
                name: bar.name.clone(),
                detail: bar.detail.clone(),
                start: Some(bar.start.clone()),
                end: bar.end.clone(),
                after: bar.after.clone(),
                opens: match (&bar.sheet, &bar.key) {
                    (Some(sheet), Some(key)) => Some(SheetRef {
                        kind: sheet.clone(),
                        key: key.clone(),
                    }),
                    _ => None,
                },
            })
            .collect(),
    )
}

impl Render for PageTimeline {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .mb(px(8.0))
                    .truncate()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(self.title.clone()),
            )
            .child(self.view.clone().cached(timeline_style()))
    }
}

/// Gives each timeline block on `page` its view, keeping the views already made and giving
/// them the new blocks instead of making them again.
pub(crate) fn show_timelines(
    timelines: &mut Vec<Entity<PageTimeline>>,
    events: &mut Vec<Subscription>,
    page: &Page,
    today: Option<&str>,
    cx: &mut Context<PageView>,
) {
    let blocks: Vec<Block> = page
        .rows
        .iter()
        .flatten()
        .filter(|block| matches!(block, Block::Timeline { .. }))
        .cloned()
        .collect();
    let kept = blocks.len().min(timelines.len());
    for (index, block) in blocks.iter().take(kept).enumerate() {
        timelines[index].update(cx, |timeline, cx| timeline.show(block, cx));
    }
    if blocks.len() < timelines.len() {
        timelines.truncate(blocks.len());
        events.truncate(blocks.len());
    }
    for block in blocks.into_iter().skip(kept) {
        let timeline = cx.new(|cx| PageTimeline::new(&block, today, cx));
        let view = timeline.read(cx).view().clone();
        let subscription = cx.subscribe(&view, |_: &mut PageView, _, event: &TimelineEvent, cx| {
            let TimelineEvent::Opened(at) = event else {
                return;
            };
            cx.emit(PageEvent::Opened(Open::Sheet {
                sheet: at.kind.clone(),
                key: at.key.clone(),
            }));
        });
        timelines.push(timeline);
        events.push(subscription);
    }
}
