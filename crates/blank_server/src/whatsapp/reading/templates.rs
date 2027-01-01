//! The templates, their results and their groups.

use blank_db::{Database, WhatsAppBy, WhatsAppTemplate};
use blank_protocol::{
    Failure,
    whatsapp::{
        EditLock, ListOf, Moves, TemplateFound, TemplateLine, TemplateOf, TemplatePage,
        TemplateState,
    },
};
use blank_whatsapp::{Category, Template};

use super::{ahead, failed, filled, find, listed, quality, whole};

/// The seconds of a day.
const DAY: i64 = 24 * 60 * 60;

/// A part of the list of templates.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<TemplatePage, Failure> {
    let part = db.whatsapp_list::<WhatsAppTemplate>((), find(asked));
    let account = db.whatsapp_account(WhatsAppBy::Person);
    let account = account.await.map_err(failed)?;
    Ok(TemplatePage {
        list: listed(part.await.map_err(failed)?, line),
        most: whole(
            account
                .as_ref()
                .and_then(|account| account.templates_most)
                .unwrap_or_default(),
        ),
        read_at: account.and_then(|account| account.templates_copied_at),
    })
}

fn line(template: WhatsAppTemplate) -> TemplateLine {
    TemplateLine {
        category: category(&template.category),
        state: state(&template.state),
        quality: template.quality.as_deref().and_then(quality),
        name: template.name,
        language: template.language,
        text: template.text,
        delivered: whole(template.delivered),
        read: whole(template.read),
        edited_at: template.edited_at,
        used_at: template.used_at,
    }
}

fn state(state: &str) -> TemplateState {
    match state {
        "in review" => TemplateState::InReview,
        "active" => TemplateState::Active,
        "paused" => TemplateState::Paused,
        "disabled" => TemplateState::Disabled,
        "rejected" => TemplateState::Rejected,
        "archived" => TemplateState::Archived,
        _ => TemplateState::Draft,
    }
}

fn category(name: &str) -> Category {
    serde_json::from_value(name.into()).unwrap_or_default()
}

/// One template with everything that is known about it, when it is there.
pub(in crate::whatsapp) async fn one(
    db: &Database,
    asked: TemplateOf,
) -> Result<Option<TemplateFound>, Failure> {
    let key = [asked.name.as_str(), asked.language.as_str()];
    let found = db.whatsapp_row::<WhatsAppTemplate>(WhatsAppBy::Person, &key);
    Ok(found.await.map_err(failed)?.map(found_one))
}

fn found_one(found: WhatsAppTemplate) -> TemplateFound {
    let mut template: Template = filled(&found.content);
    template.category = category(&found.category);
    // A template that came from Meta may hold only its words yet.
    if template.body.is_empty() {
        template.body = found.text;
    }
    let moved = found.moves_to.as_deref().zip(found.moves_on);
    let moves = moved.map(|(to, on)| Moves {
        to: category(to),
        on,
        price: None,
    });
    let last_edit = found.edits.last().copied().unwrap_or(found.edited_at);
    TemplateFound {
        template: Template {
            name: found.name,
            language: found.language,
            ..template
        },
        state: state(&found.state),
        state_at: found.state_at,
        quality: found.quality.as_deref().and_then(quality),
        why: found.why,
        sendable_again_at: found.sendable_again_at,
        // One edit is over after a day. What takes longer is the end of the edits of a month.
        edit_lock: ahead(found.editable_again_at).map(|until| EditLock {
            until,
            used_up: until > last_edit + DAY,
        }),
        moves,
        edited_at: found.edited_at,
        sent: whole(found.sent),
        delivered: whole(found.delivered),
        read: whole(found.read),
        tapped: whole(found.tapped),
        group: found.group_name,
    }
}
