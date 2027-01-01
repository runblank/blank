//! What the messages of a campaign say: the same for everybody, or from each row of its list.

use std::collections::BTreeMap;

use blank_db::{
    Database, Stored, WhatsAppCampaign, WhatsAppMessage, WhatsAppTemplate, WhatsAppTurn,
};
use blank_whatsapp::{
    ChosenTemplate, Clock, Content, Found, Product, Refusal, SentSpecial, SentTemplate, Template,
    ValueFrom,
    rules::values::{self, Sending},
};
use serde::Deserialize;
use serde_json::Value;

use super::{audience::Asked, chosen_by_meta};
use crate::whatsapp::{
    functions::Work,
    send::{Stands, for_sale, look_up},
    templates,
};

/// Checks what everybody's message says the same, when the last of them goes out at this
/// moment. Gives it with the places looked up, and everything that is wrong. What comes from a
/// column is only known for each person.
pub(super) async fn check(
    work: &Work,
    stands: &Stands,
    asked: &Asked,
    at: i64,
) -> Result<(BTreeMap<String, String>, Vec<Refusal>), Vec<Refusal>> {
    let mut texts = asked.texts();
    let Some(template) = &asked.template else {
        return Ok((texts, Vec::new()));
    };
    let sending = Sending {
        at,
        clock: &stands.clock,
        currency: stands.currency(),
    };
    let mut wrong = values::check_campaign(template, &asked.values, &sending);
    let (_, gone) = look_up(work, template, &mut texts).await?;
    wrong.extend(gone);
    Ok((texts, wrong))
}

/// Writes the messages of a campaign that goes out now.
pub(super) struct Writes {
    template: Template,
    /// Meta picks the products where it chooses the people, and doesn't say which.
    picks: Option<&'static str>,
    /// What is the same on every message.
    message: WhatsAppMessage,
    products: BTreeMap<String, Product>,
    clock: Clock,
    currency: String,
    now: i64,
}

impl Writes {
    pub(super) async fn new(
        db: &Database,
        campaign: &WhatsAppCampaign,
        row: &WhatsAppTemplate,
        stands: &Stands,
    ) -> anyhow::Result<Writes> {
        let template = templates::template(row);
        // Products are the same for everybody.
        let kept = Value::Object(campaign.values.0.clone());
        let kept = BTreeMap::<String, ValueFrom>::deserialize(kept).unwrap_or_default();
        let texts = kept.into_iter().filter_map(|(key, from)| match from {
            ValueFrom::Text(text) => Some((key, text)),
            ValueFrom::Column(_) => None,
        });
        let codes = values::codes(&template, &texts.collect()).into_iter();
        let products = for_sale(db, codes.map(|(_, code)| code).collect()).await?;
        let chosen = campaign.meta_chooses.as_ref();
        Ok(Writes {
            picks: chosen.and_then(|_| ChosenTemplate::picks(&template.kind)),
            message: WhatsAppMessage {
                number: campaign.number.clone(),
                campaign: Some(campaign.name.clone()),
                template: Some(row.name.clone()),
                language: Some(row.language.clone()),
                sent_by: campaign.started_by.clone(),
                login: campaign.login.clone(),
                by_agent: campaign.by_agent,
                state: Some("sending".to_string()),
                ..WhatsAppMessage::default()
            },
            template,
            products,
            clock: stands.clock.clone(),
            currency: stands.currency().to_string(),
            now: stands.now,
        })
    }

    /// The message of one person. Nothing when their row holds something that can't be sent.
    pub(super) fn message(&self, turn: &WhatsAppTurn) -> Option<WhatsAppMessage> {
        let values = Value::Object(turn.values.0.clone());
        let mut values = BTreeMap::<String, String>::deserialize(values).ok()?;
        values.retain(|key, _| self.picks != Some(key));
        let content = Content::Template(Box::new(self.sent(&values, &turn.phone)?));
        let Ok(Value::Object(holds)) = serde_json::to_value(&content) else {
            return None;
        };
        Some(WhatsAppMessage {
            kind: content.kind().to_string(),
            text: content.words().to_string(),
            file: content.files().first().and_then(|file| file.path.clone()),
            content: Stored(holds),
            ..self.message.clone()
        })
    }

    /// The same as it is sent to this phone number.
    pub(super) fn sent(
        &self,
        values: &BTreeMap<String, String>,
        phone: &str,
    ) -> Option<SentTemplate> {
        let sending = Sending {
            at: self.now,
            clock: &self.clock,
            currency: &self.currency,
        };
        let codes = values::codes(&self.template, values);
        let sold = |(_, code): &(String, String)| self.products.contains_key(code);
        let mut wrong = values::check(&self.template, values, &sending);
        if self.picks.is_some() {
            chosen_by_meta::without_products(&self.template.kind, &mut wrong);
        }
        if !wrong.is_empty() || !codes.iter().all(sold) {
            return None;
        }
        let found = Found {
            sending,
            products: &self.products,
        };
        let sent = self.template.filled(values, &found);
        // Only people in India can pay in WhatsApp.
        let pays = matches!(sent.special, Some(SentSpecial::Payment(_)));
        (!pays || phone.starts_with("+91")).then_some(sent)
    }
}
