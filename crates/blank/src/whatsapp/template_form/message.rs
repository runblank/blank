//! The message of a template: what stands above it, and its words with their variables.

use blank_ui::PickChoice;
use blank_whatsapp::{
    Header, Template, VariableKind,
    rules::{
        template::{HeaderKind, LONGEST_HEADER, keeps, most_body, rename_variables},
        text::variables,
    },
};
use gpui::{Context, Div, IntoElement, Window, prelude::*};

use super::{TemplateForm, fields::Offer, words::read};
use crate::whatsapp::parts::{
    FormArea, FormCell, FormText, form_section, next_variable, variable_name,
};

/// How high the field for the message is.
const MESSAGE_HEIGHT: f32 = 128.0;
/// What can stand above the message, as the form calls it.
fn header_name(kind: HeaderKind) -> &'static str {
    match kind {
        HeaderKind::None => "None",
        HeaderKind::Text => "Text",
        HeaderKind::Image => "Image",
        HeaderKind::Video => "Video",
        HeaderKind::Gif => "GIF",
        HeaderKind::Document => "Document",
        HeaderKind::Location => "Location",
    }
}

/// How variables can be written, with the words of the choice.
const VARIABLES: [(VariableKind, &str); 2] = [
    (VariableKind::Number, "Number"),
    (VariableKind::Name, "Name"),
];

impl TemplateForm {
    /// The section with the message and what stands around it.
    pub(super) fn message(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let keeps = keeps(&self.template.kind, self.template.category);
        let has_header = keeps.headers.len() > 1 || keeps.headers != [HeaderKind::None];
        let header = has_header.then(|| self.header_field(window, cx));
        let variables = self.variables_field(window, cx);
        let top = self.header_words(window, cx);
        let most = most_body(&self.template.kind);
        let body = self.area(
            "body",
            |window, cx| FormArea::new(MESSAGE_HEIGHT, most, window, cx).with_signs(),
            window,
            cx,
        );
        body.update(cx, |body, cx| body.set_max(most, cx));
        form_section(false, cx)
            .children(header.map(|field| FormCell::new("Header").optional().child(field)))
            .child(FormCell::new("Type of variable").child(variables))
            .children(top)
            .child(
                self.cell("Body", "body", cx)
                    .columns(4)
                    .grave_warnings()
                    .child(body),
            )
    }

    fn header_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let choices = keeps(&self.template.kind, self.template.category).headers;
        let choices = choices.iter().map(|kind| {
            let name = header_name(*kind);
            PickChoice::new(name, name)
        });
        self.pick(
            "header",
            Offer::new(choices, header_name(HeaderKind::of(&self.template.header))),
            Self::set_header,
            window,
            cx,
        )
    }

    fn set_header(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Header::Text { text } = &self.template.header {
            self.header_text.clone_from(text);
        }
        let choices = keeps(&self.template.kind, self.template.category).headers;
        let taken = choices.iter().find(|kind| header_name(**kind) == name);
        self.template.header = match taken {
            Some(HeaderKind::Text) => Header::Text {
                text: self.header_text.clone(),
            },
            Some(HeaderKind::Image) => Header::Image { file: None },
            Some(HeaderKind::Video) => Header::Video { file: None },
            Some(HeaderKind::Gif) => Header::Gif { file: None },
            Some(HeaderKind::Document) => Header::Document { file: None },
            Some(HeaderKind::Location) => Header::Location { place: None },
            Some(HeaderKind::None) | None => Header::None,
        };
        self.mistakes.forget("header.file");
        self.changed(cx);
    }

    /// The words at the top, when it is a text.
    fn header_words(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<FormCell> {
        let Header::Text { text } = &self.template.header else {
            return None;
        };
        let takes = variables(text).is_empty();
        let field = self.line(
            "header.text",
            |window, cx| FormText::counted(LONGEST_HEADER, window, cx).with_variable(),
            window,
            cx,
        );
        field.update(cx, |field, cx| field.set_takes_variable(takes, cx));
        let cell = self.cell("Header text", "header.text", cx);
        Some(cell.columns(4).grave_warnings().child(field))
    }

    fn variables_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = self.template.variables;
        let chosen = VARIABLES.iter().find(|(kind, _)| *kind == chosen);
        self.pick(
            "variables",
            Offer::new(
                VARIABLES.map(|(_, name)| PickChoice::new(name, name)),
                chosen.map_or("", |(_, name)| *name),
            ),
            |this, key, cx| {
                if let Some((kind, _)) = VARIABLES.iter().find(|(_, name)| *name == key) {
                    name_variables(&mut this.template, *kind);
                    this.changed(cx);
                }
            },
            window,
            cx,
        )
    }

    /// Puts a new variable where the caret is.
    pub(super) fn add_variable(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.template.variables;
        let text = read(&self.template, at).unwrap_or_default();
        let new = next_variable(&text, kind);
        if let Some((field, _)) = self.fields.get(at) {
            field.clone().insert(&new, window, cx);
        }
    }
}

/// Writes all variables as numbers or as names, and takes their samples along.
fn name_variables(template: &mut Template, kind: VariableKind) {
    if template.variables == kind {
        return;
    }
    template.variables = kind;
    let name = |place| variable_name(place, kind);
    (template.body, template.samples) = rename_variables(&template.body, &template.samples, name);
    if let Header::Text { text } = &mut template.header {
        (*text, template.header_samples) = rename_variables(text, &template.header_samples, name);
    }
}
