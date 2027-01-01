//! WhatsApp's own logo.

use std::sync::{Arc, OnceLock};

use gpui::{AnyElement, Image, ImageFormat, Pixels, img, prelude::*};

/// The logo, as Meta draws it.
const DRAWING: &[u8] = include_bytes!("../../assets/whatsapp/logo.svg");

/// The logo in its own green, as a square of `size` pixels that never shrinks in a row.
pub fn logo(size: Pixels) -> AnyElement {
    static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    let image = IMAGE
        .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Svg, DRAWING.to_vec())))
        .clone();
    img(image).flex_none().size(size).into_any_element()
}
