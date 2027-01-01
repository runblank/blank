//! WhatsApp's own colors, as its chats have them on a phone.

use gpui::{Hsla, rgb};

/// The phone around the screen.
pub(super) fn frame() -> Hsla {
    rgb(0x14181d).into()
}

/// The thin line around the phone.
pub(super) fn frame_line() -> Hsla {
    rgb(0x3b424b).into()
}

/// The battery's line.
pub(super) fn battery() -> Hsla {
    rgb(0x7b858c).into()
}

/// The ground of the screen, of a message that came in and of a sheet.
pub(super) fn paper() -> Hsla {
    rgb(0xffffff).into()
}

/// The ground of the chat, under its pattern.
pub(super) fn wallpaper() -> Hsla {
    rgb(0xe8e4dd).into()
}

/// Main text.
pub(super) fn ink() -> Hsla {
    rgb(0x111b21).into()
}

/// The line under the head of the chat and above a button.
pub(super) fn line() -> Hsla {
    rgb(0xe9edef).into()
}
