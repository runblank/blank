//! The strip of figures a list shows above its rows.

use blank_core::{Block, Tone};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{NumberTile, ProgressBar, TileTone};
use gpui::{AnyElement, Context, Div, IntoElement, div, prelude::*, px};

use crate::{
    actions::OpenRow,
    list::{ListNotice, ListView},
};

/// The narrowest a tile may be before it moves to a next line.
const MIN_TILE_WIDTH: f32 = 240.0;

/// How many tiles of a list fit side by side in `available` pixels without any being
/// narrower than [`MIN_TILE_WIDTH`].
fn tiles_per_line(available: f32, count: usize) -> usize {
    let fit = (available / MIN_TILE_WIDTH).floor() as usize;
    fit.clamp(1, count.max(1))
}

/// One tile's place in the strip, divided from its neighbour by a thin line.
fn tile_cell(position: usize, colors: ThemeColors, content: impl IntoElement) -> Div {
    let cell = div()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .pt(px(14.0))
        .pb(px(13.0))
        .pr(px(10.0));
    let cell = if position == 0 {
        cell.pl(px(26.0))
    } else {
        cell.pl(px(18.0)).border_l_1().border_color(colors.line)
    };
    cell.child(content)
}

/// One tile of the strip, or nothing when the block is not a number or a progress bar.
fn tile(
    block: &Block,
    index: usize,
    position: usize,
    colors: ThemeColors,
    cx: &mut Context<ListView>,
) -> Option<Div> {
    match block {
        Block::Number {
            label,
            value,
            note,
            tone,
            opens,
        } => {
            let mut tile = NumberTile::new(("list-number", index), label.clone(), value.clone());
            if let Some(note) = note {
                tile = tile.note(note.clone());
            }
            if let Some(tone) = tone {
                tile = tile.tone(match tone {
                    Tone::Good => TileTone::Good,
                    Tone::Bad => TileTone::Bad,
                });
            }
            let cell: AnyElement = if let Some(open) = opens {
                let pointer_open = open.clone();
                let enter_open = open.clone();
                let tile = tile.on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(ListNotice::Opened(pointer_open.clone()))
                }));
                div()
                    .id(("list-number-open", index))
                    .on_action(cx.listener(move |_, _: &OpenRow, _, cx| {
                        cx.emit(ListNotice::Opened(enter_open.clone()))
                    }))
                    .child(tile)
                    .into_any_element()
            } else {
                div().child(tile).into_any_element()
            };
            Some(tile_cell(position, colors, cell))
        }
        Block::Progress {
            label,
            done,
            of,
            note,
        } => {
            let mut bar = ProgressBar::new(
                label.clone(),
                done.as_f64().unwrap_or(0.0),
                of.as_f64().unwrap_or(0.0),
            )
            .id(("list-progress", index));
            if let Some(note) = note {
                bar = bar.note(note.clone());
            }
            Some(tile_cell(
                position,
                colors,
                div().flex().flex_col().child(bar),
            ))
        }
        _ => None,
    }
}

/// Draws the strip of a list's tiles above its rows, or `None` when the list has none.
pub(crate) fn tiles_strip(
    tiles: &[Block],
    viewport_width: f32,
    cx: &mut Context<ListView>,
) -> Option<AnyElement> {
    let colors = cx.theme().colors;
    let shown: Vec<(usize, &Block)> = tiles
        .iter()
        .enumerate()
        .filter(|(_, block)| matches!(block, Block::Number { .. } | Block::Progress { .. }))
        .take(4)
        .collect();
    if shown.is_empty() {
        return None;
    }
    let available = viewport_width.max(0.0);
    let per_line = tiles_per_line(available, shown.len());
    let mut lines = Vec::new();
    for chunk in shown.chunks(per_line) {
        let mut line = div().flex().flex_row().items_stretch().w_full();
        for (position, (index, block)) in chunk.iter().enumerate() {
            if let Some(cell) = tile(block, *index, position, colors, cx) {
                line = line.child(cell);
            }
        }
        lines.push(line);
    }
    Some(
        div()
            .flex()
            .flex_none()
            .flex_col()
            .border_b_1()
            .border_color(colors.line)
            .children(lines)
            .into_any_element(),
    )
}
