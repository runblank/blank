//! Photos as Meta takes them: a JPG, PNG or WebP of up to 5 MB.

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder,
    imageops::FilterType, metadata::Orientation,
};

/// The most bytes Meta takes.
const MOST_BYTES: usize = 5 * 1000 * 1000;

/// The most bytes of a picture in a flow, so that the flow opens at once.
const MOST_IN_FLOW: usize = 300 * 1000;

/// The shortest side that Meta takes of a product's picture.
const SHORTEST_IN_CATALOG: u32 = 500;

/// How long and high the picture on the card of a web page is, for a fine screen.
const ON_CARD: u32 = 192;

/// The most dots of a picture on the web that is opened for that.
const MOST_DOTS: u64 = 40_000_000;

/// How long the longer side stays when a photo has to get smaller, the largest first. WhatsApp
/// shows none larger than the first.
const SIDES: [u32; 5] = [4096, 2560, 1600, 1080, 640];

/// How much of a photo stays when it is written again, out of 100.
const QUALITY: u8 = 85;

/// The most memory one photo may take while it is open.
const MOST_MEMORY: u64 = 512 * 1024 * 1024;

/// A photo that Meta takes.
pub(super) struct Photo {
    pub(super) bytes: Vec<u8>,
    pub(super) mime: &'static str,
    /// How its name ends.
    pub(super) ending: &'static str,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Reads a photo, whatever its name says, and makes it smaller when it is too large. Nothing
/// when it is no photo that can be read. It takes a while, so it doesn't belong on a thread
/// that others wait for.
pub(super) fn fit(bytes: Vec<u8>) -> Option<Photo> {
    fit_into(bytes, MOST_BYTES, true)
}

/// The same for a picture in a flow, which is a JPG or PNG.
pub(super) fn fit_in_flow(bytes: Vec<u8>) -> Option<Photo> {
    fit_into(bytes, MOST_IN_FLOW, false)
}

/// The same for a product of the catalog, always as a JPG. A small one is made larger, because
/// Meta takes none that is smaller.
pub(super) fn fit_in_catalog(bytes: Vec<u8>) -> Option<Vec<u8>> {
    let photo = fit_into(bytes, MOST_BYTES, false)?;
    let short = photo.width.min(photo.height).max(1);
    if photo.ending == "jpg" && short >= SHORTEST_IN_CATALOG {
        return Some(photo.bytes);
    }
    let format = image::guess_format(&photo.bytes).ok()?;
    let mut decoder = reader(&photo.bytes, format).into_decoder().ok()?;
    let held = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut larger = DynamicImage::from_decoder(decoder).ok()?;
    larger.apply_orientation(held);
    if short < SHORTEST_IN_CATALOG {
        let side = |side: u32| (side * SHORTEST_IN_CATALOG).div_ceil(short).min(SIDES[0]);
        let (width, height) = (side(photo.width), side(photo.height));
        larger = larger.resize_exact(width, height, FilterType::Triangle);
    }
    let mut written = Vec::new();
    on_white(&larger)
        .write_with_encoder(JpegEncoder::new_with_quality(&mut written, QUALITY))
        .ok()?;
    Some(written)
}

/// The middle of a picture from the web, small and always written anew as a JPG.
pub(super) fn fit_on_card(bytes: &[u8]) -> Option<Vec<u8>> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    ) {
        return None;
    }
    let mut decoder = reader(bytes, format).into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MOST_DOTS {
        return None;
    }
    let held = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(held);
    let small = picture.resize_to_fill(ON_CARD, ON_CARD, FilterType::Triangle);
    let mut written = Vec::new();
    on_white(&small)
        .write_with_encoder(JpegEncoder::new_with_quality(&mut written, QUALITY))
        .ok()?;
    Some(written)
}

fn fit_into(bytes: Vec<u8>, most: usize, webp: bool) -> Option<Photo> {
    let format = image::guess_format(&bytes).ok()?;
    let (mime, ending) = match format {
        ImageFormat::Jpeg => ("image/jpeg", "jpg"),
        ImageFormat::Png => ("image/png", "png"),
        ImageFormat::WebP => ("image/webp", "webp"),
        _ => return None,
    };
    let mut decoder = reader(&bytes, format).into_decoder().ok()?;
    // A phone writes down how it was held, and that is lost when the photo is written again.
    let held = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    if bytes.len() <= most && (webp || format != ImageFormat::WebP) {
        let (mut width, mut height) = decoder.dimensions();
        if let Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH = held
        {
            (width, height) = (height, width);
        }
        drop(decoder);
        return Some(Photo {
            bytes,
            mime,
            ending,
            width,
            height,
        });
    }
    let mut photo = DynamicImage::from_decoder(decoder).ok()?;
    photo.apply_orientation(held);
    for side in SIDES {
        if photo.width().max(photo.height()) > side {
            photo = photo.resize(side, side, FilterType::Triangle);
        }
        let mut smaller = Vec::new();
        on_white(&photo)
            .write_with_encoder(JpegEncoder::new_with_quality(&mut smaller, QUALITY))
            .ok()?;
        if smaller.len() <= most {
            return Some(Photo {
                bytes: smaller,
                mime: "image/jpeg",
                ending: "jpg",
                width: photo.width(),
                height: photo.height(),
            });
        }
    }
    None
}

fn reader(bytes: &[u8], format: ImageFormat) -> ImageReader<Cursor<&[u8]>> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    reader
}

/// A JPG has no see-through places, so they turn white instead of black.
fn on_white(photo: &DynamicImage) -> DynamicImage {
    if !photo.color().has_alpha() {
        return photo.to_rgb8().into();
    }
    let mut flat = photo.to_rgba8();
    for pixel in flat.pixels_mut() {
        let [red, green, blue, seen] = pixel.0;
        let over = |part: u8| {
            let (part, seen) = (u16::from(part), u16::from(seen));
            ((part * seen + 255 * (255 - seen)) / 255) as u8
        };
        pixel.0 = [over(red), over(green), over(blue), 255];
    }
    DynamicImage::from(flat).to_rgb8().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A photo with so much in it that it doesn't get small by itself.
    fn busy(format: ImageFormat) -> Vec<u8> {
        let mut seed = 1_u32;
        let photo = image::RgbImage::from_fn(1800, 900, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8])
        });
        let mut bytes = Cursor::new(Vec::new());
        photo.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn only_a_photo_that_is_too_large_changes() {
        let bytes = busy(ImageFormat::Png);
        let same = fit_into(bytes.clone(), bytes.len(), true).unwrap();
        assert_eq!(
            (same.mime, same.width, same.height),
            ("image/png", 1800, 900)
        );
        assert!(same.bytes == bytes);

        let most = bytes.len() / 2;
        let smaller = fit_into(bytes, most, true).unwrap();
        assert!(smaller.bytes.len() <= most);
        assert_eq!(smaller.mime, "image/jpeg");
        assert_eq!(smaller.width, 2 * smaller.height);
        assert!(fit_into(b"%PDF-1.7 no photo".to_vec(), most, true).is_none());
    }
}
