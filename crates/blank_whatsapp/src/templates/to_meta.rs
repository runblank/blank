//! A template as Meta wants it for its review.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::{
    ButtonKind, Category, Header, Template, TemplateButton, TemplateKind, VariableKind, digits,
    language_code, rules::text::variables,
};

use super::special::{self, ORDER_STATUS};

/// What has to be looked up before Meta can be given a template.
#[derive(Clone, Copy, Debug, Default)]
pub struct TemplateIds<'a> {
    /// Meta's name for the sample file at the top, once it was uploaded.
    pub file: Option<&'a str>,
    /// The same for the file of each card, in their order.
    pub cards: &'a [String],
    /// Meta's id of the flow that a button opens.
    pub flow: Option<&'a str>,
    /// The calling code for a phone number without one, such as 91.
    pub country: &'a str,
}

impl Category {
    /// The category as Meta's service writes it.
    pub fn code(self) -> &'static str {
        match self {
            Category::Marketing => "MARKETING",
            Category::Utility => "UTILITY",
            Category::Authentication => "AUTHENTICATION",
        }
    }
}

impl Template {
    /// The whole template for its first review. Nothing when a sample file wasn't uploaded.
    pub fn for_review(&self, ids: &TemplateIds) -> Option<Value> {
        let mut whole = self.for_edit(ids)?;
        whole["name"] = self.name.as_str().into();
        whole["language"] = self.language_code().into();
        if self.kind == TemplateKind::OrderStatus {
            whole["sub_category"] = ORDER_STATUS.into();
        }
        Some(whole)
    }

    /// What replaces a template that Meta has already.
    pub fn for_edit(&self, ids: &TemplateIds) -> Option<Value> {
        let named = self.variables == VariableKind::Name && !self.variables_used().is_empty();
        let mut whole = json!({
            "category": self.category.code(),
            "parameter_format": if named { "NAMED" } else { "POSITIONAL" },
            "components": self.components(ids)?,
        });
        if let Some(seconds) = self.deliver_within {
            whole["message_send_ttl_seconds"] = seconds.into();
        }
        Some(whole)
    }

    /// A ready template whose words stay as Meta wrote them. Only the addresses and the phone
    /// number behind its buttons are the business's own.
    pub fn for_ready(&self, ids: &TemplateIds) -> Option<Value> {
        let inputs: Vec<Value> = self
            .buttons
            .iter()
            .filter_map(|button| match button.kind {
                ButtonKind::Website => {
                    let (address, sample) = address(button);
                    let mut url = json!({ "base_url": address });
                    if let Some(sample) = sample {
                        url["url_suffix_example"] = sample.into();
                    }
                    Some(json!({ "type": "URL", "url": url }))
                }
                ButtonKind::PhoneNumber => Some(json!({
                    "type": "PHONE_NUMBER",
                    "phone_number": phone(button, ids.country),
                })),
                _ => None,
            })
            .collect();
        let mut whole = json!({
            "name": self.name,
            "language": self.language_code(),
            "category": self.category.code(),
            "library_template_name": self.ready.as_ref()?,
        });
        if !inputs.is_empty() {
            whole["library_template_button_inputs"] = inputs.into();
        }
        Some(whole)
    }

    /// The variables in the header and in the message.
    fn variables_used(&self) -> Vec<String> {
        let mut used = variables(&self.body);
        if let Header::Text { text } = &self.header {
            used.extend(variables(text));
        }
        used
    }

    fn language_code(&self) -> &str {
        language_code(&self.language).unwrap_or(&self.language)
    }

    fn components(&self, ids: &TemplateIds) -> Option<Vec<Value>> {
        if self.category == Category::Authentication {
            return Some(self.login_code());
        }
        if self.kind != TemplateKind::Default {
            return special::for_meta(self, ids);
        }
        let mut parts = Vec::new();
        parts.extend(self.header_for_meta(ids)?);
        parts.push(self.body_for_meta());
        parts.extend(self.footer_for_meta());
        let asks = |button: &TemplateButton| button.kind == ButtonKind::CallPermission;
        if self.buttons.iter().any(asks) {
            parts.push(json!({ "type": "CALL_PERMISSION_REQUEST" }));
        }
        let buttons: Vec<Value> = self
            .buttons
            .iter()
            .filter_map(|button| button_for_meta(button, ids))
            .collect();
        if !buttons.is_empty() {
            parts.push(json!({ "type": "BUTTONS", "buttons": buttons }));
        }
        Some(parts)
    }

    pub(super) fn body_for_meta(&self) -> Value {
        self.text("BODY", "body_text", &self.body, &self.samples)
    }

    pub(super) fn footer_for_meta(&self) -> Option<Value> {
        let has_one = !self.footer.trim().is_empty();
        has_one.then(|| json!({ "type": "FOOTER", "text": self.footer }))
    }

    /// What stands at the top. Nothing at all when its file is missing.
    pub(super) fn header_for_meta(&self, ids: &TemplateIds) -> Option<Option<Value>> {
        let format = match &self.header {
            Header::None => return Some(None),
            Header::Location { .. } => {
                return Some(Some(json!({ "type": "HEADER", "format": "LOCATION" })));
            }
            Header::Text { text } => {
                let mut part = self.text("HEADER", "header_text", text, &self.header_samples);
                part["format"] = "TEXT".into();
                return Some(Some(part));
            }
            Header::Image { .. } => "IMAGE",
            Header::Video { .. } => "VIDEO",
            Header::Gif { .. } => "GIF",
            Header::Document { .. } => "DOCUMENT",
        };
        Some(Some(json!({
            "type": "HEADER",
            "format": format,
            "example": { "header_handle": [ids.file?] },
        })))
    }

    /// A text with a sample for each of its variables. Numbers go by their order, names by their
    /// names.
    fn text(
        &self,
        part: &str,
        example: &str,
        text: &str,
        samples: &BTreeMap<String, String>,
    ) -> Value {
        let mut whole = json!({ "type": part, "text": text });
        let mut names = variables(text);
        if names.is_empty() {
            return whole;
        }
        let sample = |name: &String| samples.get(name).cloned().unwrap_or_default();
        let mut examples = Map::new();
        match self.variables {
            VariableKind::Name => {
                let named = names
                    .iter()
                    .map(|name| json!({ "param_name": name, "example": sample(name) }));
                examples.insert(format!("{example}_named_params"), named.collect());
            }
            VariableKind::Number => {
                names.sort_by_key(|name| name.parse::<u32>().unwrap_or(u32::MAX));
                let all: Value = names.iter().map(sample).collect();
                // Meta wants the samples of a message in a list of their own.
                let all = if part == "BODY" { json!([all]) } else { all };
                examples.insert(example.to_string(), all);
            }
        }
        whole["example"] = examples.into();
        whole
    }

    /// A login code has Meta's own words, so there is only to choose which of them.
    fn login_code(&self) -> Vec<Value> {
        let code = &self.code;
        let mut parts =
            vec![json!({ "type": "BODY", "add_security_recommendation": code.security })];
        if let Some(minutes) = code.expires_minutes {
            parts.push(json!({ "type": "FOOTER", "code_expiration_minutes": minutes }));
        }
        let mut button = json!({ "type": "OTP", "otp_type": "COPY_CODE", "text": code.button });
        special::fill_in(&self.kind, &mut button);
        parts.push(json!({ "type": "BUTTONS", "buttons": [button] }));
        parts
    }
}

/// A button as Meta reads it. Whether the business may call is no button there.
pub(super) fn button_for_meta(button: &TemplateButton, ids: &TemplateIds) -> Option<Value> {
    let text = button.kind.own_text().unwrap_or(&button.text);
    Some(match button.kind {
        ButtonKind::Reply | ButtonKind::StopPromotions => {
            json!({ "type": "QUICK_REPLY", "text": text })
        }
        ButtonKind::Website => {
            let (address, sample) = address(button);
            let mut whole = json!({ "type": "URL", "text": text, "url": address });
            if let Some(sample) = sample {
                whole["example"] = json!([sample]);
            }
            whole
        }
        ButtonKind::WhatsAppCall => json!({ "type": "VOICE_CALL", "text": text }),
        ButtonKind::PhoneNumber => json!({
            "type": "PHONE_NUMBER",
            "text": text,
            "phone_number": phone(button, ids.country),
        }),
        ButtonKind::Flow => match ids.flow {
            Some(id) => json!({ "type": "FLOW", "text": text, "flow_id": id }),
            None => json!({ "type": "FLOW", "text": text, "flow_name": button.value }),
        },
        ButtonKind::CopyCode => json!({ "type": "COPY_CODE", "example": button.value.trim() }),
        ButtonKind::ShareContact => json!({ "type": "REQUEST_CONTACT_INFO" }),
        ButtonKind::CallPermission => return None,
    })
}

/// The address behind a button, and its sample when its end differs for each person.
fn address(button: &TemplateButton) -> (String, Option<String>) {
    let address = button.value.trim().to_string();
    match button.dynamic {
        true => (address + "{{1}}", Some(button.sample.trim().to_string())),
        false => (address, None),
    }
}

/// The whole phone number behind a button.
fn phone(button: &TemplateButton, country: &str) -> String {
    let code = match (button.value.trim().strip_prefix('+'), &button.country) {
        (Some(_), _) => "",
        (None, own) if own.is_empty() => country,
        (None, own) => own,
    };
    format!("+{}{}", digits(code), digits(&button.value))
}
