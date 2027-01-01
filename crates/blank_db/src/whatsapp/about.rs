//! What a function that waits for a yes is about, in full, so that a yes counts for nothing
//! but what the row on Today stood for.

use anyhow::Context;
use serde_json::Value;

use super::{WhatsAppBy, read};
use crate::Database;

/// What is read of the things that a function of this table names in `$1`, what it takes. All
/// of a row is kept but what moves by itself, so a column that is new counts until somebody
/// says here that it moves. A number stands with its phone number, because its name can go to
/// another one.
pub const WHATSAPP_ABOUT: [(&str, &str); 7] = [
    (
        "whatsapp.campaigns",
        "SELECT to_jsonb(t) - '{state, number, people, left_out, sent, delivered, read, replied, \
                failed, tapped, goes_out_at, cost, why, made_by, edited_at, state_at, started_at, \
                ended_at, login, started_by, by_agent}'::text[] \
                || jsonb_build_object( \
                    'meta_chooses', t.meta_chooses - '{spent, starts, at_meta}'::text[], \
                    'phone', (SELECT phone FROM whatsapp.numbers WHERE name = t.number), \
                    'says', (SELECT jsonb_build_array(s.meta_id, s.category, s.kind, s.text, \
                                    s.variables, s.parts, s.content) \
                               FROM whatsapp.templates s \
                              WHERE s.name = t.template AND s.language = t.language)) AS kept \
           FROM whatsapp.campaigns t WHERE t.name = btrim($1->>'campaign')",
    ),
    (
        "whatsapp.templates",
        "SELECT to_jsonb(t) - '{state, why, group_name, sendable_again_at, editable_again_at, \
                sent, read, tapped, delivered, quality, moves_to, moves_on, moved_from, moved_at, \
                state_at, edited_at, edits, used_at, compared}'::text[] AS kept \
           FROM whatsapp.templates t \
          WHERE $1->'names' ? t.name AND t.language = coalesce($1->>'language', t.language) \
             OR $1->'picked' @> jsonb_build_array( \
                    jsonb_build_object('name', t.name, 'language', t.language))",
    ),
    (
        "whatsapp.flows",
        "SELECT to_jsonb(t) - '{state, why, sent, answered, edited_at, state_at, state_at_meta, \
                edited_here}'::text[] AS kept \
           FROM whatsapp.flows t WHERE t.name = btrim($1->>'name')",
    ),
    (
        "whatsapp.links",
        "SELECT to_jsonb(t) - '{number, opened, signed_up, edited_at}'::text[] \
                || jsonb_build_object( \
                    'phone', (SELECT phone FROM whatsapp.numbers WHERE name = t.number)) AS kept \
           FROM whatsapp.links t WHERE t.name = btrim($1->>'name')",
    ),
    (
        "whatsapp.groups",
        "SELECT jsonb_build_array(t.id, t.name) AS kept \
           FROM whatsapp.groups t WHERE btrim($1->>'group') IN (t.id, t.name)",
    ),
    (
        "whatsapp.payments",
        "SELECT jsonb_build_array(t.order_number, t.chat, t.amount, t.currency, t.through, \
                t.paid_at, t.refunded, a.through, a.address) AS kept \
           FROM whatsapp.payments o \
           JOIN whatsapp.payments t ON t.chat = o.chat \
                AND o.order_number IN (t.order_number, t.content->>'order') \
           LEFT JOIN whatsapp.payment_accounts a ON a.name = t.through \
          WHERE o.order_number = btrim($1->>'order')",
    ),
    (
        "whatsapp.payment_accounts",
        "SELECT to_jsonb(t) - '{state, changed_at}'::text[] AS kept \
           FROM whatsapp.payment_accounts t WHERE t.name = btrim($1->>'account')",
    ),
];

impl Database {
    /// Everything that a function on `table` with these fields is about, as the person sees
    /// it. Nothing when there is no such thing.
    pub fn whatsapp_about(
        &self,
        table: &str,
        with: &Value,
    ) -> impl Future<Output = anyhow::Result<Option<Value>>> + Send + 'static {
        let (db, with) = (self.clone(), with.clone());
        let known = WHATSAPP_ABOUT.iter().find(|(of, _)| *of == table);
        self.run(async move {
            let (_, kept) = known.context("what a row on Today is about isn't known")?;
            let sql = format!("SELECT jsonb_agg(kept ORDER BY kept) FROM ({kept}) things");
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                    .bind(with)
                    .fetch_one(conn)
                    .await
                    .context("read what a row on Today is about")
            })
            .await
        })
    }
}
