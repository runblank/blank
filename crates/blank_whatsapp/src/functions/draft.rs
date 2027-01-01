//! How a template that is written down in a few fields becomes the whole template a form holds.

use serde_json::{Map, Value};

use crate::{
    Category, FileRef, Header, Refusal, SaveTemplate, Template, TemplateButton, TemplateKind,
    VariableKind,
    rules::{template::kinds_of, text},
};

impl SaveTemplate {
    /// The whole template. A file at the top has its path and its name; how large it is has to
    /// be looked up before the template is checked.
    pub fn template(&self) -> Result<Template, Refusal> {
        if let Some(form) = &self.form {
            return Ok((**form).clone());
        }
        let parts = self.parts.clone().unwrap_or_default();
        let (header, header_samples) = self.header(&parts.header);
        Ok(Template {
            name: self.name.clone(),
            language: self.language.clone(),
            category: self.category,
            kind: kind(self.category, self.special.as_ref())?,
            variables: self.variables(),
            header,
            header_samples,
            body: self.text.clone(),
            samples: self.samples.clone(),
            footer: parts.footer,
            buttons: parts
                .buttons
                .into_iter()
                .map(|part| {
                    let mut button = TemplateButton::new(part.kind, part.text);
                    button.value = part.value;
                    self.fill_address(&mut button);
                    button
                })
                .collect(),
            ready: self.ready_template.clone(),
            ..Template::default()
        })
    }

    /// Names, when no variable is a number.
    fn variables(&self) -> VariableKind {
        let names = text::variables(&self.text);
        let is_number = |name: &String| name.bytes().all(|byte| byte.is_ascii_digit());
        match names.is_empty() || names.iter().any(is_number) {
            true => VariableKind::Number,
            false => VariableKind::Name,
        }
    }

    /// What stands at the top: a text with its sample, or a file by its path.
    fn header(&self, header: &str) -> (Header, std::collections::BTreeMap<String, String>) {
        let none = std::collections::BTreeMap::new();
        if header.trim().is_empty() {
            return (Header::None, none);
        }
        let ending = header
            .rsplit_once('.')
            .map(|(_, ending)| ending.to_ascii_lowercase());
        let name = header.rsplit(['/', '\\']).next().unwrap_or(header);
        let file = Some(FileRef {
            path: Some(header.to_string()),
            name: name.to_string(),
            ..FileRef::default()
        });
        let is_path = header.contains(['/', '\\']);
        match ending.as_deref() {
            Some("jpg" | "jpeg" | "png") if is_path => (Header::Image { file }, none),
            Some("mp4") if is_path => (Header::Video { file }, none),
            Some("pdf") if is_path => (Header::Document { file }, none),
            _ => {
                let samples = text::variables(header)
                    .into_iter()
                    .filter_map(|name| Some((name.clone(), self.samples.get(&name)?.clone())))
                    .collect();
                (
                    Header::Text {
                        text: header.to_string(),
                    },
                    samples,
                )
            }
        }
    }

    /// An address that ends with a variable differs for each person. The sample of that variable
    /// makes the sample of the address.
    fn fill_address(&self, button: &mut TemplateButton) {
        let Some((start, name)) = button
            .value
            .strip_suffix("}}")
            .and_then(|value| value.rsplit_once("{{"))
        else {
            return;
        };
        let (start, name) = (start.to_string(), name.to_string());
        if let Some(sample) = self.samples.get(&name) {
            button.sample = format!("{start}{sample}");
        }
        button.value = start;
        button.dynamic = true;
    }
}

/// The special kind with the fields that were given. The others stay as a form starts them, so
/// that the draft shows which there are.
fn kind(category: Category, special: Option<&Map<String, Value>>) -> Result<TemplateKind, Refusal> {
    let kinds = kinds_of(category);
    let usual = kinds.first().cloned().unwrap_or_default();
    let Some(special) = special else {
        return Ok(usual);
    };
    let asked = special
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let name = match asked {
        "code in app" => "one-tap autofill",
        "products" => "several products",
        name => name,
    };
    let Some(found) = kinds
        .iter()
        .find(|kind| kind.name().eq_ignore_ascii_case(name))
    else {
        return Err(Refusal::at(
            "special.kind",
            format!("{asked} won't work here."),
        ));
    };
    let mut fields = match serde_json::to_value(found) {
        Ok(Value::Object(fields)) => fields,
        _ => return Ok(found.clone()),
    };
    for (field, value) in special.iter().filter(|(field, _)| *field != "kind") {
        if !fields.contains_key(field) {
            let at = format!("special.{field}");
            return Err(Refusal::at(at, format!("{field} won't work here.")));
        }
        fields.insert(field.clone(), value.clone());
    }
    serde_json::from_value(Value::Object(fields))
        .map_err(|wrong| Refusal::at("special", wrong.to_string()))
}
