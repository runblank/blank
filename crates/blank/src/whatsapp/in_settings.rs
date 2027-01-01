//! The part of WhatsApp that the window draws inside Settings.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{Context, Entity, FontWeight, IntoElement, Render, Window, div, prelude::*, px};

use super::draw::back_arrow;
use super::{Place, WhatsAppView, logo};

/// How wide the pages in Settings are, and the one with the table of the account at Meta.
const COLUMN_WIDTH: f32 = 560.0;
const ACCOUNT_WIDTH: f32 = 680.0;

/// The WhatsApp part of Settings: the page that is open there, under its name.
pub struct SettingsPane {
    whatsapp: Entity<WhatsAppView>,
}

impl SettingsPane {
    pub fn new(whatsapp: Entity<WhatsAppView>, cx: &mut Context<Self>) -> Self {
        cx.observe(&whatsapp, |_, _, cx| cx.notify()).detach();
        Self { whatsapp }
    }
}

impl Render for SettingsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = div().flex().flex_col().w_full();
        let Some((page, title, width, over)) =
            self.whatsapp.read(cx).in_settings().map(|(open, over)| {
                let width = match open.place {
                    Place::AccountAtMeta => ACCOUNT_WIDTH,
                    _ => COLUMN_WIDTH,
                };
                (open.view.view(), open.title(cx), width, over)
            })
        else {
            return pane;
        };
        let back = over.then(|| {
            self.whatsapp
                .update(cx, |_, cx| back_arrow(cx).into_any_element())
        });
        let heading = div()
            .flex()
            .items_center()
            .gap(px(if over { 8.0 } else { 10.0 }))
            .mb(px(12.0))
            .text_plan()
            .line_height(px(24.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().colors.ink)
            .when_some(back, |this, back| {
                this.child(div().ml(px(-8.0)).child(back))
            })
            .when(!over, |this| this.child(logo(px(22.0))))
            .child(title);
        pane.max_w(px(width)).child(heading).child(page)
    }
}
