//! What Meta is asked with to send a message, and at which address.

use std::sync::Arc;

use blank_db::{
    Database, WhatsAppAccount, WhatsAppBy, WhatsAppChat, WhatsAppFlow, WhatsAppGroup,
    WhatsAppMessage, WhatsAppNumber, WhatsAppPayment, WhatsAppPaymentAccount, WhatsAppTemplate,
};
use blank_whatsapp::{BY_UPI, Clock, Content, MetaIds, SentSpecial, SentTemplate, Template};
use serde_json::{Map, Value, json};

use super::{post_to, to};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        account::without_template,
        catalog::parts,
        meta::{Meta, MetaError, MetaNo},
        offers, templates,
        uploads::{self, lost},
    },
};

/// Where everything goes, and where Marketing templates go.
const MESSAGES: &str = "messages";
const OFFERS: &str = "marketing_messages";

/// Meta's numbers for a template that came to the wrong one of the two. It happens when Meta
/// moved it to another category. One with a highest price only goes where offers go.
const WRONG_WAY: [i64; 4] = [131_055, 131_061, 131_063, 134_100];

/// Under this name an offer says whether Meta is told who read and tapped.
const SHARES_TAPS: &str = "message_activity_sharing";

/// Meta's number for a message that came too late to go without a template.
const TOO_LATE: i64 = 131_047;

/// Meta's numbers for a file that it doesn't know any more, among other things.
const FILE_GONE: [i64; 3] = [100, 131_009, 131_053];

/// A message with everything that says how it goes out.
pub(super) struct Going {
    pub(super) message: WhatsAppMessage,
    /// The message it replies to.
    pub(super) answered: Option<WhatsAppMessage>,
    pub(super) chat: WhatsAppChat,
    pub(super) number: WhatsAppNumber,
}

impl Going {
    /// Hands the message to Meta, its files first.
    pub(super) async fn hand_in(
        &self,
        shared: &Arc<Shared>,
        db: &Database,
    ) -> Result<Value, MetaError> {
        let content = Value::Object(self.message.content.0.clone());
        let content: Content =
            serde_json::from_value(content).map_err(|_| MetaError::NotReached)?;
        // Without an answer about something that comes before the message, nothing went out.
        let nothing_went = |no| match no {
            MetaError::NoAnswer => MetaError::NotReached,
            no => no,
        };
        let once = self.once(shared, db, &content).await;
        let (said, before) = once.map_err(nothing_went)?;
        match (said, &self.number.meta_id) {
            (Err(MetaError::No(no)), Some(number))
                if FILE_GONE.contains(&no.number) && !before.is_empty() =>
            {
                db.whatsapp_upload_gone(number, before)
                    .await
                    .map_err(lost)?;
                let id = &self.message.id;
                db.whatsapp_message_not_handed(id).await.map_err(lost)?;
                let again = self.once(shared, db, &content).await;
                again.map_err(nothing_went)?.0
            }
            (said, _) => said,
        }
    }

    /// Hands it in once. Gives what Meta said, and the files that Meta had before. It fails when
    /// the message itself never went out.
    async fn once(
        &self,
        shared: &Arc<Shared>,
        db: &Database,
        content: &Content,
    ) -> Result<(Result<Value, MetaError>, Vec<String>), MetaError> {
        let files = uploads::at_meta(shared, db, &self.number, &content.files()).await?;
        let account = db.whatsapp_account(WhatsAppBy::Blank).await.map_err(lost)?;
        let mut ids = MetaIds {
            files: files.ids,
            ..MetaIds::default()
        };
        self.look_up(shared, db, content, account.as_ref(), &mut ids)
            .await?;
        let mut body = to(&self.chat).ok_or(MetaError::NotReached)?;
        // Meta gives it back with its news, so that finds the message also when the answer to
        // this gets lost.
        let own = self.message.id.clone();
        body.insert("biz_opaque_callback_data".into(), own.into());
        if let Some(id) = self.answered.as_ref().and_then(|one| one.meta_id.as_ref()) {
            body.insert("context".into(), json!({ "message_id": id }));
        }
        let said = match content {
            Content::Template(sent) => {
                self.template(shared, db, body, sent, &ids, account.as_ref())
                    .await?
            }
            Content::GroupLink { id, .. } if self.message.template.is_some() => {
                let sent = self.group_link(db, id).await?;
                self.template(shared, db, body, &sent, &ids, account.as_ref())
                    .await?
            }
            _ => {
                let (kind, holds) = content.for_meta(&ids).ok_or(MetaError::NotReached)?;
                put(&mut body, kind, holds);
                let now = unix_secs() as i64;
                let freely = !self.chat.is_group
                    && self.chat.can_write_until.is_none_or(|until| until <= now)
                    && without_template::allowed(account.as_ref(), &self.number, now)
                    && without_template::takes(content);
                if freely {
                    without_template::mark(&mut body);
                }
                self.leaves(db).await?;
                let said = post_to(shared, &self.number, MESSAGES, &body.into()).await;
                match (said, &self.number.account_id) {
                    (Err(MetaError::No(no)), Some(account))
                        if freely && without_template::is_over(&no) =>
                    {
                        without_template::over(shared, db, account).await;
                        // Under the message it reads like any other that needs a template.
                        Err(MetaError::No(MetaNo {
                            number: TOO_LATE,
                            ..no
                        }))
                    }
                    (said, _) => said,
                }
            }
        };
        Ok((said, files.from_before))
    }

    /// Notes that the message goes out now. From here on Meta may have it, whatever becomes of the
    /// answer.
    async fn leaves(&self, db: &Database) -> Result<(), MetaError> {
        match db.hand_whatsapp_message(&self.message.id).await {
            Ok(true) => Ok(()),
            // It was taken back meanwhile.
            Ok(false) => Err(MetaError::NotReached),
            Err(error) => Err(lost(error)),
        }
    }

    /// The link to a group as the template that carries it. Meta puts the link itself in there.
    async fn group_link(&self, db: &Database, group: &str) -> Result<SentTemplate, MetaError> {
        let by = WhatsAppBy::Blank;
        let (Some(name), Some(language)) = (&self.message.template, &self.message.language) else {
            return Err(MetaError::NotReached);
        };
        let row = db.whatsapp_row::<WhatsAppTemplate>(by, &[name, language]);
        let row = row.await.map_err(lost)?.ok_or(MetaError::NotReached)?;
        let group = db.whatsapp_row::<WhatsAppGroup>(by, &[group]);
        let group = group.await.map_err(lost)?.and_then(|group| group.meta_id);
        let group = group.ok_or(MetaError::NotReached)?;
        Ok(SentTemplate {
            values: templates::template(&row).group_values(&self.chat.person, &group),
            name: row.name,
            language: row.language,
            ..SentTemplate::default()
        })
    }

    /// Hands a template in. Offers have an address of their own, and Meta sends them the normal
    /// way by itself as long as the business hasn't accepted its terms for them.
    async fn template(
        &self,
        shared: &Shared,
        db: &Database,
        mut body: Map<String, Value>,
        sent: &SentTemplate,
        ids: &MetaIds,
        account: Option<&WhatsAppAccount>,
    ) -> Result<Result<Value, MetaError>, MetaError> {
        let key = [sent.name.as_str(), sent.language.as_str()];
        let row = db.whatsapp_row::<WhatsAppTemplate>(WhatsAppBy::Blank, &key);
        let row = row.await.map_err(lost)?.ok_or(MetaError::NotReached)?;
        let of: Template = serde_json::from_value(Value::Object(row.content.0))
            .map_err(|_| MetaError::NotReached)?;
        let clock = Clock::of(Some(db.time_zone()));
        let holds = sent.for_meta(&of, ids, &clock);
        put(&mut body, "template", holds.ok_or(MetaError::NotReached)?);
        let shares_taps = account.and_then(offers::chosen_to_share);
        let (way, other) = match row.category == "Marketing" {
            true => (OFFERS, MESSAGES),
            false => (MESSAGES, OFFERS),
        };
        let mut post = async |way| {
            match shares_taps.filter(|_| way == OFFERS) {
                Some(shares) => body.insert(SHARES_TAPS.into(), shares.into()),
                None => body.remove(SHARES_TAPS),
            };
            post_to(shared, &self.number, way, &json!(body)).await
        };
        self.leaves(db).await?;
        Ok(match post(way).await {
            Err(MetaError::No(MetaNo { number, .. })) if WRONG_WAY.contains(&number) => {
                post(other).await
            }
            said => said,
        })
    }

    /// Looks up what Meta knows by ids of its own, beside the files.
    async fn look_up(
        &self,
        shared: &Shared,
        db: &Database,
        content: &Content,
        account: Option<&WhatsAppAccount>,
        ids: &mut MetaIds,
    ) -> Result<(), MetaError> {
        let by = WhatsAppBy::Blank;
        let special = match content {
            Content::Template(sent) => sent.special.as_ref(),
            _ => None,
        };
        if let Content::Flow { flow, .. } = content {
            let row = db.whatsapp_row::<WhatsAppFlow>(by, &[flow]).await;
            ids.flow = row.map_err(lost)?.and_then(|flow| flow.meta_id);
        }
        let paid = match (content, special) {
            (Content::Payment(payment), _) | (_, Some(SentSpecial::Payment(payment))) => {
                Some(payment)
            }
            _ => None,
        };
        if let Some(payment) = paid {
            let key = [payment.through.as_str()];
            let row = db.whatsapp_row::<WhatsAppPaymentAccount>(by, &key).await;
            // Without its account the money would have nowhere to go.
            let account = row.map_err(lost)?.ok_or(MetaError::NotReached)?;
            ids.paid_through = Some(account.through).filter(|company| company != BY_UPI);
        }
        let news = match (content, special) {
            (Content::OrderStatus(news), _) | (_, Some(SentSpecial::OrderStatus(news))) => {
                Some(&news.order)
            }
            _ => None,
        };
        if let Some(order) = news.or(paid.map(|payment| &payment.order)) {
            let row = db.whatsapp_row::<WhatsAppPayment>(by, &[order]).await;
            ids.order = row.map_err(lost)?.map(|payment| payment.reference);
        }
        let sells = matches!(
            content,
            Content::Product { .. }
                | Content::Products { .. }
                | Content::ProductCards { .. }
                | Content::Catalog { .. }
        );
        let sells = sells
            || paid.is_some()
            || matches!(
                special,
                Some(
                    SentSpecial::Product { .. }
                        | SentSpecial::Products { .. }
                        | SentSpecial::ProductCards { .. }
                        | SentSpecial::Catalog { .. }
                )
            );
        if sells && let Some(account) = account {
            ids.catalog = catalog(shared, account).await?;
        }
        Ok(())
    }
}

fn put(body: &mut Map<String, Value>, kind: &str, holds: Value) {
    body.insert("type".into(), kind.into());
    body.insert(kind.into(), holds);
}

/// Meta's id of the catalog: as it was kept when the catalog was set up, and otherwise asked.
async fn catalog(shared: &Shared, account: &WhatsAppAccount) -> Result<Option<String>, MetaError> {
    let kept = account.catalog.as_ref().and_then(|kept| kept.get("id"));
    if let Some(id) = kept.and_then(Value::as_str) {
        return Ok(Some(id.to_string()));
    }
    parts::connected(&Meta::of(shared, &account.id)?, &account.id).await
}
