//! A template as a form or an agent gives it, in the one shape that is checked and kept.

use std::path::PathBuf;

use blank_whatsapp::{
    Category, FileRef, Header, Refusal, SaveTemplate, Template, TemplateKind, VariableKind,
    language_called, language_code,
    rules::{files::Attached, template::settle, text::variables},
};

use super::{
    given::{button, special_kind, take},
    library,
};
use crate::whatsapp::{
    files::{self, Found, Goes, wont_work},
    functions::{By, Work},
};

/// A template, before it is checked.
pub(super) struct Written {
    pub(super) template: Template,
    /// The file at its top, as it was found.
    pub(super) file: Option<Found>,
    /// What can't even be put into a template.
    pub(super) wrong: Vec<Refusal>,
}

impl Written {
    pub(super) async fn read(work: &Work, with: SaveTemplate) -> Written {
        let mut made = Written {
            template: Template::default(),
            file: None,
            wrong: Vec::new(),
        };
        match with.form {
            Some(form) => {
                made.template = *form;
                made.find_file(work);
            }
            None => made.fill(work, with).await,
        }
        let template = &mut made.template;
        template.name = template.name.trim().to_string();
        if let Some(name) = language_called(&template.language) {
            template.language = name.to_string();
        }
        if language_code(&template.language).is_none() {
            let why = wont_work("language", &template.language);
            made.wrong.push(why);
        }
        settle(template);
        made.still_ready(work).await;
        made
    }

    /// Takes over what an agent gives.
    async fn fill(&mut self, work: &Work, with: SaveTemplate) {
        let mut samples = with.samples;
        let header_samples = take(&mut samples, "header.");
        let addresses = take(&mut samples, "button.");
        let parts = with.parts.unwrap_or_default();
        self.template = Template {
            name: with.name,
            language: with.language,
            category: with.category,
            body: with.text,
            header_samples,
            samples,
            ..Template::default()
        };
        self.top(work, parts.header.trim());
        let template = &mut self.template;
        template.footer = parts.footer;
        let buttons = parts.buttons.into_iter().enumerate();
        template.buttons = buttons
            .map(|(place, given)| button(given, addresses.get(&place.to_string())))
            .collect();
        let by_name = |name: &String| name.parse::<u32>().is_err();
        if variables(&template.body).iter().any(by_name) {
            template.variables = VariableKind::Name;
        }
        if let Some(special) = with.special {
            self.wrong.extend(special_kind(&mut self.template, special));
        }
        if let Some(name) = with.ready_template {
            self.begin_with(work, name).await;
        }
        if self.template.category == Category::Authentication {
            self.template.kind = TemplateKind::CopyCode;
        }
    }

    /// What an agent puts at the top: words, or the path of a file.
    fn top(&mut self, work: &Work, given: &str) {
        let is_path = given.starts_with('/') || Attached::of(given).is_some();
        self.template.header = match (given, is_path) {
            ("", _) => Header::None,
            (text, false) => Header::Text {
                text: text.to_string(),
            },
            (path, true) => {
                let file = FileRef {
                    path: Some(path.to_string()),
                    name: path.rsplit('/').next().unwrap_or(path).to_string(),
                    ..FileRef::default()
                };
                match Attached::of(path) {
                    Some(Attached::Photo) => Header::Image { file: Some(file) },
                    Some(Attached::Video) => Header::Video { file: Some(file) },
                    _ => Header::Document { file: Some(file) },
                }
            }
        };
        self.find_file(work);
    }

    /// Looks for the file at the top: where a form handed it over, or in the folders of an agent.
    fn find_file(&mut self, work: &Work) {
        let Some(file) = self.template.header.file_mut() else {
            return;
        };
        let workspace = workspace(work);
        self.file = match work.by {
            By::Hand => files::handed_over(&workspace, file),
            By::Agent { turn } => file.path.as_deref().and_then(|path| {
                let turn = work.shared.file_turn(turn)?;
                files::named(&workspace, &turn.folders(), path)
            }),
        };
        match &self.file {
            Some(found) => *file = found.file.clone(),
            None => {
                let wrong = match (work.by, &file.path) {
                    (By::Agent { .. }, Some(path)) => {
                        let why = format!("There is no file {path} in the folders you may use.");
                        Refusal::at("header.file", why)
                    }
                    _ => wont_work("header.file", &file.name),
                };
                file.path = None;
                self.wrong.push(wrong);
            }
        }
    }

    /// Starts from a ready template. What the agent gives takes the place of what it says.
    async fn begin_with(&mut self, work: &Work, name: String) {
        let ready = match library::named(work, &name, &self.template.language).await {
            Ok(Some(ready)) => ready,
            Ok(None) => {
                let why = format!("There is no ready template named {name}.");
                let why = Refusal::at("ready_template", why).next("find_ready_template");
                return self.wrong.push(why);
            }
            Err(why) => return self.wrong.extend(why),
        };
        let (mine, ready) = (&mut self.template, &ready.template);
        if mine.body.trim().is_empty() {
            mine.body.clone_from(&ready.body);
        }
        if mine.samples.is_empty() {
            mine.samples.clone_from(&ready.samples);
        }
        if mine.header == Header::None {
            mine.header.clone_from(&ready.header);
        }
        if mine.footer.trim().is_empty() {
            mine.footer.clone_from(&ready.footer);
        }
        if mine.buttons.is_empty() {
            mine.buttons.clone_from(&ready.buttons);
        }
        for (mine, ready) in mine.buttons.iter_mut().zip(&ready.buttons) {
            if mine.kind == ready.kind && mine.text.trim().is_empty() {
                mine.text.clone_from(&ready.text);
            }
        }
        mine.ready = Some(name);
    }

    /// Meta approves a ready template at once only as long as its words stay. While the library
    /// can't be read nobody knows, and it is looked up again when the template is submitted.
    async fn still_ready(&mut self, work: &Work) {
        let Ok(ready) = library::still(work, &self.template).await else {
            return;
        };
        self.template.ready = ready.as_ref().map(|ready| ready.template.name.clone());
        self.template.ready_types = ready
            .map(|ready| ready.template.ready_types)
            .unwrap_or_default();
    }
}

/// The folder whose files the messages and the templates hold.
pub(super) fn workspace(work: &Work) -> PathBuf {
    work.shared.folder().map(PathBuf::from).unwrap_or_default()
}

/// What a file at the top goes out as.
pub(super) fn goes(header: &Header) -> Goes {
    Goes::As(match header {
        Header::Image { .. } => Attached::Photo,
        Header::Video { .. } | Header::Gif { .. } => Attached::Video,
        _ => Attached::Document,
    })
}
