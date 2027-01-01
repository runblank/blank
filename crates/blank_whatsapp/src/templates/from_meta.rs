//! A template as Meta lists it.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    ButtonKind, Category, CodeText, FileRef, Header, HighestPrice, Location, OfferChanges,
    Template, TemplateButton, TemplateKind, VariableKind, language_called,
    rules::{template::keeps, text::variables},
};

use super::{
    files::AT_TOP,
    special_read,
    state::{TemplateState, rejected_because},
};

/// A template with how it stands at Meta. It has no `Debug`, so that its words are never
/// printed by accident.
#[derive(Clone, PartialEq)]
pub struct TemplateAtMeta {
    pub id: String,
    pub state: TemplateState,
    /// Why Meta rejected it.
    pub why: Option<String>,
    /// `High`, `Medium`, `Low` or `pending`.
    pub quality: Option<&'static str>,
    /// What it says, without what Meta doesn't tell: whose sample file it is, and what may be
    /// changed in it.
    pub template: Template,
    /// Where its sample files can be fetched from for a while, by the fields they stand in.
    pub files: BTreeMap<String, String>,
    /// The category it had before Meta moved it, and the one it will be moved to.
    pub moved_from: Option<Category>,
    pub moves_to: Option<Category>,
    /// When something about it changed last, in seconds since 1970 (UTC).
    pub changed_at: Option<i64>,
}

impl Category {
    /// Reads the category as Meta's service writes it.
    pub fn read(code: &str) -> Option<Category> {
        [
            Category::Marketing,
            Category::Utility,
            Category::Authentication,
        ]
        .into_iter()
        .find(|category| category.code().eq_ignore_ascii_case(code))
    }

    /// The category with the name that [`Category::name`] gives.
    pub fn named(name: &str) -> Option<Category> {
        Category::read(name)
    }
}

/// How good Meta finds a template, as it is kept.
fn quality(code: &str) -> Option<&'static str> {
    match code {
        "GREEN" => Some("High"),
        "YELLOW" => Some("Medium"),
        "RED" => Some("Low"),
        "UNKNOWN" => Some("pending"),
        _ => None,
    }
}

impl TemplateAtMeta {
    /// What Meta has to be asked for, so that a template can be read.
    pub const FIELDS: &'static str = "id,name,language,status,category,components,\
         parameter_format,quality_score,rejected_reason,previous_category,correct_category,sub_category,\
         message_send_ttl_seconds,library_template_name,last_updated_time,\
         degrees_of_freedom_spec,optimization_spec";

    /// Reads one template of Meta's list. Nothing for one that is being deleted, or that says
    /// too little to be one.
    pub fn read(said: &Value) -> Option<TemplateAtMeta> {
        let text = |name: &str| said[name].as_str().unwrap_or_default();
        let id = text("id");
        let name = text("name");
        let state = TemplateState::read(text("status"))?;
        if id.is_empty() || name.is_empty() {
            return None;
        }
        let category = Category::read(text("category"))?;
        let mut template = Template {
            name: name.to_string(),
            language: language(text("language")),
            category,
            variables: match text("parameter_format") {
                "NAMED" => VariableKind::Name,
                _ => VariableKind::Number,
            },
            deliver_within: said["message_send_ttl_seconds"]
                .as_u64()
                .and_then(|seconds| u32::try_from(seconds).ok()),
            ready: said["library_template_name"].as_str().map(str::to_string),
            ..Template::default()
        };
        if category == Category::Marketing {
            template.changes = OfferChanges::default().read(&said[OfferChanges::AT_META]);
            template.highest_price = HighestPrice::read(&said[HighestPrice::AT_META]);
        }
        let parts = said["components"].as_array();
        let parts: &[Value] = parts.map(Vec::as_slice).unwrap_or_default();
        let file = fill(&mut template, parts);
        let mut files: BTreeMap<_, _> = special_read::files(said).collect();
        files.extend(file.map(|file| (AT_TOP.to_string(), file)));
        if let Some(kind) = special_read::read(category, said) {
            // What a kind has fields for stands among the buttons too.
            if !keeps(&kind, category).buttons {
                template.buttons.clear();
            }
            template.kind = kind;
        }
        let other = |name: &str| Category::read(text(name)).filter(|other| *other != category);
        Some(TemplateAtMeta {
            id: id.to_string(),
            why: match state {
                TemplateState::Rejected => rejected_because(text("rejected_reason"), ""),
                _ => None,
            },
            state,
            quality: quality(said["quality_score"]["score"].as_str().unwrap_or_default()),
            template,
            files,
            moved_from: other("previous_category"),
            moves_to: other("correct_category"),
            changed_at: said["last_updated_time"].as_i64(),
        })
    }
}

/// The language by its name, or by Meta's code when Blank doesn't know it. Meta writes some
/// codes with a line in the middle.
pub(super) fn language(code: &str) -> String {
    let code = code.replace('-', "_");
    language_called(&code).map_or(code, str::to_string)
}

/// Fills in the parts of a template, and gives the address of the file at its top.
fn fill(template: &mut Template, parts: &[Value]) -> Option<String> {
    let mut file = None;
    let login = template.category == Category::Authentication;
    if login {
        template.kind = TemplateKind::CopyCode;
        template.code = CodeText {
            security: false,
            expires_minutes: None,
            ..CodeText::default()
        };
    }
    for part in parts {
        let text = || part["text"].as_str().unwrap_or_default().to_string();
        match part["type"].as_str().unwrap_or_default() {
            "HEADER" => {
                template.header = header(part);
                template.header_samples = samples(part, "header_text", &text());
                let of_file = part["example"]["header_handle"][0].as_str();
                file = of_file.map(str::to_string);
            }
            "BODY" => {
                template.body = text();
                template.samples = samples(part, "body_text", &template.body);
                if login {
                    template.code.security = part["add_security_recommendation"] == true;
                }
            }
            "FOOTER" => {
                template.footer = text();
                if login {
                    let minutes = part["code_expiration_minutes"].as_u64();
                    template.code.expires_minutes =
                        minutes.and_then(|minutes| u32::try_from(minutes).ok());
                }
            }
            "BUTTONS" => {
                let buttons = part["buttons"].as_array().into_iter().flatten();
                if login {
                    let text = buttons.filter_map(|button| button["text"].as_str()).next();
                    template.code.button = text.unwrap_or_default().to_string();
                } else {
                    template.buttons.extend(buttons.filter_map(button));
                }
            }
            "CALL_PERMISSION_REQUEST" => {
                let kind = ButtonKind::CallPermission;
                let text = kind.own_text().unwrap_or_default();
                template.buttons.push(TemplateButton::new(kind, text));
            }
            _ => {}
        }
    }
    file
}

/// What stands at the top. Its file is only known by name until Blank has it.
fn header(part: &Value) -> Header {
    let file = Some(FileRef::default());
    match part["format"].as_str().unwrap_or_default() {
        "TEXT" => Header::Text {
            text: part["text"].as_str().unwrap_or_default().to_string(),
        },
        "IMAGE" => Header::Image { file },
        "VIDEO" => Header::Video { file },
        "GIF" => Header::Gif { file },
        "DOCUMENT" => Header::Document { file },
        "LOCATION" => Header::Location {
            place: None::<Location>,
        },
        _ => Header::None,
    }
}

/// The samples of a text by the number or the name of each variable.
fn samples(part: &Value, example: &str, text: &str) -> BTreeMap<String, String> {
    let of = &part["example"];
    if let Some(named) = of[format!("{example}_named_params")].as_array() {
        let pair = |one: &Value| {
            let (name, sample) = (one["param_name"].as_str()?, one["example"].as_str()?);
            Some((name.to_string(), sample.to_string()))
        };
        return named.iter().filter_map(pair).collect();
    }
    // The samples of a message stand in a list of their own, mostly.
    let given = match &of[example][0] {
        Value::Array(given) => given.as_slice(),
        _ => of[example]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default(),
    };
    let mut names = variables(text);
    names.sort_by_key(|name| name.parse::<u32>().unwrap_or(u32::MAX));
    names
        .into_iter()
        .zip(given)
        .filter_map(|(name, sample)| Some((name, sample.as_str()?.to_string())))
        .collect()
}

/// A button, or nothing for one that only a special kind has. A flow is given by Meta's id of
/// it when Meta doesn't give its name.
pub(super) fn button(said: &Value) -> Option<TemplateButton> {
    let text = |name: &str| match &said[name] {
        Value::Array(all) => all.first().and_then(Value::as_str).unwrap_or_default(),
        one => one.as_str().unwrap_or_default(),
    };
    let id = match &said["flow_id"] {
        Value::Number(id) => id.to_string(),
        id => id.as_str().unwrap_or_default().to_string(),
    };
    let stops = ButtonKind::StopPromotions.own_text().unwrap_or_default();
    let (kind, value) = match text("type") {
        "QUICK_REPLY" if text("text") == stops => (ButtonKind::StopPromotions, ""),
        "QUICK_REPLY" => (ButtonKind::Reply, ""),
        "URL" => (ButtonKind::Website, text("url")),
        "VOICE_CALL" => (ButtonKind::WhatsAppCall, ""),
        "PHONE_NUMBER" => (ButtonKind::PhoneNumber, text("phone_number")),
        "FLOW" if text("flow_name").is_empty() => (ButtonKind::Flow, id.as_str()),
        "FLOW" => (ButtonKind::Flow, text("flow_name")),
        "COPY_CODE" => (ButtonKind::CopyCode, text("example")),
        "REQUEST_CONTACT_INFO" => (ButtonKind::ShareContact, ""),
        _ => return None,
    };
    let mut button = TemplateButton::new(kind, kind.own_text().unwrap_or(text("text")));
    button.value = value.to_string();
    if kind == ButtonKind::Website
        && let Some((start, _)) = value.split_once("{{")
    {
        // The sample is either the whole address or only its end.
        let sample = text("example");
        button.sample = match sample.contains("://") {
            true => sample.to_string(),
            false => format!("{start}{sample}"),
        };
        button.value = start.to_string();
        button.dynamic = true;
    }
    Some(button)
}
