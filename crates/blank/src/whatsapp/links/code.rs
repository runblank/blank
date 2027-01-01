//! The code of a link: how it is drawn, and how it is saved for print.

use std::{fs, io::Cursor, path::PathBuf};

use anyhow::Context as _;
use blank_theme::ActiveTheme;
use blank_whatsapp::QrCode;
use gpui::{
    App, Bounds, IntoElement, Pixels, Task, Window, black, canvas, div, fill, point, prelude::*,
    px, size, white,
};
use image::{DynamicImage, GrayImage, ImageFormat};

use crate::{mail_thread_format::safe_file_name, new_file::dialog_folder};

/// How wide the box of the code is.
const BOX: f32 = 232.0;
/// The white edge that a phone needs to find the code, in modules.
const EDGE: usize = 3;
/// How many pixels the picture for print has at least.
const PRINTED: u32 = 1050;

/// The kinds of files a code is saved as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedAs {
    Svg,
    Png,
}

/// The code in a white box, in every theme, because phones read black on white best.
pub fn code_box(code: &QrCode, cx: &App) -> impl IntoElement + use<> {
    let code = code.clone();
    let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        draw_code(&code, bounds, window);
    };
    div()
        .flex_none()
        .size(px(BOX))
        .rounded(px(6.0))
        .border_1()
        .border_color(cx.theme().colors.line)
        .bg(white())
        .child(canvas(|_, _, _| (), draw).size_full())
}

/// Draws the black modules, each from one whole point of the screen to another, so that no
/// light seam shows between two of them.
fn draw_code(code: &QrCode, bounds: Bounds<Pixels>, window: &mut Window) {
    let modules = (code.side() + 2 * EDGE) as f32;
    let scale = window.scale_factor();
    let snapped = |at: Pixels| px((f32::from(at) * scale).round() / scale);
    let left = |column: usize| {
        let share = (column + EDGE) as f32 / modules;
        snapped(bounds.origin.x + bounds.size.width * share)
    };
    let top = |row: usize| {
        let share = (row + EDGE) as f32 / modules;
        snapped(bounds.origin.y + bounds.size.height * share)
    };
    for row in 0..code.side() {
        let mut column = 0;
        while column < code.side() {
            let from = column;
            while code.is_black(row, column) {
                column += 1;
            }
            if column > from {
                let corner = point(left(from), top(row));
                let length = size(left(column) - corner.x, top(row + 1) - corner.y);
                window.paint_quad(fill(Bounds::new(corner, length), black()));
            }
            column += 1;
        }
    }
}

/// Asks where to save the code of the link `name`, and writes it there. Gives whether that
/// worked; a person who closes the dialog wanted nothing.
pub fn save_code(code: QrCode, name: &str, kind: SavedAs, cx: &App) -> Task<bool> {
    let ending = match kind {
        SavedAs::Svg => "svg",
        SavedAs::Png => "png",
    };
    // A name such as "Shop 1/2" would lose its first part as a file name.
    let name = format!("{}.{ending}", name.replace(['/', '\\'], "-"));
    let asked = cx.prompt_for_new_path(&dialog_folder(), safe_file_name(&name).as_deref());
    cx.background_spawn(async move {
        let saved = async {
            let Some(path) = asked.await?? else {
                return Ok(());
            };
            let bytes = match kind {
                SavedAs::Svg => code.svg().into_bytes(),
                SavedAs::Png => picture(&code)?,
            };
            fs::write::<PathBuf, _>(path, bytes)?;
            anyhow::Ok(())
        };
        saved.await.is_ok()
    })
}

/// The code as a PNG file.
fn picture(code: &QrCode) -> anyhow::Result<Vec<u8>> {
    let (side, dots) = code.picture(PRINTED);
    let dots = GrayImage::from_raw(side, side, dots).context("the picture has no size")?;
    let mut file = Cursor::new(Vec::new());
    DynamicImage::ImageLuma8(dots).write_to(&mut file, ImageFormat::Png)?;
    Ok(file.into_inner())
}
