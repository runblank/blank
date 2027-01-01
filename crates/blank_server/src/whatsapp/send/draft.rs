//! A message before it goes out: its files found, its products looked up, and everything in
//! it checked. Nothing is written yet.

use std::path::PathBuf;

use blank_db::{WhatsAppBy, WhatsAppFlow};
use blank_whatsapp::{
    Content, FileRef, Header, Location, Refusal,
    rules::{
        files::Attached,
        message::check,
        place::{NOT_A_PLACE, Place, read_place},
    },
};

use super::{maps, products};
use crate::whatsapp::{
    files::{self, Found, Goes, wont_work},
    functions::{By, Work, broke},
};

pub(super) struct Draft {
    pub(super) content: Content,
    /// The files in it, in their order.
    files: Vec<(Found, Goes)>,
}

impl Draft {
    /// Looks at a whole message, as a form holds it. What only customers, templates or other
    /// functions write can't be sent like this.
    pub(super) async fn of(work: &Work, mut content: Content) -> Result<Draft, Vec<Refusal>> {
        if !is_written(&content) {
            let why = format!("A message can't be of the kind {}.", content.kind());
            return Err(vec![Refusal::at("content", why)]);
        }
        let mut wrong = Vec::new();
        let files = find_files(work, &mut content, &mut wrong);
        if let Content::Flow { flow, text, label } = &mut content {
            wrong.extend(find_flow(work, flow, text, label).await?);
        }
        for more in check(&content) {
            if !wrong.contains(&more) {
                wrong.push(more);
            }
        }
        if let Content::Location(place) = &mut content {
            wrong.extend(find_place(place).await);
        }
        wrong.extend(products::look_up(work, &mut content).await?);
        match wrong.is_empty() {
            true => Ok(Draft { content, files }),
            false => Err(wrong),
        }
    }

    /// Puts its files with the others of WhatsApp, in the form Meta takes, and gives the
    /// message as it is kept.
    pub(super) async fn keep_files(mut self, work: &Work) -> Result<Content, Vec<Refusal>> {
        let workspace = work.shared.folder().map(PathBuf::from).unwrap_or_default();
        let (mut kept, mut wrong, mut seconds) = (Vec::new(), Vec::new(), 0);
        for ((at, _), (found, goes)) in places(&self.content).into_iter().zip(self.files) {
            let name = found.file.name.clone();
            match files::keep(&workspace, found, goes).await.map_err(broke)? {
                Some(file) => {
                    seconds = file.seconds;
                    kept.push(file.file);
                }
                None => wrong.push(wont_work(&at, &name)),
            }
        }
        if !wrong.is_empty() {
            return Err(wrong);
        }
        for (file, kept) in self.content.files_mut().into_iter().zip(kept) {
            *file = kept;
        }
        if let Content::Voice { seconds: lasts, .. } = &mut self.content {
            *lasts = seconds;
        }
        Ok(self.content)
    }
}

/// Whether somebody writes such a message by hand.
fn is_written(content: &Content) -> bool {
    matches!(
        content,
        Content::Text { .. }
            | Content::Photo { .. }
            | Content::Video { .. }
            | Content::Document { .. }
            | Content::Sticker { .. }
            | Content::Voice { .. }
            | Content::Buttons { .. }
            | Content::List { .. }
            | Content::Link { .. }
            | Content::CallButton { .. }
            | Content::Cards { .. }
            | Content::Location(_)
            | Content::Contact(_)
            | Content::AskFor { .. }
            | Content::Flow { .. }
            | Content::Product { .. }
            | Content::Products { .. }
            | Content::ProductCards { .. }
            | Content::Catalog { .. }
    )
}

/// Where each file of a message stands, and as what it goes out.
fn places(content: &Content) -> Vec<(String, Goes)> {
    let one = |at: &str, goes| vec![(at.to_string(), goes)];
    match content {
        Content::Photo { .. } => one("file", Goes::As(Attached::Photo)),
        Content::Video { .. } => one("file", Goes::As(Attached::Video)),
        Content::Document { .. } => one("file", Goes::As(Attached::Document)),
        Content::Sticker { .. } => one("file", Goes::As(Attached::Sticker)),
        Content::Voice { .. } => one("file", Goes::Voice),
        Content::Buttons { header, .. } | Content::Link { header, .. } => {
            let goes = match header {
                Header::Image { file: Some(_) } => Attached::Photo,
                Header::Video { file: Some(_) } | Header::Gif { file: Some(_) } => Attached::Video,
                Header::Document { file: Some(_) } => Attached::Document,
                _ => return Vec::new(),
            };
            one("header.file", Goes::As(goes))
        }
        Content::Cards { cards, .. } => {
            let cards = cards.iter().enumerate();
            let files = cards.filter_map(|(place, card)| {
                let goes = match Attached::of(&card.file.as_ref()?.name) {
                    Some(Attached::Video) => Attached::Video,
                    _ => Attached::Photo,
                };
                Some((format!("cards.{place}.file"), Goes::As(goes)))
            });
            files.collect()
        }
        _ => Vec::new(),
    }
}

/// Finds every file of a message, and puts what is known of it in its place. Somebody who
/// presses a button handed it over before; an agent names one in its own folders.
fn find_files(work: &Work, content: &mut Content, wrong: &mut Vec<Refusal>) -> Vec<(Found, Goes)> {
    let workspace = work.shared.folder().map(PathBuf::from).unwrap_or_default();
    let turn = match work.by {
        By::Hand => None,
        By::Agent { turn } => work.shared.file_turn(turn),
    };
    let folders = turn.map(|turn| turn.folders()).unwrap_or_default();
    let find = |file: &FileRef| match work.by {
        By::Hand => files::handed_over(&workspace, file),
        By::Agent { .. } => files::named(&workspace, &folders, file.path.as_deref()?),
    };
    let mut all = Vec::new();
    let places = places(content);
    for (file, (at, goes)) in content.files_mut().into_iter().zip(places) {
        let Some(found) = find(file) else {
            wrong.push(no_file(work, &at, file));
            continue;
        };
        // What the rules for messages leave out.
        if goes == Goes::Voice {
            wrong.extend(files::wrong(goes, &at, &found.file));
        }
        *file = found.file.clone();
        all.push((found, goes));
    }
    all
}

fn no_file(work: &Work, at: &str, file: &FileRef) -> Refusal {
    match work.by {
        By::Hand => wont_work(at, &file.name),
        By::Agent { .. } => Refusal::at(at, "There is no file with this name.")
            .next("the full path of a file you may use"),
    }
}

/// A place may come as a link from Google Maps, or as numbers, where its address stands.
async fn find_place(place: &mut Location) -> Option<Refusal> {
    if (place.latitude, place.longitude) != (0.0, 0.0) {
        let real = place.latitude.abs() <= 90.0 && place.longitude.abs() <= 180.0;
        return (!real).then(|| Refusal::at("address", NOT_A_PLACE));
    }
    for text in [&mut place.address, &mut place.name] {
        if let Some(point) = point_of(text).await {
            (place.latitude, place.longitude) = point;
            // It said where the place is, and is no address to show.
            text.clear();
            return None;
        }
    }
    Some(Refusal::at("address", NOT_A_PLACE))
}

/// Where the place is that somebody pasted.
pub(super) async fn point_of(text: &str) -> Option<(f64, f64)> {
    match read_place(text)? {
        Place::Link(link) => maps::point(&link).await,
        Place::Point(latitude, longitude) => Some((latitude, longitude)),
    }
}

/// A flow has to be published. What wasn't said stands in the flow: its words and its button.
async fn find_flow(
    work: &Work,
    name: &str,
    text: &mut String,
    label: &mut String,
) -> Result<Option<Refusal>, Vec<Refusal>> {
    if name.trim().is_empty() {
        return Ok(None);
    }
    let row = work
        .db
        .whatsapp_row::<WhatsAppFlow>(WhatsAppBy::Person, &[name]);
    let row = row.await.map_err(broke)?;
    let goes = row.filter(|flow| matches!(&*flow.state, "published" | "slowed down"));
    let Some(flow) = goes else {
        let why = format!("{name} isn't published.");
        return Ok(Some(Refusal::at("flow", why)));
    };
    if work.by != By::Hand {
        for (said, known) in [(text, flow.text), (label, flow.button)] {
            if said.trim().is_empty() {
                *said = known;
            }
        }
    }
    Ok(None)
}
