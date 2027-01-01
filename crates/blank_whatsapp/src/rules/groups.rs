//! What can be wrong with a WhatsApp group.

use crate::{
    FileRef, Refusal, SaveGroup,
    rules::{files::tenths, text::too_long},
};

pub const LONGEST_NAME: usize = 128;
pub const LONGEST_ABOUT: usize = 2048;
/// The most people in a group, without the business.
pub const MOST_PEOPLE: usize = 8;
pub const MOST_PINNED: usize = 3;
/// The sides a photo has to have at least, in pixels.
pub const SMALLEST_PHOTO: u32 = 192;
pub(crate) const NOT_SQUARE: &str = "Choose a square photo.";
pub const PHOTO_ENDINGS: [&str; 2] = ["jpg", "jpeg"];

pub fn check_group(group: &SaveGroup) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if group.name.trim().is_empty() {
        wrong.push(Refusal::empty("name", "Enter a name."));
    }
    wrong.extend(too_long("name", &group.name, LONGEST_NAME));
    let about = group.about.as_deref().unwrap_or_default();
    wrong.extend(too_long("about", about, LONGEST_ABOUT));
    wrong
}

/// What is wrong with the photo of a group. Its width and height have to be known.
pub fn wrong_photo(photo: &FileRef) -> Option<Refusal> {
    let size = photo.size.saturating_add(50_000) / 100_000;
    let (wide, high) = (photo.width.unwrap_or(0), photo.height.unwrap_or(0));
    let fits = photo
        .name
        .rsplit_once('.')
        .is_some_and(|(_, ending)| PHOTO_ENDINGS.contains(&ending.to_ascii_lowercase().as_str()));
    let why = if !fits {
        format!("{} won't work here.", photo.name)
    } else if size > 50 {
        let mb = tenths(size);
        format!("This photo is {mb} MB. Meta's limit for photos is 5 MB.")
    } else if wide != high {
        NOT_SQUARE.to_string()
    } else if wide < SMALLEST_PHOTO {
        format!(
            "This photo is {wide} by {high} pixels. It has to be at least {SMALLEST_PHOTO} by \
             {SMALLEST_PHOTO}."
        )
    } else {
        return None;
    };
    Some(Refusal::at("photo", why))
}
