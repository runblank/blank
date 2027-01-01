//! What Meta is asked with when a template goes to its review.

use std::{fs, path::PathBuf};

use blank_core::file_field::path_in;
use blank_db::{Database, WhatsAppTemplate};
use blank_whatsapp::{ButtonKind, Refusal, Template, TemplateButton, TemplateIds};
use reqwest::Method;
use serde_json::Value;

use super::{library, now::Now, offer::OfferSetting};
use crate::{
    shared::Shared,
    whatsapp::{
        files::wont_work,
        functions::{Work, broke},
        meta::{Meta, MetaError},
    },
};

/// What Meta has beside a template: its sample files, and the form that a button opens.
pub(in crate::whatsapp) struct Handed {
    file: Option<String>,
    cards: Vec<String>,
    flow: Option<String>,
}

impl Handed {
    /// Uploads the sample files, unless Meta has them already, and looks up the rest.
    pub(in crate::whatsapp) async fn of(
        shared: &Shared,
        db: &Database,
        meta: &Meta<'_>,
        template: &Template,
        with_files: bool,
    ) -> Result<Handed, Vec<Refusal>> {
        let workspace = shared.folder().map(PathBuf::from).unwrap_or_default();
        let (mut file, mut cards) = (None, Vec::new());
        let files = if with_files {
            template.files()
        } else {
            Vec::new()
        };
        for sample in files {
            let named = sample.file;
            let gone = || vec![wont_work(&sample.at, &named.name)];
            let path = named.path.as_deref();
            let at = path.and_then(|path| path_in(&workspace, path));
            let at = at.ok_or_else(gone)?;
            let bytes = tokio::task::spawn_blocking(move || fs::read(at)).await;
            let bytes = bytes.map_err(|error| broke(error.into()))?;
            let bytes = bytes.map_err(|_| gone())?;
            let handed = meta.hand_over(&named.name, &named.mime, bytes);
            let handed = handed.await.map_err(|no| vec![no.refusal()])?;
            match sample.is_at_top() {
                true => file = Some(handed),
                false => cards.push(handed),
            }
        }
        let opens = |button: &&TemplateButton| button.kind == ButtonKind::Flow;
        let flow = match template.buttons.iter().find(opens) {
            Some(button) => {
                let flows = db.whatsapp_flow_names().await.map_err(broke)?;
                let flow = flows.into_iter().find(|(_, name)| *name == button.value);
                flow.map(|(id, _)| id)
            }
            None => None,
        };
        Ok(Handed { file, cards, flow })
    }

    /// `country` is the calling code of phone numbers that are written without one.
    pub(in crate::whatsapp) fn ids<'a>(&'a self, country: &'a str) -> TemplateIds<'a> {
        TemplateIds {
            file: self.file.as_deref(),
            cards: &self.cards,
            flow: self.flow.as_deref(),
            country,
        }
    }
}

/// What Meta is asked with.
pub(super) struct Asked {
    account: String,
    path: String,
    with: Value,
}

impl Asked {
    /// Looks up what Meta needs beside the template, and uploads its sample files.
    pub(super) async fn prepare(
        work: &Work,
        now: &Now,
        row: &WhatsAppTemplate,
        template: &Template,
        setting: &OfferSetting,
    ) -> Result<Asked, Vec<Refusal>> {
        let no = |no: MetaError| vec![no.refusal()];
        let account = now.account.as_ref().ok_or(MetaError::NoKey).map_err(no)?;
        let meta = Meta::of(&work.shared, &account.id).map_err(no)?;
        let new = row.meta_id.is_none();
        let ready = new && library::still(work, template).await?.is_some();
        let handed = Handed::of(&work.shared, &work.db, &meta, template, !ready).await?;
        let ids = handed.ids(now.country());
        let (path, with) = match &row.meta_id {
            Some(id) => (id.clone(), template.for_edit(&ids)),
            None => {
                let with = match ready {
                    true => template.for_ready(&ids),
                    false => template.for_review(&ids),
                };
                (format!("{}/message_templates", account.id), with)
            }
        };
        let kind = template.kind.name();
        let mut with = with.ok_or_else(|| vec![wont_work("kind", kind)])?;
        if let Value::Object(with) = &mut with {
            setting.put(with);
        }
        Ok(Asked {
            account: account.id.clone(),
            path,
            with,
        })
    }

    pub(super) async fn ask(&self, work: &Work) -> Result<Value, MetaError> {
        let meta = Meta::of(&work.shared, &self.account)?;
        meta.ask(Method::POST, &self.path, &self.with).await
    }
}
