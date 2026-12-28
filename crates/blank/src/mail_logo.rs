//! The official logos of the email services Blank connects to.
//!
//! A drawing is made at twice the size its file names and then scaled to fit, so the files
//! name the size the logos are shown at, which keeps their edges smooth.

use std::sync::{Arc, OnceLock};

use blank_protocol::MailKind;
use gpui::{AnyElement, Image, ImageFormat, Pixels, img, prelude::*};

/// Gmail's logo, as Google draws it.
const GMAIL: &[u8] = include_bytes!("../assets/mail/gmail.svg");

/// Outlook's logo, as Microsoft draws it.
const OUTLOOK: &[u8] = include_bytes!("../assets/mail/outlook.svg");

/// The service's logo in its own colors, as a square of `size` pixels that never shrinks
/// in a row.
pub fn mail_logo(kind: MailKind, size: Pixels) -> AnyElement {
    static GMAIL_IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    static OUTLOOK_IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    let (image, drawing) = match kind {
        MailKind::Gmail => (&GMAIL_IMAGE, GMAIL),
        MailKind::Outlook => (&OUTLOOK_IMAGE, OUTLOOK),
    };
    let image = image
        .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Svg, drawing.to_vec())))
        .clone();
    img(image).flex_none().size(size).into_any_element()
}
