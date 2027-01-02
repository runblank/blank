//! Who sees the button to call, what a caller hears when nobody answers, and recording.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::{before_recording, country_name, rules::numbers::check_calls};
use gpui::{
    AnyElement, App, Context, Div, FontWeight, HighlightStyle, StyledText, Window, div, prelude::*,
    px,
};

use super::{
    CHOICE, CallSettings, FIELD,
    choices::Pick,
    draft::{Button, Draft, Part},
    mistake, row,
    saving::GREETING,
};
use crate::whatsapp::parts::FileField;

/// How wide the fields under a setting are, and those of a voicemail.
const WIDE: f32 = 300.0;
const WIDER: f32 = 372.0;
/// The least room for the name of a field, so that the fields stay below each other.
const NAME: f32 = 80.0;

/// The fields under a setting.
fn fields() -> Div {
    let fields = div().flex().flex_col().gap(px(5.0));
    fields.pt(px(2.0)).pb(px(16.0))
}

/// One of them, with its name.
fn field(words: &'static str, field: impl IntoElement, cx: &App) -> Div {
    let soft = cx.theme().colors.soft;
    let name = div().flex_grow(1.0).flex_shrink_0().min_w(px(NAME));
    let name = name.text_color(soft).child(words);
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
            let menu = div().min_w_0().w(px(WIDE)).child(self.countries.clone());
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
        let mut refused = self.refused.iter();
        let refused = refused.find(|(part, _)| *part == Part::Voicemail);
        let of_file = |at: Option<&str>| at == Some(GREETING) && draft.own_greeting;
        let wrong = refused.filter(|(_, refused)| of_file(refused.at.as_deref()));
        let wrong = wrong.map(|(_, refused)| refused.why.clone());
        if wrong.is_none() {
            rows.extend(self.refusal(Part::Voicemail, cx).map(Div::into_any_element));
        }
        if !draft.voicemail {
            return rows;
        }
        let greeting = self.pick(Pick::Greeting, WIDER, draft, window, cx);
        let after = self.pick(Pick::StartsAfter, WIDER, draft, window, cx);
        let said = match draft.own_greeting {
            true => {
                let choose = cx.listener(|this, _, _, cx| this.choose_greeting(cx));
                let here = draft.recording.as_ref().map(|(file, _)| file);
                let file = self.arriving.as_ref().or(here);
                let file = FileField::new("greeting", choose)
                    .empty("No file yet")
                    .name(file.map(|file| file.name.clone()))
                    .bad(wrong.is_some())
                    .high(FIELD);
                field("File", div().min_w_0().w(px(WIDER)).child(file), cx)
            }
            false => {
                let language = self.pick(Pick::GreetingLanguage, WIDER, draft, window, cx);
                field("Language", language, cx)
            }
        };
        let wrong = wrong.map(|why| {
            let wrong = mistake(why, cx).mt(px(2.0)).mb(px(4.0));
            div().flex().justify_end().child(wrong.w(px(WIDER)))
        });
        let fields = fields()
            .child(field("Greeting", greeting, cx))
            .child(said)
            .children(wrong)
            .child(field("Starts after", after, cx));
        rows.push(fields.into_any_element());
        rows
    }

    /// Whether calls are recorded, and what both people hear first.
    pub(super) fn record(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let choice = self.pick(Pick::Record, CHOICE, draft, window, cx);
        let mut rows = vec![row("Record calls", choice, cx).into_any_element()];
        rows.extend(self.refusal(Part::Record, cx).map(Div::into_any_element));
        let Some(keep) = draft.record else {
            return rows;
        };
        let set = Part::Record.set(&self.number, &draft.settings());
        let wrong = check_calls(&set).into_iter().next();
        let reason = self.reason(window, cx);
        reason.update(cx, |field, cx| {
            if field.text(cx).trim() != draft.reason.trim() {
                field.set_text(&draft.reason, cx);
            }
            field.set_bad(wrong.is_some(), cx);
        });
        let language = self.pick(Pick::RecordLanguage, WIDE, draft, window, cx);
        let hear = match wrong {
            Some(wrong) => mistake(wrong.why, cx).text_body(),
            None => {
                let first = before_recording(&draft.record_language, keep).unwrap_or_default();
                let said = format!("{first} {}", draft.reason.trim());
                heard(said, cx)
            }
        };
        let reason = div().flex_none().w(px(WIDE)).child(reason);
        let fields = fields()
            .child(field("Reason", reason, cx))
            .child(field("Language", language, cx))
            .child(hear.mt(px(4.0)));
        rows.push(fields.into_any_element());
        rows
    }
}

/// What both people hear before the call is recorded.
fn heard(said: String, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let before = "Both people hear: ";
    let range = before.len()..before.len() + said.len();
    let style = HighlightStyle {
        color: Some(colors.ink),
        font_weight: Some(FontWeight::MEDIUM),
        ..HighlightStyle::default()
    };
    let words = StyledText::new(format!("{before}{said}")).with_highlights([(range, style)]);
    div().text_body().text_color(colors.soft).child(words)
}
