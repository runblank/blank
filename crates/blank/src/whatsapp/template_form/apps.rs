//! The Android apps that a login code is filled in to.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use blank_whatsapp::{
    CodeApp, CodeApps, TemplateKind,
    rules::template::{HASH_LENGTH, LONGEST_CARD_BUTTON, LONGEST_PACKAGE, MOST_APPS},
};
use gpui::{Context, Div, Window, div, prelude::*, px};

use super::{
    TemplateForm,
    kind_words::{OF_KIND, apps_of},
};
use crate::whatsapp::parts::{form_section, tick_mark};

/// What the business says before codes are filled in without a tap.
const ZERO_TAP: &str = "Our use of zero-tap codes is subject to the WhatsApp Business Terms of \
    Service. It's our responsibility to make sure customers expect the code to be filled in for \
    them when they choose to get it through WhatsApp.";

impl TemplateForm {
    /// The section with the apps and the words of the button.
    pub(super) fn apps(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let zero_tap = matches!(self.template.kind, TemplateKind::ZeroTap(_));
        let CodeApps { apps, accepted, .. } = apps_of(&mut self.template.kind)?;
        let (count, accepted) = (apps.len(), *accepted);
        let rows: Vec<Div> = (0..count)
            .map(|place| self.app_row(place, count > 1, window, cx))
            .collect();
        let add = Button::new("add-app", "Add app")
            .plain()
            .icon(icons::PLUS)
            .on_click(cx.listener(|this, _, _, cx| {
                this.change_apps(|apps| apps.push(CodeApp::default()), cx);
            }));
        let rows = div().flex().flex_col().gap(px(12.0)).children(rows);
        let add = (count < MOST_APPS).then(|| div().flex().mt(px(10.0)).child(add));
        let apps = self.cell("Android app", "kind.apps", cx).columns(4);
        let label = "Autofill button text";
        let label = self.kind_line(label, "kind.label", LONGEST_CARD_BUTTON, window, cx);
        let accept = zero_tap.then(|| self.accept(accepted, cx));
        Some(
            form_section(false, cx)
                .child(apps.child(rows).children(add))
                .child(label)
                .children(accept),
        )
    }

    fn app_row(
        &mut self,
        place: usize,
        removes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (package, hash) = (
            format!("kind.apps.{place}.package"),
            format!("kind.apps.{place}.hash"),
        );
        let package = self.kind_line("Package name", &package, LONGEST_PACKAGE, window, cx);
        let hash = self.kind_line("Signature hash", &hash, HASH_LENGTH, window, cx);
        let remove = removes.then(|| {
            let remove = Button::new(("remove-app", place), "Remove app")
                .icon_only(icons::X)
                .quiet()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let take_out = |apps: &mut Vec<CodeApp>| {
                        if place < apps.len() {
                            apps.remove(place);
                        }
                    };
                    this.change_apps(take_out, cx);
                }));
            let soft = cx.theme().colors.soft;
            div().pt(px(21.0)).text_color(soft).child(remove)
        });
        div()
            .grid()
            .grid_cols(4)
            .gap_x(px(16.0))
            .child(package.small())
            .child(hash.small().columns(1))
            .children(remove.map(|remove| div().flex().ml(px(-8.0)).child(remove)))
    }

    /// Changes the list of apps. A field belongs to a place, and another app may stand there now.
    fn change_apps(&mut self, change: impl FnOnce(&mut Vec<CodeApp>), cx: &mut Context<Self>) {
        if let Some(code) = apps_of(&mut self.template.kind) {
            change(&mut code.apps);
            self.forget_fields(OF_KIND);
            self.changed(cx);
        }
    }

    /// The tick without which codes aren't filled in by themselves.
    fn accept(&self, accepted: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tick = div()
            .id("accept-zero-tap")
            .flex()
            .items_start()
            .gap(px(9.0))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(code) = apps_of(&mut this.template.kind) {
                    code.accepted = !code.accepted;
                    this.changed(cx);
                }
            }))
            .child(tick_mark(accepted, cx).mt(px(2.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height(px(18.0))
                    .child(ZERO_TAP),
            );
        self.cell("", "kind.accepted", cx).columns(4).child(tick)
    }
}
