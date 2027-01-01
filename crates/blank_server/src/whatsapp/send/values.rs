//! The values of a template: checked, and put in for one person.

use std::collections::BTreeMap;

use blank_db::{WhatsAppBy, WhatsAppPayment, WhatsAppPaymentAccount};
use blank_whatsapp::{
    Found, Product, Refusal, SentSpecial, SentTemplate, Template,
    refusals::selling,
    rules::{
        place::{NOT_A_PLACE, Place, read_place},
        selling::used_order,
        values::{self, Sending},
    },
};

use super::{maps, products, stands::Stands, whom::Whom};
use crate::whatsapp::functions::{Work, broke};

/// Puts the values in, once nothing is wrong with them.
pub(super) async fn fill(
    work: &Work,
    stands: &Stands,
    whom: &Whom,
    template: &Template,
    mut values: BTreeMap<String, String>,
) -> Result<SentTemplate, Vec<Refusal>> {
    let currency = stands
        .account
        .as_ref()
        .and_then(|account| account.currency.clone())
        .unwrap_or_default();
    let sending = Sending {
        at: stands.now,
        clock: &stands.clock,
        currency: &currency,
    };
    let mut wrong = values::check(template, &values, &sending);
    let (products, gone) = look_up(work, template, &mut values).await?;
    wrong.extend(gone);
    if !wrong.is_empty() {
        return Err(wrong);
    }
    let sent = template.filled(
        &values,
        &Found {
            sending,
            products: &products,
        },
    );
    let wrong = wrong_payment(work, whom, &sent).await?;
    if wrong.is_empty() {
        Ok(sent)
    } else {
        Err(wrong)
    }
}

/// Looks up what the values of a template only name: a place behind a link, and products. Gives
/// the products by their codes, and what isn't there.
pub(in crate::whatsapp) async fn look_up(
    work: &Work,
    template: &Template,
    values: &mut BTreeMap<String, String>,
) -> Result<(BTreeMap<String, Product>, Vec<Refusal>), Vec<Refusal>> {
    let mut wrong = Vec::new();
    if let Some(place) = values.get_mut("header.place")
        && let Some(Place::Link(link)) = read_place(place)
    {
        match maps::point(&link).await {
            Some((latitude, longitude)) => *place = format!("{latitude:?}, {longitude:?}"),
            None => wrong.push(Refusal::at("values.header.place", NOT_A_PLACE)),
        }
    }
    let codes = values::codes(template, values);
    let asked = codes.iter().map(|(_, code)| code.clone()).collect();
    let products = products::for_sale(&work.db, asked).await.map_err(broke)?;
    for (key, code) in &codes {
        if !products.contains_key(code) {
            let why = selling::product_is_gone(code);
            wrong.push(Refusal {
                at: Some(format!("values.{key}")),
                ..why
            });
        }
    }
    Ok((products, wrong))
}

/// An order to pay needs somewhere to pay to, and a number of its own.
async fn wrong_payment(
    work: &Work,
    whom: &Whom,
    sent: &SentTemplate,
) -> Result<Vec<Refusal>, Vec<Refusal>> {
    let Some(SentSpecial::Payment(payment)) = &sent.special else {
        return Ok(Vec::new());
    };
    let (by, mut wrong) = (WhatsAppBy::Person, Vec::new());
    let account = work
        .db
        .whatsapp_row::<WhatsAppPaymentAccount>(by, &[&payment.through]);
    match account.await.map_err(broke)? {
        None => wrong.push(selling::no_account()),
        Some(account) if account.state != "active" => {
            wrong.push(selling::not_connected(&account.name, &account.through));
        }
        Some(_) => {}
    }
    let order = work
        .db
        .whatsapp_row::<WhatsAppPayment>(by, &[&payment.order]);
    if order.await.map_err(broke)?.is_some() {
        wrong.push(used_order(&payment.order));
    }
    let indian = |phone: &str| phone.starts_with("+91");
    if !whom.chat.phone.as_deref().is_some_and(indian) {
        wrong.push(selling::only_indian_numbers());
    }
    Ok(wrong
        .into_iter()
        .map(|wrong| Refusal {
            at: wrong.at.map(|at| format!("values.{at}")),
            ..wrong
        })
        .collect())
}
