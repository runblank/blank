//! Links where people sign up for offers. Meta shows them what they get and sends them a
//! message once they said yes. Such a link is never deleted, only turned off.

use blank_db::{WhatsAppAccount, WhatsAppLink, WhatsAppLinks, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Refusal, SaveSignupLink, digits,
    refusals::{business::offer_terms, name_taken},
    rules::links::{can_sign_up_with, check_signup_link},
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{Found, account, add, change, code, now, number};
use crate::whatsapp::{
    functions::{Answer, By, Came, Step, Work, broke, nothing_stops},
    may,
    meta::{Meta, MetaError},
    news,
};

/// Meta's terms for offers, which somebody has to accept for the business.
const TERMS: &str = "https://www.facebook.com/legal/ads-manager-marketing-messages-terms";

/// Meta's number for terms that nobody has accepted there.
const NO_TERMS: i64 = 2_494_168;

pub(in crate::whatsapp) async fn save_signup_link(
    work: &Work,
    with: SaveSignupLink,
    step: Step,
) -> Answer<SaveSignupLink> {
    let number = number(work, &with.number).await?;
    let trimmed = |text: String| text.trim().to_string();
    let with = SaveSignupLink {
        name: trimmed(with.name),
        sign_up_for: trimmed(with.sign_up_for),
        message: trimmed(with.message),
        code: trimmed(with.code),
        privacy_policy: trimmed(with.privacy_policy),
        website: trimmed(with.website),
        ..with
    };
    let of = WhatsAppLinks::SignUp;
    let found = Found::look(work, of, &with.name, with.was.as_deref()).await?;
    let before = found.row.clone().unwrap_or_default();
    let had = |name: &str| before.content.get(name).and_then(Value::as_str);

    let mut wrong = check_signup_link(&with);
    if found.taken {
        wrong.push(name_taken("a link"));
    }
    if !can_sign_up_with(&number.phone) {
        let why = "Meta doesn't offer sign-up links in this country.";
        wrong.push(Refusal::at("number", why));
    }
    let policy = had("privacy_policy").filter(|had| !had.is_empty() && *had != with.privacy_policy);
    if let Some(policy) = policy {
        let why = format!("The privacy policy of this link stays {policy}.");
        wrong.push(Refusal::at("privacy_policy", why).next("make another link"));
    }
    let lists = work.db.lists().await.map_err(broke)?;
    let list = lists
        .into_iter()
        .find(|list| list.id == with.save_in || list.name == with.save_in)
        .map(|list| list.id);
    // Somebody who doesn't see the list of a link leaves it as it is.
    let list = list.or(had("save_in")
        .filter(|had| *had == with.save_in)
        .map(str::to_string));
    if list.is_none() && !with.save_in.trim().is_empty() {
        let why = format!("There is no list {}.", with.save_in);
        wrong.push(Refusal::at("save_in", why));
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    // Only a form knows the website, so an agent leaves it as it is.
    let website = match work.by {
        By::Agent { .. } if with.website.is_empty() => had("website").unwrap_or_default(),
        _ => &with.website,
    };
    let set = [
        ("message", json!(with.message)),
        ("code", json!(with.code)),
        ("save_in", json!(list)),
        ("privacy_policy", json!(with.privacy_policy)),
        ("website", json!(website)),
    ];
    let set = set.map(|(name, value)| (name.to_string(), value));
    let mut after = WhatsAppLink {
        kind: "sign-up".to_string(),
        name: with.name,
        number: Some(number.name.clone()),
        text: with.sign_up_for,
        is_on: with.on,
        edited_at: now(),
        ..before
    };
    after.content.extend(set);
    let account = account(work).await?;
    let told = tell(work, &account, &number, after.clone());
    let row = match found.row {
        Some(before) => change(work, before, &after, told).await?,
        None => {
            may::add(&work.db, after.clone()).await?;
            let row = told.await?;
            let close = async {
                let meta = Meta::of(&work.shared, &account.id)?;
                turn(&meta, &row, false).await
            };
            add(work, row.clone(), close).await?
        }
    };
    let saved = code::keep(work, &row).await;
    news::changed(&work.shared, &[Part::Links, Part::Standing], None);
    Ok((Came::Done(saved), warned))
}

/// Gives Meta a link, which then has its address.
async fn tell(
    work: &Work,
    account: &WhatsAppAccount,
    number: &WhatsAppNumber,
    row: WhatsAppLink,
) -> Result<WhatsAppLink, Vec<Refusal>> {
    let text = |name: &str| row.content.get(name).and_then(Value::as_str);
    let mut with = json!({
        "display_name": row.name,
        "signup_message": row.text,
        "confirmation_message": text("message"),
    });
    for (name, kept) in [("promo_code", "code"), ("website_url", "website")] {
        if let Some(text) = text(kept).filter(|text| !text.is_empty()) {
            with[name] = text.into();
        }
    }
    let told = async {
        let meta = Meta::of(&work.shared, &account.id)?;
        if let Some(id) = &row.meta_id {
            with["status"] = status(row.is_on).into();
            let path = format!("signups/{id}");
            return meta
                .ask(Method::POST, &path, &with)
                .await
                .map(|_| id.clone());
        }
        with["privacy_policy_url"] = text("privacy_policy").into();
        let path = format!("{}/signups", account.id);
        let mut said = meta.ask(Method::POST, &path, &with).await;
        // The person accepted the same terms for offers, which Meta asks for here once more.
        if is(&said, NO_TERMS) && account.offer_terms_at.is_some() {
            with["policy"] = json!({ "tos": TERMS, "accepted": true });
            said = meta.ask(Method::POST, &path, &with).await;
        }
        let id = said?["id"].as_str().ok_or(MetaError::NoAnswer)?.to_string();
        Ok(id)
    };
    let id = match told.await {
        said if is(&said, NO_TERMS) => return Err(vec![offer_terms()]),
        said => said.map_err(|no| vec![no.refusal()])?,
    };
    let address = format!("https://wa.me/{}/signup/{id}", digits(&number.phone));
    let made = row.meta_id.is_none();
    let row = WhatsAppLink {
        address: Some(address),
        meta_id: Some(id),
        ..row
    };
    // A new one is on.
    if made && !row.is_on {
        let off = async {
            let meta = Meta::of(&work.shared, &account.id)?;
            turn(&meta, &row, false).await
        };
        off.await.map_err(|no: MetaError| vec![no.refusal()])?;
    }
    Ok(row)
}

fn status(on: bool) -> &'static str {
    match on {
        true => "ACTIVE",
        false => "DISABLED",
    }
}

async fn turn(meta: &Meta<'_>, row: &WhatsAppLink, on: bool) -> Result<(), MetaError> {
    let Some(id) = &row.meta_id else {
        return Ok(());
    };
    let with = json!({ "status": status(on) });
    let path = format!("signups/{id}");
    meta.ask(Method::POST, &path, &with).await.map(drop)
}

/// Whether Meta said no for this reason.
fn is<T>(said: &Result<T, MetaError>, why: i64) -> bool {
    matches!(said, Err(MetaError::No(no)) if no.number == why || no.sub == Some(why))
}
