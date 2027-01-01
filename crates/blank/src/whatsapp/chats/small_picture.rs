//! Makes a picture small enough to be kept for a chat.

use std::{io::Cursor, sync::Arc};

use gpui::RenderImage;
use image::{
    DynamicImage, Frame, ImageDecoder, ImageReader, imageops::FilterType,
    metadata::Orientation::NoTransforms,
};

/// The smallest size that still fills a picture in a bubble on a fine screen.
pub(super) const IN_BUBBLE: (f32, f32) = (464.0, 296.0);

/// Reads a picture and makes it smaller when it is larger than a bubble shows. Nothing when
/// the bytes are no picture Blank can read.
pub fn small_picture(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    picture_to_fill(IN_BUBBLE, bytes)
}

/// The same for a place of so many dots across and down.
pub(super) fn picture_to_fill(
    (across, down): (f32, f32),
    bytes: &[u8],
) -> Option<Arc<RenderImage>> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format();
    let mut decoder = reader.ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().unwrap_or(NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    let (width, height) = (picture.width() as f32, picture.height() as f32);
    let scale = (across / width).max(down / height);
    if scale < 1.0 {
        let smaller = |length: f32| (length * scale).ceil() as u32;
        picture = picture.resize_exact(smaller(width), smaller(height), FilterType::Triangle);
    }
    let mut dots = picture.into_rgba8();
    // GPUI takes blue first.
    for dot in dots.as_chunks_mut::<4>().0 {
        dot.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(dots)])))
}
