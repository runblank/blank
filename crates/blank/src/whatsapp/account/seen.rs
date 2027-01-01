//! What customers see who open the business on their phone, beside the pages about its blue
//! tick and its username.

use blank_protocol::whatsapp::NumberFound;
use blank_ui::whatsapp::{Page, Profile};
use gpui::{App, Div, Entity};

use crate::whatsapp::{
    chats::Files,
    parts::{phone, phone_side, written_phone},
};

/// The phone with the page of the business, with the tick and the username it would have.
pub(super) fn seen(
    found: &NumberFound,
    tick: bool,
    username: Option<&str>,
    files: &Entity<Files>,
    cx: &App,
) -> Div {
    let profile = &found.profile;
    let photo = profile.photo.clone();
    let picture = photo.as_ref();
    let picture = picture.and_then(|photo| Files::picture(files, photo, cx));
    let page = Profile {
        photo,
        tick,
        username: username.unwrap_or_default().to_string(),
        number: written_phone(&found.number.phone),
        description: profile.description.clone(),
        category: profile.category.clone(),
        address: profile.address.clone(),
        ..Profile::default()
    };
    let phone = phone("account-phone", profile.name.clone());
    let phone = phone.pictures(move |_| picture.clone());
    phone_side(phone.page(Page::Profile(page)), cx)
}
