//! The message of a template: what stands above it, its words with their variables, a sample
//! for each of them, and the footer.

use blank_ui::PickChoice;
use blank_whatsapp::{
    ButtonKind, Header, Refusal, Template, VariableKind,
    rules::{
        template::{
            HeaderKind, LONGEST_FOOTER, LONGEST_HEADER, keeps, most_body, rename_variables,
        },
        text::{variables, written},
    },
};
use gpui::{Context, Div, Entity, IntoElement, Window, prelude::*};

use super::{TemplateForm, fields::Offer, words::read};
use crate::whatsapp::parts::{
    FormArea, FormCell, FormFieldEvent, FormText, ValueEvent, ValueFields, ValueSlot, form_section,
    next_variable, variable_name,
};

/// How high the field for the message is.
const MESSAGE_HEIGHT: f32 = 128.0;
/// The samples of the header's variables are told apart by this in front of their names.
const IN_HEADER: &str = "header:";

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
        let top = match &self.template.header {
            Header::Text { .. } => self.header_words(window, cx),
            _ => self.header_file(cx),
        };
        let most = most_body(&self.template.kind);
        let body = self.area(
            "body",
            |window, cx| FormArea::new(MESSAGE_HEIGHT, most, window, cx).with_signs(),
            window,
            cx,
        );
        body.update(cx, |body, cx| body.set_max(most, cx));
        let samples = self.samples_field(window, cx);
        let footer = keeps.footer.then(|| self.footer_field(window, cx));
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
            .children(samples)
            .children(footer)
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
        self.stop_uploads(cx);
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

    /// A field for the sample of each variable, when there are any.
    fn samples_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<FormCell> {
        let slots = sample_slots(&self.template);
        let (fields, _) = self.samples.get_or_insert_with(|| {
            let fields = cx.new(|_| ValueFields::new());
            let heard = cx.subscribe_in(&fields, window, |this, fields, event, _, cx| {
                this.sample_said(fields, event, cx);
            });
            (fields, heard)
        });
        let fields = fields.clone();
        let mistakes = slots.iter().flat_map(|slot| {
            let here = self.mistakes.at(&sample_at(&slot.key)).into_iter();
            here.map(|mistake| Refusal {
                at: Some(slot.key.clone()),
                ..mistake.clone()
            })
        });
        let mistakes: Vec<Refusal> = mistakes.collect();
        let none = slots.is_empty();
        fields.update(cx, |fields, cx| {
            fields.set_slots(slots.clone(), window, cx);
            // The template came to say something else than the fields.
            let shown = fields.values(cx);
            if slots
                .iter()
                .any(|slot| shown.get(&slot.key) != Some(&slot.sample))
            {
                fields.start(slots, window, cx);
            }
            fields.set_mistakes(mistakes, cx);
        });
        let cell = FormCell::new("Variable samples").columns(4);
        (!none).then(|| cell.child(self.place_mark("samples")).child(fields))
    }

    fn sample_said(
        &mut self,
        fields: &Entity<ValueFields>,
        event: &ValueEvent,
        cx: &mut Context<Self>,
    ) {
        let at = sample_at(&event.key);
        let value = fields.read(cx).values(cx).remove(&event.key);
        let value = value.unwrap_or_default();
        match event.what {
            FormFieldEvent::Changed => {
                let (samples, name) = match event.key.strip_prefix(IN_HEADER) {
                    Some(name) => (&mut self.template.header_samples, name),
                    None => (&mut self.template.samples, event.key.as_str()),
                };
                if samples.get(name).map_or("", String::as_str) == value {
                    return;
                }
                samples.insert(name.to_string(), value);
                self.mistakes.typed(&at);
                self.changed(cx);
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(&at, !value.is_empty()),
            FormFieldEvent::VariableWanted | FormFieldEvent::Removed => {}
        }
        cx.notify();
    }

    fn footer_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FormCell {
        let buttons = &self.template.buttons;
        // A button that stops promotions brings a footer of its own.
        let locked = buttons
            .iter()
            .any(|button| button.kind == ButtonKind::StopPromotions);
        let field = self.line(
            "footer",
            |window, cx| FormText::counted(LONGEST_FOOTER, window, cx),
            window,
            cx,
        );
        field.update(cx, |field, cx| field.set_disabled(locked, cx));
        self.cell("Footer", "footer", cx)
            .columns(4)
            .optional()
            .child(field)
    }
}

/// What the rules call the sample kept under `key`.
fn sample_at(key: &str) -> String {
    match key.strip_prefix(IN_HEADER) {
        Some(name) => format!("header_samples.{name}"),
        None => format!("samples.{key}"),
    }
}

/// A field for the sample of each variable, those of the header first.
fn sample_slots(template: &Template) -> Vec<ValueSlot> {
    let above = match &template.header {
        Header::Text { text } => variables(text),
        _ => Vec::new(),
    };
    let below = variables(&template.body);
    let mut slots = Vec::with_capacity(above.len() + below.len());
    let in_body = if above.is_empty() { "" } else { "Body " };
    for name in &above {
        slots.push(ValueSlot {
            key: format!("{IN_HEADER}{name}"),
            label: format!("Header {}", written(name)).into(),
            sample: template
                .header_samples
                .get(name)
                .cloned()
                .unwrap_or_default(),
            ..ValueSlot::default()
        });
    }
    for name in below {
        slots.push(ValueSlot {
            label: format!("{in_body}{}", written(&name)).into(),
            sample: template.samples.get(&name).cloned().unwrap_or_default(),
            key: name,
            ..ValueSlot::default()
        });
    }
    slots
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
