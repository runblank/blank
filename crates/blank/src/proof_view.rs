//! What a prepared change is based on, as Today and the scheduled actions show it under the
//! buttons.

use blank_core::Proof;
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{App, Div, div, prelude::*, px};

use crate::quote::quoted;

/// The proof beside the picked row, in the quiet look.
pub fn proof_view(proof: &Proof, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let has_quote = !proof.quote.is_empty() || !proof.source.is_empty();
    let has_facts = !proof.facts.is_empty();
    let has_lines = !proof.lines.is_empty();
    let mut view = div().flex().flex_col();
    if has_quote {
        let mut block = div().border_t_1().border_color(colors.line).pt(px(16.0));
        if !proof.quote.is_empty() {
            block = block.child(quoted(&proof.quote, cx));
        }
        if !proof.source.is_empty() {
            block = block.child(
                div()
                    .when(!proof.quote.is_empty(), |this| this.mt(px(3.0)))
                    .text_body()
                    .text_color(colors.soft)
                    .child(proof.source.clone()),
            );
        }
        view = view.child(block);
    }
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
    if has_lines {
        let mut rows = div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(colors.line)
            .pt(px(6.0))
            .when(has_quote || has_facts, |this| this.mt(px(16.0)));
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
    view
}
