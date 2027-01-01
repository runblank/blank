//! A template in its table: what the form holds, what Meta lists, and the one over the other.

use std::collections::HashMap;

use blank_db::{Stored, StoredObject, WhatsAppTemplate};
use blank_whatsapp::{
    ButtonKind, Category, MOST_EDITS, OfferChanges, SampleFile, Template, TemplateAtMeta,
    TemplateIds, TemplateKind, TemplateState, editable_again, rules::template::MOST_CARDS,
};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// Why Meta archives a template by itself, in the words of the screens, and after how long. In
/// any other case somebody did it.
pub(super) const NOT_USED: &str = "nobody used it for 12 months";
const UNUSED: i64 = 360 * 24 * 60 * 60;

/// The words a template is kept with, and the whole of it.
pub(super) fn write(row: &mut WhatsAppTemplate, template: &Template) {
    row.text.clone_from(&template.body);
    row.category = template.category.name().to_string();
    row.kind = template.kind.name().to_string();
    row.variables = object(&template.samples);
    row.parts = object(&json!({
        "header": template.header,
        "footer": template.footer,
        "buttons": template.buttons,
    }));
    row.content = object(template);
}

/// A template that Meta hasn't seen.
pub(super) fn draft(template: &Template, now: i64) -> WhatsAppTemplate {
    let mut row = WhatsAppTemplate {
        name: template.name.clone(),
        language: template.language.clone(),
        state: TemplateState::Draft.name().to_string(),
        state_at: now,
        edited_at: now,
        ..WhatsAppTemplate::default()
    };
    write(&mut row, template);
    row
}

/// The whole template as the form holds it.
pub(in crate::whatsapp) fn template(row: &WhatsAppTemplate) -> Template {
    let mut template = read(&row.content);
    template.name.clone_from(&row.name);
    template.language.clone_from(&row.language);
    template
}

/// What replaces the template once it is submitted, when somebody has begun to edit it.
pub(super) fn edit(row: &WhatsAppTemplate) -> Option<Template> {
    row.edit.as_ref().map(read)
}

fn read(object: &StoredObject) -> Template {
    serde_json::from_value(Value::Object(object.0.clone())).unwrap_or_default()
}

pub(super) fn object(value: &impl Serialize) -> StoredObject {
    Stored(match serde_json::to_value(value) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    })
}

/// A template of Meta's list as a row. `flows` are the names of the flows by Meta's ids, and
/// `usual` is what Meta may change in every offer.
pub(super) fn from_meta(
    found: TemplateAtMeta,
    flows: &HashMap<String, String>,
    usual: OfferChanges,
    now: i64,
) -> WhatsAppTemplate {
    let mut template = found.template;
    template.changes = as_chosen(template.changes, None, usual);
    for button in &mut template.buttons {
        if button.kind == ButtonKind::Flow
            && let Some(name) = flows.get(&button.value)
        {
            button.value.clone_from(name);
        }
    }
    let changed_at = found.changed_at.unwrap_or(now).min(now);
    let mut row = WhatsAppTemplate {
        name: template.name.clone(),
        language: template.language.clone(),
        state: found.state.name().to_string(),
        why: found.why,
        meta_id: Some(found.id),
        quality: found.quality.map(str::to_string),
        state_at: changed_at,
        edited_at: changed_at,
        moved_from: found.moved_from.map(|from| from.name().to_string()),
        moves_to: found.moves_to.map(|to| to.name().to_string()),
        ..WhatsAppTemplate::default()
    };
    write(&mut row, &template);
    row
}

/// Takes over what Meta listed when it was asked at this moment. What changed here after that
/// is newer, and what Meta doesn't tell stays. `usual` is what Meta may change in every offer.
pub(super) fn take_over(
    row: &mut WhatsAppTemplate,
    came: WhatsAppTemplate,
    asked_at: i64,
    usual: OfferChanges,
) {
    let mut theirs = read(&came.content);
    let mut mine = template(row);
    theirs.changes = as_chosen(theirs.changes, mine.changes, usual);
    row.quality = came.quality.or(row.quality.take());
    if row.meta_id.is_none() && state(row) == TemplateState::Draft {
        // Somebody writes a template here that is at Meta already.
        row.edit = (!same_words(&mine, &theirs)).then(|| row.content.clone());
        write(row, &with_own(theirs, mine));
        row.edited_at = came.edited_at;
        row.meta_id = came.meta_id;
        (row.state, row.state_at, row.why) = (came.state, came.state_at, came.why);
        return;
    }
    row.meta_id = came.meta_id;
    if row.state_at >= asked_at {
        return;
    }
    if mine.category != theirs.category {
        moved(row, theirs.category, came.state_at);
        mine.category = theirs.category;
    }
    // An edit that got there without an answer is no edit any more.
    let arrived = |edit: Template| same_words(&edit, &theirs) && same_offer(&edit, &theirs, usual);
    if edit(row).is_some_and(arrived) {
        row.edit = None;
    }
    if row.edited_at < asked_at && !same_offer(&mine, &theirs, usual) {
        mine.changes = theirs.changes;
        mine.highest_price.clone_from(&theirs.highest_price);
        write(row, &mine);
    }
    let untold = mine.ready_types.is_empty() && !theirs.ready_types.is_empty();
    if untold && mine.ready == theirs.ready {
        mine.ready_types.clone_from(&theirs.ready_types);
        write(row, &mine);
    }
    if !same_words(&mine, &theirs) {
        write(row, &with_own(theirs, mine));
        row.edited_at = row.edited_at.max(came.edited_at);
        if state(row) == TemplateState::Active {
            count_edit(row, came.edited_at);
        }
    }
    if row.state != came.state {
        stands(row, TemplateState::of(&came.state), came.state_at);
        row.why = came.why.or(row.why.take());
    }
}

/// Another state, with what follows from it.
pub(super) fn stands(row: &mut WhatsAppTemplate, now: TemplateState, at: i64) {
    let last_used = row.used_at.max(Some(row.edited_at.max(row.state_at)));
    let unused = last_used.is_some_and(|last| at - last >= UNUSED);
    row.why = (now == TemplateState::Archived && unused).then(|| NOT_USED.to_string());
    row.state = now.name().to_string();
    row.state_at = at;
    row.sendable_again_at = None;
}

/// Meta moved it to another category. Its words stay.
pub(super) fn moved(row: &mut WhatsAppTemplate, to: Category, at: i64) {
    let from = Category::named(&row.category);
    if from == Some(to) {
        return;
    }
    row.moved_from = from.map(|from| from.name().to_string());
    row.moved_at = Some(at);
    row.moves_to = Some(to.name().to_string());
    row.moves_on = Some(at);
    let same = Template {
        category: to,
        ..template(row)
    };
    write(row, &same);
}

pub(super) fn state(row: &WhatsAppTemplate) -> TemplateState {
    TemplateState::of(&row.state)
}

/// Counts an edit of an active template, once.
pub(super) fn count_edit(row: &mut WhatsAppTemplate, at: i64) {
    // Meta tells of Blank's own edit a moment later.
    const SAME: i64 = 120;
    if row.edits.iter().any(|edit| (edit - at).abs() < SAME) {
        return;
    }
    row.edits.push(at);
    row.edits.sort_unstable();
    let old = row.edits.len().saturating_sub(MOST_EDITS);
    row.edits.drain(..old);
    row.editable_again_at = editable_again(&row.edits, at);
}

/// Whether a template is the same for Meta as one it lists.
fn same_words(one: &Template, theirs: &Template) -> bool {
    let written = |template: &Template| {
        let ids = TemplateIds {
            file: Some(""),
            cards: &[const { String::new() }; MOST_CARDS],
            ..TemplateIds::default()
        };
        let mut whole = template.for_edit(&ids);
        // Meta leaves it out when it is its own time.
        if let Some(Value::Object(whole)) = &mut whole {
            whole.remove("message_send_ttl_seconds");
        }
        whole
    };
    written(one) == written(&with_own(theirs.clone(), one.clone()))
}

/// Whether Meta may do the same with both, and takes no more for one than for the other. What was
/// chosen for none of its own is as `usual`.
pub(super) fn same_offer(one: &Template, other: &Template, usual: OfferChanges) -> bool {
    let same_price = match (&one.highest_price, &other.highest_price) {
        (Some(one), Some(other)) => one.is_same(other),
        (one, other) => one.is_none() && other.is_none(),
    };
    let changes = |template: &Template| template.changes.unwrap_or(usual);
    same_price && changes(one) == changes(other)
}

/// What somebody chose for one template. Meta lists what it may change also when nobody chose
/// anything there, and that goes on following the setting for all offers.
fn as_chosen(
    at_meta: Option<OfferChanges>,
    mine: Option<OfferChanges>,
    usual: OfferChanges,
) -> Option<OfferChanges> {
    let here = mine.unwrap_or(usual);
    let at_meta = at_meta.map(|at_meta| OfferChanges {
        // Meta doesn't say this one.
        hyperlink_formatting: here.hyperlink_formatting,
        ..at_meta
    });
    at_meta.filter(|at_meta| *at_meta != here).or(mine)
}

/// What Meta lists, with what only Blank knows of it.
fn with_own(mut theirs: Template, mine: Template) -> Template {
    let own = mine.files().into_iter();
    let mut own: HashMap<_, _> = own.map(|own| ((own.at, own.goes), own.file)).collect();
    for SampleFile { at, goes, file } in theirs.files_mut() {
        if let Some(own) = own.remove(&(at, goes)) {
            *file = own.clone();
        }
    }
    drop(own);
    // Meta doesn't always tell which apps take a login code.
    if let (
        TemplateKind::OneTap(theirs) | TemplateKind::ZeroTap(theirs),
        TemplateKind::OneTap(mine) | TemplateKind::ZeroTap(mine),
    ) = (&mut theirs.kind, mine.kind)
        && theirs.apps.is_empty()
    {
        *theirs = mine;
    }
    if theirs.ready == mine.ready && theirs.ready_types.is_empty() {
        theirs.ready_types = mine.ready_types;
    }
    theirs
}
