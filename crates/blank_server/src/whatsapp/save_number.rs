//! Changing a number: its name for the team, its profile for customers, and what happens when
//! somebody's security code changes.

use std::path::{Path, PathBuf};

use blank_core::file_field::path_in;
use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::{Part, Profile};
use blank_whatsapp::{
    FileRef, Header, PersonStep, ProfileAtMeta, Refusal, SaveNumber, SetProfile,
    business_categories,
    refusals::{name_taken, none_named, numbers::profile_on_the_phone, one_of},
    rules::{files::FileRule, numbers::check_profile},
};
use reqwest::Method;
use serde_json::json;

use super::{
    ask_person,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    may,
    meta::{Meta, MetaError},
    news, profile,
};

pub(super) async fn save_number(work: &Work, with: SaveNumber, step: Step) -> Answer<SaveNumber> {
    let by = WhatsAppBy::Person;
    let found = work.db.whatsapp_row::<WhatsAppNumber>(by, &[&with.number]);
    let Some(number) = found.await.map_err(broke)? else {
        return Err(vec![none_named("number", "number")]);
    };
    let known = profile::known(&number);
    let folder = work.shared.folder();
    let photo = with.profile.as_ref().and_then(|set| set.photo.as_deref());
    let photo = photo
        .filter(|path| known.photo.as_ref().and_then(|photo| photo.path.as_deref()) != Some(*path))
        .map(|path| Photo::read(folder, path));
    let new_name = with.new_name.as_deref().map(str::trim);
    let mut wrong = Vec::new();
    if let Some(name) = new_name.filter(|name| *name != number.name) {
        let taken = work
            .db
            .whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[name]);
        if name.is_empty() {
            wrong.push(Refusal::empty("new_name", "Enter the name."));
        } else if taken.await.map_err(broke)?.is_some() {
            wrong.push(Refusal {
                at: Some("new_name".to_string()),
                ..name_taken("a number")
            });
        }
    }
    let will_be = with
        .profile
        .as_ref()
        .map(|set| merged(&known, &number, set));
    match &will_be {
        Some(_) if number.on_phone => wrong.push(profile_on_the_phone()),
        Some(will_be) => {
            wrong.extend(check_profile(will_be));
            wrong.extend(check_category(&known, will_be));
        }
        None => {}
    }
    let photo = match photo.transpose() {
        Ok(photo) => photo,
        Err(why) => {
            wrong.push(why);
            None
        }
    };
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    let name = new_name.unwrap_or(&number.name).to_string();
    if will_be.is_some() || with.hold_on_new_code.is_some() {
        let (will_be, hold) = (will_be.clone(), with.hold_on_new_code);
        let (renamed, shown) = (name.clone(), number.shown_name.clone());
        let all_of_it = move |row: &mut WhatsAppNumber| {
            if let Some(will_be) = &will_be {
                let photo = profile::known(row).photo;
                profile::put(&mut row.profile, &told(will_be), photo, None);
                if let Some(name) = will_be.name.as_ref().filter(|_| will_be.name != shown) {
                    row.profile
                        .insert("name_in_review".to_string(), name.trim().into());
                }
            }
            row.hold_on_new_code = hold.unwrap_or(row.hold_on_new_code);
            row.name.clone_from(&renamed);
        };
        may::change(&work.db, &[&number.name], all_of_it).await?;
    }
    // Each part is kept as soon as Meta has it, so that Blank never says more or less than that.
    if let Some(will_be) = &will_be {
        set_profile(work, &number, &known, will_be, photo).await?;
    }
    if let Some(hold) = with
        .hold_on_new_code
        .filter(|hold| *hold != number.hold_on_new_code)
    {
        let set = json!({ "user_identity_change": { "enable_identity_key_check": hold } });
        ask(work, &number, "/settings", &set).await?;
        change(work, &number.name, move |row| row.hold_on_new_code = hold).await?;
    }
    let renamed = name.clone();
    let row = change(work, &number.name, move |row| row.name = renamed).await?;
    let mut parts = vec![Part::Standing, Part::Number];
    if name != number.name {
        // The name of its number stands on each chat, call and campaign.
        parts.extend([Part::Chats, Part::Calls, Part::Campaigns]);
        let named = [PersonStep::NameNumber];
        ask_person::done(&work.shared, &work.db, &named, &number.name).await;
    }
    news::changed(&work.shared, &parts, None);
    Ok((Came::Done(stands(&row)), warned))
}

/// Changes the number as the person, and gives how it stands then.
pub(super) async fn change(
    work: &Work,
    name: &str,
    change: impl FnOnce(&mut WhatsAppNumber) + Send + 'static,
) -> Result<WhatsAppNumber, Vec<Refusal>> {
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[name], change);
    changed.await.map_err(broke)?.ok_or_else(not_allowed)
}

/// Asks Meta to change something about the number.
async fn ask(
    work: &Work,
    number: &WhatsAppNumber,
    what: &str,
    with: &serde_json::Value,
) -> Result<(), Vec<Refusal>> {
    let told = async {
        let (meta, id) = at_meta(work, number)?;
        meta.ask(Method::POST, &format!("{id}{what}"), with).await
    };
    told.await.map(drop).map_err(|no| vec![no.refusal()])
}

/// Meta, spoken to for the account of this number, and Meta's id of the number.
pub(super) fn at_meta<'a>(
    work: &'a Work,
    number: &'a WhatsAppNumber,
) -> Result<(Meta<'a>, &'a str), MetaError> {
    let (Some(account), Some(id)) = (&number.account_id, &number.meta_id) else {
        return Err(MetaError::NoKey);
    };
    Ok((Meta::of(&work.shared, account)?, id))
}

/// Gives Meta the new profile and keeps it. A new name comes last, because Meta checks it and
/// can say no to it alone.
async fn set_profile(
    work: &Work,
    number: &WhatsAppNumber,
    known: &Profile,
    will_be: &SetProfile,
    photo: Option<Photo>,
) -> Result<(), Vec<Refusal>> {
    let new = told(will_be);
    let mut changes = told(&set(known, &number.shown_name)).changes(&new);
    if let Some(photo) = &photo {
        let handed = async {
            let (meta, _) = at_meta(work, number)?;
            meta.hand_over(&photo.name, photo.mime, photo.bytes.clone())
                .await
        };
        let handle = handed.await.map_err(|no| vec![no.refusal()])?;
        changes.insert("profile_picture_handle".to_string(), handle.into());
    }
    if !changes.is_empty() {
        changes.insert("messaging_product".to_string(), "whatsapp".into());
        ask(work, number, "/whatsapp_business_profile", &changes.into()).await?;
        let photo = match (photo, work.shared.folder()) {
            (Some(photo), Some(folder)) => {
                Some(profile::keep_photo(folder, &photo.name, &photo.bytes).map_err(broke)?)
            }
            _ => known.photo.clone(),
        };
        let keep =
            move |row: &mut WhatsAppNumber| profile::put(&mut row.profile, &new, photo, None);
        change(work, &number.name, keep).await?;
    }
    let name = will_be
        .name
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_string();
    let same = number.shown_name.as_ref() == Some(&name);
    if !same && known.name_in_review.as_ref() != Some(&name) {
        ask(work, number, "", &json!({ "new_display_name": name })).await?;
        let keep = move |row: &mut WhatsAppNumber| {
            row.profile
                .insert("name_in_review".to_string(), name.into());
        };
        change(work, &number.name, keep).await?;
    }
    Ok(())
}

/// The profile as it will be: what is missing in the change stays as it is.
fn merged(known: &Profile, number: &WhatsAppNumber, with: &SetProfile) -> SetProfile {
    let now = set(known, &number.shown_name);
    let with = with.clone();
    SetProfile {
        name: with.name.or(now.name),
        category: with.category.or(now.category),
        photo: with.photo.or(now.photo),
        about: with.about.or(now.about),
        description: with.description.or(now.description),
        address: with.address.or(now.address),
        email: with.email.or(now.email),
        websites: with.websites.or(now.websites),
    }
}

/// A profile as the function takes and gives it.
fn set(known: &Profile, shown_name: &Option<String>) -> SetProfile {
    let known = known.clone();
    SetProfile {
        name: shown_name.clone(),
        category: Some(known.category),
        photo: known.photo.and_then(|photo| photo.path),
        about: Some(known.about),
        description: Some(known.description),
        address: Some(known.address),
        email: Some(known.email),
        websites: Some(known.websites),
    }
}

/// A profile as Meta has it. The name and the photo go there on ways of their own.
fn told(set: &SetProfile) -> ProfileAtMeta {
    let text = |field: &Option<String>| field.as_deref().unwrap_or_default().trim().to_string();
    let websites = set.websites.iter().flatten();
    ProfileAtMeta {
        category: text(&set.category),
        about: text(&set.about),
        description: text(&set.description),
        address: text(&set.address),
        email: text(&set.email),
        websites: websites
            .map(|website| website.trim().to_string())
            .filter(|website| !website.is_empty())
            .collect(),
        photo: None,
    }
}

/// How the number stands now.
fn stands(row: &WhatsAppNumber) -> SaveNumber {
    SaveNumber {
        number: row.name.clone(),
        new_name: None,
        profile: Some(set(&profile::known(row), &row.shown_name)),
        hold_on_new_code: Some(row.hold_on_new_code),
    }
}

fn check_category(known: &Profile, will_be: &SetProfile) -> Option<Refusal> {
    let category = will_be.category.as_deref().unwrap_or_default();
    let fits = category == known.category || business_categories().any(|name| name == category);
    (!fits).then(|| {
        // Some of them have a comma in their name.
        let names: Vec<&str> = business_categories().collect();
        one_of("profile.category", [names.join("; ")])
    })
}

/// A photo somebody chose.
struct Photo {
    name: String,
    mime: &'static str,
    bytes: Vec<u8>,
}

impl Photo {
    /// Reads it from where it is: a full path, or one in the workspace's files folder.
    fn read(folder: Option<&Path>, path: &str) -> Result<Photo, Refusal> {
        let place = match Path::new(path).is_absolute() {
            true => Some(PathBuf::from(path)),
            false => folder.and_then(|folder| path_in(folder, path)),
        };
        let missing = || Refusal::at("profile.photo", format!("There is no file {path}."));
        let place = place.ok_or_else(missing)?;
        let about = std::fs::metadata(&place)
            .ok()
            .filter(|about| about.is_file());
        let file = FileRef {
            name: place
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string(),
            size: about.ok_or_else(missing)?.len(),
            ..FileRef::default()
        };
        let rule = FileRule::header(&Header::Image { file: None });
        if let Some(why) = rule.and_then(|rule| rule.wrong(&file)) {
            return Err(Refusal::at("profile.photo", why));
        }
        let bytes = std::fs::read(&place).map_err(|_| missing())?;
        let wrong =
            || rule.map_or_else(missing, |rule| Refusal::at("profile.photo", rule.choose()));
        let (mime, _) = profile::kind_of(&bytes).ok_or_else(wrong)?;
        Ok(Photo {
            name: file.name,
            mime,
            bytes,
        })
    }
}
