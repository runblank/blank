//! The fields of what a business says about itself.

use blank_protocol::whatsapp::BusinessDetails;
use blank_ui::{
    PickChoice, PickList, PickListSize, TextStyles,
    whatsapp::{Details, Reached},
};
use blank_whatsapp::{
    ReachedAt, SetBusinessDetails,
    rules::selling::{BUSINESS_KINDS, LONGEST_EMAIL, LONGEST_LEGAL_NAME},
};
use gpui::{App, Div, Entity, FocusHandle, Focusable, FontWeight, Window, div, prelude::*, px};

use crate::whatsapp::parts::{FormCell, FormText, Mistakes, form_section};

/// How much fits into the other fields.
const LONGEST_KIND: usize = 128;
const LONGEST_PERSON: usize = 200;
const LONGEST_PHONE: usize = 20;

/// The fields to type in, by the names their mistakes go by.
pub const LEGAL_NAME: &str = "legal_name";
pub const KIND: &str = "kind";
const OFFICER: [(&str, &str, usize, bool); 4] = [
    ("grievance_officer.name", "Name", LONGEST_PERSON, true),
    ("grievance_officer.email", "Email", LONGEST_EMAIL, true),
    (
        "grievance_officer.landline",
        "Landline",
        LONGEST_PHONE,
        false,
    ),
    ("grievance_officer.phone", "Mobile", LONGEST_PHONE, false),
];
const CARE: [(&str, &str, usize, bool); 3] = [
    ("care.email", "Email", LONGEST_EMAIL, true),
    ("care.landline", "Landline", LONGEST_PHONE, true),
    ("care.phone", "Mobile", LONGEST_PHONE, true),
];

/// The kind for which somebody writes down what it is.
const OTHER: &str = "Other";

/// The fields.
pub struct BusinessFields {
    /// Each field to type in, with the name its mistakes go by.
    pub texts: Vec<(&'static str, Entity<FormText>)>,
    pub kind: Entity<PickList>,
    pub registered: bool,
}

impl BusinessFields {
    /// The fields with what the business says now, or those of a registered private company
    /// that says nothing yet.
    pub fn new(details: Option<&BusinessDetails>, window: &mut Window, cx: &mut App) -> Self {
        let registered = details.is_none_or(|details| details.registered);
        let details = details.cloned().unwrap_or_else(|| BusinessDetails {
            kind: BUSINESS_KINDS[0].to_string(),
            ..BusinessDetails::default()
        });
        let known = |kind: &str| kind != OTHER && BUSINESS_KINDS.contains(&kind);
        let (chosen, own) = match known(&details.kind) {
            true => (details.kind.clone(), String::new()),
            false => (OTHER.to_string(), details.kind.clone()),
        };
        let own = if own == OTHER { String::new() } else { own };
        let (officer, care) = (details.grievance_officer, details.care);
        let officer = [
            officer.name,
            officer.email,
            officer.landline,
            officer.mobile,
        ];
        let care = [care.email, care.landline, care.mobile];
        let mut texts = vec![
            (LEGAL_NAME, LONGEST_LEGAL_NAME, details.legal_name),
            (KIND, LONGEST_KIND, own),
        ];
        let reached = OFFICER.iter().zip(officer).chain(CARE.iter().zip(care));
        texts.extend(reached.map(|((name, _, max, _), text)| (*name, *max, text)));
        let texts = texts.into_iter().map(|(name, max, text)| {
            let field = cx.new(|cx| {
                let mut field =
                    FormText::with_input(window, cx, |input| input.with_max_length(max));
                field.set_text(&text, cx);
                field
            });
            (name, field)
        });
        let texts = texts.collect();
        let kinds = BUSINESS_KINDS.map(|kind| PickChoice::new(kind, kind));
        let kind = cx.new(|cx| {
            PickList::new(window, cx)
                .with_size(PickListSize::Tall)
                .with_no_none()
                .with_choices(kinds.into())
                .with_chosen(chosen)
        });
        Self {
            texts,
            kind,
            registered,
        }
    }

    fn text(&self, name: &str, cx: &App) -> String {
        let found = self.texts.iter().find(|(field, _)| *field == name);
        let text = found.map(|(_, field)| field.read(cx).text(cx).trim().to_string());
        text.unwrap_or_default()
    }

    fn chosen_kind<'a>(&self, cx: &'a App) -> &'a str {
        self.kind.read(cx).chosen().unwrap_or_default()
    }

    /// Whether the kind of business leaves open if it is registered.
    pub fn asks_registered(&self, cx: &App) -> bool {
        matches!(self.chosen_kind(cx), "Partnership" | OTHER)
    }

    /// The kind of business, or what somebody calls it when it is another one.
    fn kind(&self, cx: &App) -> String {
        let chosen = self.chosen_kind(cx).to_string();
        let own = (chosen == OTHER).then(|| self.text(KIND, cx));
        own.filter(|own| !own.is_empty()).unwrap_or(chosen)
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        let found = self.texts.iter().find(|(field, _)| *field == name);
        found.map(|(_, field)| field.focus_handle(cx))
    }

    /// Marks the fields with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        for (name, field) in &self.texts {
            let bad = mistakes.is_bad(name);
            field.update(cx, |field, cx| field.set_bad(bad, cx));
        }
    }

    /// What the business says about itself as it stands in the fields.
    pub fn filled(&self, cx: &App) -> SetBusinessDetails {
        let reached = |who: &str| {
            let text = |what: &str| self.text(&format!("{who}.{what}"), cx);
            ReachedAt {
                name: text("name"),
                email: text("email"),
                phone: text("phone"),
                landline: text("landline"),
            }
        };
        SetBusinessDetails {
            legal_name: self.text(LEGAL_NAME, cx),
            kind: self.kind(cx),
            registered: self.asks_registered(cx).then_some(self.registered),
            grievance_officer: reached("grievance_officer"),
            care: reached("care"),
        }
    }

    /// The same as customers read it.
    pub fn shown(&self, cx: &App) -> Details {
        let filled = self.filled(cx);
        let reached = |who: ReachedAt| Reached {
            name: who.name,
            email: who.email,
            landline: who.landline,
            mobile: who.phone,
        };
        let name = Some(filled.legal_name).filter(|name| !name.is_empty());
        Details {
            legal_name: name.unwrap_or_else(|| "Legal name".to_string()),
            kind: filled.kind,
            grievance_officer: reached(filled.grievance_officer),
            care: reached(filled.care),
        }
    }

    fn cell(&self, name: &str, label: &'static str, mistakes: &Mistakes) -> FormCell {
        let field = self.texts.iter().find(|(field, _)| *field == name);
        let field = field.map(|(_, field)| field.clone());
        let cell = FormCell::new(label).mistakes(mistakes.at(name));
        cell.children(field)
    }

    /// Who the business is. `registered` is the box to tick, where its kind asks for one.
    pub fn business(
        &self,
        registered: Option<impl IntoElement>,
        mistakes: &Mistakes,
        cx: &App,
    ) -> Div {
        let own = (self.chosen_kind(cx) == OTHER).then(|| self.cell(KIND, "What kind", mistakes));
        // It stands beside the field that has a label.
        let registered = registered.map(|tick| {
            let room = div().pt(px(24.0)).child(tick);
            FormCell::new("").child(room)
        });
        form_section(true, cx)
            .child(self.cell(LEGAL_NAME, "Legal name", mistakes))
            .child(FormCell::new("Kind of business").child(self.kind.clone()))
            .children(own)
            .children(registered)
    }

    /// The people customers can turn to.
    pub fn people(&self, mistakes: &Mistakes, cx: &App) -> [Div; 2] {
        let officer = ("Grievance officer", &OFFICER[..]);
        [officer, ("Customer care", &CARE[..])].map(|(title, fields)| {
            let title = div()
                .col_span(4)
                .mb(px(-6.0))
                .text_body()
                .line_height(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title);
            let cells = fields.iter().map(|(name, label, _, needed)| {
                let cell = self.cell(name, label, mistakes);
                if *needed { cell } else { cell.optional() }
            });
            form_section(false, cx).child(title).children(cells)
        })
    }
}
