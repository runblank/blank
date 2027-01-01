//! Templates: Blank's copy of them, what Meta tells about them, and what a person or an agent
//! does with them.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_whatsapp::{Refusal, Stands, TemplatePicked, refusals::templates::in_use};

use super::functions::{Work, broke};

pub(super) mod asked;
pub(super) mod change;
pub(super) mod compare;
pub(super) mod copy;
pub(super) mod delete;
pub(super) mod figures;
pub(super) mod file;
mod given;
mod group_link;
pub(super) mod groups;
pub(super) mod library;
mod meta_groups;
mod now;
pub(super) mod offer;
mod row;
pub(super) mod save;
mod special;
pub(super) mod submit;
pub(super) mod told;
mod written;

pub(super) use now::country;
pub(super) use row::template;

/// The template with this name and language, when the person sees one.
async fn find(
    work: &Work,
    name: &str,
    language: &str,
) -> Result<Option<WhatsAppTemplate>, Vec<Refusal>> {
    let by = WhatsAppBy::Person;
    let found = work.db.whatsapp_row(by, &[name, language]);
    found.await.map_err(broke)
}

fn stands(row: &WhatsAppTemplate) -> Stands {
    Stands {
        name: row.name.clone(),
        state: row.state.clone(),
    }
}

/// The templates picked in a list, each with its place in the call. One that is picked twice
/// is there once.
async fn picked(
    work: &Work,
    at: &str,
    picks: &[TemplatePicked],
) -> Result<Vec<(String, WhatsAppTemplate)>, Vec<Refusal>> {
    let names = picks.iter().map(|pick| pick.name.clone()).collect();
    let languages = picks.iter().map(|pick| pick.language.clone()).collect();
    let by = WhatsAppBy::Person;
    let found = work.db.whatsapp_templates_picked(by, names, languages);
    let mut found = found.await.map_err(broke)?;
    let (mut rows, mut wrong) = (Vec::new(), Vec::new());
    for (place, pick) in picks.iter().enumerate() {
        if picks[..place].contains(pick) {
            continue;
        }
        let is =
            |row: &WhatsAppTemplate| (&row.name, &row.language) == (&pick.name, &pick.language);
        let at = format!("{at}.{place}");
        match found.iter().position(is) {
            Some(here) => rows.push((at, found.swap_remove(here))),
            None => wrong.push(Refusal::at(at, no_template(&pick.name))),
        }
    }
    if wrong.is_empty() {
        Ok(rows)
    } else {
        Err(wrong)
    }
}

/// The campaigns that are still to go out, each after its template.
struct ToCome(Vec<([String; 2], String)>);

impl ToCome {
    async fn read(work: &Work) -> Result<ToCome, Vec<Refusal>> {
        let campaigns = work.db.whatsapp_campaigns_to_come().await;
        campaigns.map(ToCome).map_err(broke)
    }

    /// Why the template has to stay as it is: a campaign needs it.
    fn need(&self, row: &WhatsAppTemplate) -> Option<Refusal> {
        let is = |(of, _): &&([String; 2], String)| of[0] == row.name && of[1] == row.language;
        let (_, campaign) = self.0.iter().find(is)?;
        Some(in_use(campaign))
    }
}

fn no_template(name: &str) -> String {
    format!("There is no template named {name}.")
}

/// The template with this name in every language it is in, or only in this one.
async fn named(
    work: &Work,
    name: &str,
    language: Option<&str>,
) -> Result<Vec<WhatsAppTemplate>, Vec<Refusal>> {
    let named = work.db.whatsapp_templates_named(WhatsAppBy::Person, name);
    let mut rows = named.await.map_err(broke)?;
    if rows.is_empty() {
        return Err(vec![Refusal::at("name", no_template(name))]);
    }
    let languages: Vec<String> = rows.iter().map(|row| row.language.clone()).collect();
    rows.retain(|row| language.is_none_or(|language| row.language == language));
    if rows.is_empty() {
        let why = format!("language is one of {}.", languages.join(", "));
        return Err(vec![Refusal::at("language", why)]);
    }
    Ok(rows)
}
