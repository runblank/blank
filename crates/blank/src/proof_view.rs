//! What a prepared change is based on, as Today and the scheduled actions show it under the
//! buttons.

use blank_core::{Proof, ProofTable};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{App, Div, div, prelude::*, px};

use crate::{quote::quoted, whatsapp::parts::FigureTable};

/// The proof beside the picked row, in the quiet look.
pub fn proof_view(proof: &Proof, cx: &App) -> Div {
    let quote = proof_quote(proof, cx);
    let under = quote.is_some();
    div()
        .flex()
        .flex_col()
        .children(quote)
        .children(proof_body(proof, under, cx))
}

/// Quoted words under a line, and quietly under them where they come from.
pub fn quote_block(words: Option<Div>, source: Option<String>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let quoted = words.is_some();
    div()
        .border_t_1()
        .border_color(colors.line)
        .pt(px(16.0))
        .text_body()
        .text_color(colors.ink)
        .children(words)
        .children(source.map(|source| {
            div()
                .when(quoted, |this| this.mt(px(3.0)))
                .text_color(colors.soft)
                .child(source)
        }))
}

/// The words the proof quotes, with their source.
pub fn proof_quote(proof: &Proof, cx: &App) -> Option<Div> {
    let words = (!proof.quote.is_empty()).then(|| quoted(&proof.quote, cx));
    let source = Some(proof.source.clone()).filter(|source| !source.is_empty());
    (words.is_some() || source.is_some()).then(|| quote_block(words, source, cx))
}

/// The facts, the table and the lines of the proof. `under` says that a quote stands over
/// them. `None` when there is nothing of the kind.
pub fn proof_body(proof: &Proof, under: bool, cx: &App) -> Option<Div> {
    let colors = cx.theme().colors;
    let has_facts = !proof.facts.is_empty();
    let has_lines = !proof.lines.is_empty();
    if !has_facts && !has_lines && proof.table.is_none() && proof.more.is_none() {
        return None;
    }
    let mut view = div().flex().flex_col();
    if has_facts {
        let mut facts = div()
            .mt(px(16.0))
            .grid()
            .grid_cols_max_content(2)
            .gap_x(px(18.0))
            .gap_y(px(5.0));
        for fact in &proof.facts {
            facts = facts
                .child(
                    div()
                        .text_body()
                        .text_color(colors.soft)
                        .child(fact.label.clone()),
                )
                .child(
                    div()
                        .text_body()
                        .text_color(colors.ink)
                        .child(fact.value.clone()),
                );
        }
        view = view.child(facts);
    }
    if let Some(table) = &proof.table {
        view = view.child(changes_table(table, cx).mt(px(18.0)));
    }
    if has_lines {
        let mut rows = div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(colors.line)
            .pt(px(6.0))
            .when(under || has_facts || proof.table.is_some(), |this| {
                this.mt(px(16.0))
            });
        for line in &proof.lines {
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .h(px(23.0))
                    .child(
                        div()
                            .flex_grow(1.1)
                            .flex_shrink_1()
                            .flex_basis(px(0.0))
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .text_color(colors.ink)
                            .child(line.name.clone()),
                    )
                    .child(
                        div()
                            .flex_grow(1.0)
                            .flex_shrink_1()
                            .flex_basis(px(0.0))
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .text_color(colors.soft)
                            .child(line.detail.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(60.0))
                            .text_right()
                            .whitespace_nowrap()
                            .text_body()
                            .text_color(colors.ink)
                            .child(line.amount.clone()),
                    ),
            );
        }
        view = view.child(rows);
    }
    if let Some(more) = proof.more.clone() {
        view = view.child(
            div()
                .mt(px(8.0))
                .text_body()
                .text_color(colors.soft)
                .child(more),
        );
    }
    Some(view)
}

/// The table of what changes, and quietly under it what it leaves out.
fn changes_table(table: &ProofTable, cx: &App) -> Div {
    let mut shown = FigureTable::new(table.columns.iter().cloned()).named();
    for row in &table.rows {
        shown = shown.row(row.iter().cloned());
    }
    div()
        .max_w(px(620.0))
        .child(
            div()
                .id("changes-table")
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .child(shown),
        )
        .children(table.more.clone().map(|more| {
            div()
                .pt(px(8.0))
                .text_body()
                .text_color(cx.theme().colors.soft)
                .child(more)
        }))
}
