//! The pictures on the screens of a flow: kept with the other files of WhatsApp, and written
//! into the flow for Meta.

use std::{collections::HashMap, fs, path::PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use blank_core::file_field::path_in;
use blank_whatsapp::{FileRef, Flow, FlowPart, FlowPartKind, FlowScreen, Refusal};

use crate::{
    shared::Shared,
    whatsapp::{
        files::{self, Found, Goes},
        functions::{By, Work, broke},
        photo,
    },
};

/// A picture that isn't kept yet, with its screen and its part.
pub(super) struct Picture {
    at: (usize, usize),
    found: Found,
}

/// Looks for the pictures that the flow didn't have before. One that isn't there is taken out,
/// so that the rules ask for it, and an agent hears which one it is.
pub(super) async fn find(
    work: &Work,
    flow: &mut Flow,
    before: &Flow,
) -> Result<Vec<Picture>, Vec<Refusal>> {
    let kept: Vec<&String> = before
        .screens
        .iter()
        .flat_map(|screen| &screen.parts)
        .filter(|part| part.kind == FlowPartKind::Image)
        .map(|part| &part.ask)
        .collect();
    let (mut new, mut gone) = (Vec::new(), Vec::new());
    for (at, part) in pictures(flow) {
        if part.ask.is_empty() || kept.contains(&&part.ask) {
            continue;
        }
        let file = FileRef {
            path: Some(part.ask.clone()),
            ..FileRef::default()
        };
        match files::given(work, &file).await {
            Some(found) => new.push(Picture { at, found }),
            None => {
                let field = format!("screens.{}.parts.{}.ask", at.0, at.1);
                gone.push(files::not_there(work, &field, &file));
                part.ask.clear();
            }
        }
    }
    match work.by {
        By::Agent { .. } if !gone.is_empty() => Err(gone),
        _ => Ok(new),
    }
}

/// Keeps them as Meta takes them, and takes out what is no picture.
pub(super) async fn keep(
    work: &Work,
    flow: &mut Flow,
    new: Vec<Picture>,
) -> Result<(), Vec<Refusal>> {
    let workspace = work.shared.folder().map(PathBuf::from).unwrap_or_default();
    for Picture { at, found } in new {
        let kept = files::keep(&workspace, found, Goes::InFlow).await;
        let path = kept.map_err(broke)?.and_then(|kept| kept.file.path);
        let (screen, part) = at;
        flow.screens[screen].parts[part].ask = path.unwrap_or_default();
    }
    Ok(())
}

/// Reads the pictures for Meta, by their paths. One that is gone is left out.
pub(super) fn read(work: &Work, flow: &mut Flow) -> HashMap<String, String> {
    let workspace = work.shared.folder();
    let read = pictures(flow).filter_map(|(_, part)| {
        let bytes = fs::read(path_in(workspace?, &part.ask)?).ok()?;
        Some((part.ask.clone(), STANDARD.encode(bytes)))
    });
    read.collect()
}

fn pictures(flow: &mut Flow) -> impl Iterator<Item = ((usize, usize), &mut FlowPart)> {
    let screens = flow.screens.iter_mut().enumerate();
    let parts = screens.flat_map(|(screen, one)| {
        let parts = one.parts.iter_mut().enumerate();
        parts.map(move |(place, part)| ((screen, place), part))
    });
    parts.filter(|(_, part)| part.kind == FlowPartKind::Image)
}

/// Keeps the pictures that Meta gave in base64. Gives whether all could be kept.
pub(super) fn take_in(shared: &Shared, screens: &mut [FlowScreen]) -> bool {
    let parts = screens.iter_mut().flat_map(|screen| &mut screen.parts);
    let mut all = true;
    for part in parts.filter(|part| part.kind == FlowPartKind::Image) {
        let given = std::mem::take(&mut part.ask);
        // It can say first what it is, as an address in a page does.
        let given = given.rsplit_once("base64,").map_or(&*given, |two| two.1);
        let kept = STANDARD.decode(given).ok().and_then(|bytes| {
            let picture = photo::fit_in_flow(bytes)?;
            let (folder, path) = files::new_place(shared.folder()?).ok()?;
            let name = format!("picture.{}", picture.ending);
            fs::write(folder.join(&name), picture.bytes).ok()?;
            Some(format!("{path}/{name}"))
        });
        all &= kept.is_some();
        part.ask = kept.unwrap_or_default();
    }
    all
}
