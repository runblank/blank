//! The small card under a link. Meta shows one on the customer's phone under the first link of a
//! text and says nothing about it, so Blank reads the page itself: once for each address, after a
//! message with it went out, and never because of what a customer wrote.

mod ask;
mod says;

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use blank_db::{WhatsAppBy, WhatsAppMessage, WhatsAppPage};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::rules::address::{LONGEST_ADDRESS, addresses_in};
use reqwest::Url;
use tokio::{sync::Mutex, time::timeout};

use super::{files, news, photo};
use crate::shared::Shared;

/// How long a page gets to answer, and its picture after that.
const TIME_LIMIT: Duration = Duration::from_secs(5);

/// How long a page that says nothing isn't asked again.
const ASKED_AGAIN: Duration = Duration::from_secs(60 * 60);

/// When the pages were asked that said nothing. Only one page is read at a time.
#[derive(Default)]
pub(super) struct Pages(Mutex<HashMap<String, Instant>>);

/// Puts the card under a message that went out. Nobody waits for it.
pub(super) fn went_out(shared: &Arc<Shared>, message: &WhatsAppMessage) {
    let Some(address) = first_address(&message.text) else {
        return;
    };
    let (shared, id, chat) = (shared.clone(), message.id.clone(), message.chat.clone());
    tokio::spawn(async move {
        if let Err(error) = put(&shared, &id, &chat, address).await {
            let reason = error.root_cause().to_string();
            tracing::warn!(reason, "the card of a web page was not kept");
        }
    });
}

/// The first address in a text, as the card is kept by it.
fn first_address(text: &str) -> Option<Url> {
    let first = addresses_in(text).into_iter().next()?;
    // What makes words bold stands around the address and is no part of it.
    let marks = ['*', '_', '~'];
    let marked = text[..first.start].ends_with(marks);
    let address = match marked {
        true => text[first].trim_end_matches(marks),
        false => &text[first],
    };
    let address = Url::parse(address).ok()?;
    (address.as_str().len() <= LONGEST_ADDRESS).then_some(address)
}

async fn put(shared: &Arc<Shared>, message: &str, chat: &str, address: Url) -> anyhow::Result<()> {
    let db = shared.database().filter(|_| !shared.is_moving());
    let (Some(db), Some(workspace)) = (db, shared.folder()) else {
        return Ok(());
    };
    let name = address.to_string();
    let mut silent = shared.whatsapp.pages.0.lock().await;
    if db.whatsapp_pages(vec![name.clone()]).await?.is_empty() {
        silent.retain(|_, asked| asked.elapsed() < ASKED_AGAIN);
        if silent.contains_key(&name) {
            return Ok(());
        }
        let Some((says, picture)) = read(address).await else {
            silent.insert(name, Instant::now());
            return Ok(());
        };
        let picture = picture.map(|bytes| keep(workspace, &bytes)).transpose()?;
        let page = WhatsAppPage {
            address: name.clone(),
            title: says.title,
            text: says.text,
            picture,
        };
        db.keep_whatsapp_page(page).await?;
    }
    drop(silent);
    let under = move |row: &mut WhatsAppMessage| row.page = Some(name);
    db.change_whatsapp_row(WhatsAppBy::Blank, &[message], under)
        .await?;
    news::changed(shared, &[Part::Messages], Some(chat));
    Ok(())
}

/// Reads what a page says of itself, with its picture when that can be shown.
async fn read(address: Url) -> Option<(says::Says, Option<Vec<u8>>)> {
    let (at, page) = timeout(TIME_LIMIT, ask::page(address)).await.ok()??;
    let says = says::read(&String::from_utf8_lossy(&page))?;
    let picture = async {
        let picture = at.join(says.picture.as_ref()?).ok()?;
        let picture = timeout(TIME_LIMIT, ask::picture(picture)).await.ok()??;
        // It takes a while to make it small.
        let small = tokio::task::spawn_blocking(move || photo::fit_on_card(&picture));
        small.await.ok()?
    };
    let picture = picture.await;
    Some((says, picture))
}

/// Puts a picture with the files of messages. Gives its path there.
fn keep(workspace: &Path, picture: &[u8]) -> anyhow::Result<String> {
    let (folder, path) = files::new_place(workspace)?;
    fs::write(folder.join("page.jpg"), picture)?;
    Ok(format!("{path}/page.jpg"))
}
