//! Who sees the button to call, and what a caller hears when nobody answers.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::country_name;
use gpui::{AnyElement, App, Context, Div, Window, div, prelude::*, px};

use super::{
    CHOICE, CallSettings, FIELD,
    choices::Pick,
    draft::{Button, Draft, Part},
    row,
};

/// How wide the fields under a setting are, and those of a voicemail.
const WIDE: f32 = 300.0;
const WIDER: f32 = 372.0;

/// The fields under a setting.
fn fields() -> Div {
    let fields = div().flex().flex_col().gap(px(5.0));
    fields.pt(px(2.0)).pb(px(16.0))
}

/// One of them, with its name.
fn field(name: &'static str, field: impl IntoElement, cx: &App) -> Div {
    let soft = cx.theme().colors.soft;
    let name = div().flex_1().min_w_0().text_color(soft).child(name);
    let line = div().flex().items_center().gap(px(8.0)).min_h(px(FIELD));
    line.text_body().child(name).child(field)
}

/// The countries in few words.
fn countries_named(codes: &[String]) -> String {
    let mut names = codes.iter().map(|code| country_name(code).unwrap_or(code));
    match codes.len() {
        0 => "None yet".to_string(),
        1 | 2 => names.collect::<Vec<_>>().join(", "),
        all => format!("{} and {} more", names.next().unwrap_or_default(), all - 1),
    }
}

impl CallSettings {
    /// Who sees the button to call.
    pub(super) fn button(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let choice = self.pick(Pick::Button, CHOICE, draft, window, cx);
        let mut rows = vec![row("Who sees the call button", choice, cx).into_any_element()];
        rows.extend(self.refusal(Part::Button, cx).map(Div::into_any_element));
        if draft.button == Button::Some {
            let (words, ticked) = (countries_named(&draft.countries), &draft.countries);
            self.countries
                .update(cx, |menu, cx| menu.show(words, ticked, cx));
            let menu = div().flex_none().w(px(WIDE)).child(self.countries.clone());
            rows.push(
                fields()
                    .child(field("Countries", menu, cx))
                    .into_any_element(),
            );
        }
        rows
    }

    /// What happens when nobody answers.
    pub(super) fn voicemail(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let choice = self.pick(Pick::Voicemail, CHOICE, draft, window, cx);
        let mut rows = vec![row("If nobody answers", choice, cx).into_any_element()];
        rows.extend(self.refusal(Part::Voicemail, cx).map(Div::into_any_element));
        if !draft.voicemail {
            return rows;
        }
        let greeting = self.pick(Pick::Greeting, WIDER, draft, window, cx);
        let after = self.pick(Pick::StartsAfter, WIDER, draft, window, cx);
        let said = (!draft.own_greeting).then(|| {
            let language = self.pick(Pick::GreetingLanguage, WIDER, draft, window, cx);
            field("Language", language, cx)
        });
        let fields = fields()
            .child(field("Greeting", greeting, cx))
            .children(said)
            .child(field("Starts after", after, cx));
        rows.push(fields.into_any_element());
        rows
    }
}
