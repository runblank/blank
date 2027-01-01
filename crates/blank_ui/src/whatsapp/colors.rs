//! WhatsApp's own colors, as its chats have them on a phone.

use gpui::{Hsla, rgb, rgba};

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

/// The text in the box for writing while it is empty.
pub(super) fn hint() -> Hsla {
    rgb(0x8696a0).into()
}

/// Icons in the head of the chat.
pub(super) fn head_icon() -> Hsla {
    rgb(0x3b4a54).into()
}

/// Icons in the box for writing and on a sheet.
pub(super) fn icon() -> Hsla {
    rgb(0x54656f).into()
}

/// The line under the head of the chat and above a button.
pub(super) fn line() -> Hsla {
    rgb(0xe9edef).into()
}

/// The round button that records.
pub(super) fn green() -> Hsla {
    rgb(0x1daa61).into()
}

/// The ground behind a business's letters.
pub(super) fn letters_fill() -> Hsla {
    rgb(0xd9e6df).into()
}

/// A business's letters.
pub(super) fn letters() -> Hsla {
    rgb(0x1f6b4c).into()
}

/// The shadow under a message.
pub(super) fn shade() -> Hsla {
    rgba(0x0b141a24).into()
}

/// Quiet text: the time and the small line of a message.
pub(super) fn soft() -> Hsla {
    rgb(0x667781).into()
}

/// The words and icons of a button under a message.
pub(super) fn button() -> Hsla {
    rgb(0x1080bb).into()
}

/// A link in a message.
pub(super) fn link() -> Hsla {
    rgb(0x0b82b4).into()
}

/// The chat behind an open sheet.
pub(super) fn dim() -> Hsla {
    rgba(0x0b141a73).into()
}

/// The green button of a sheet, and what is chosen on it.
pub(super) fn go() -> Hsla {
    rgb(0x1b8755).into()
}

/// The line between the rows of a sheet.
pub(super) fn row_line() -> Hsla {
    rgb(0xeef1f3).into()
}

/// The ring beside a choice, and the line around a field.
pub(super) fn ring() -> Hsla {
    rgb(0x8696a0).into()
}

/// The line around a field to fill in.
pub(super) fn field_line() -> Hsla {
    rgb(0xaebac1).into()
}

/// The ground of an order or a product inside a message.
pub(super) fn box_fill() -> Hsla {
    rgb(0xf0f2f5).into()
}

/// The ground behind a person's letters, and behind a group without a picture.
pub(super) fn person_fill() -> Hsla {
    rgb(0xdfe5e7).into()
}

/// The ground behind the phone of a question about calls.
pub(super) fn call_fill() -> Hsla {
    rgb(0xe7f6ee).into()
}

/// The phone of a question about calls.
pub(super) fn call_icon() -> Hsla {
    rgb(0x1f7a4d).into()
}

/// An offer that ends today or has ended.
pub(super) fn late() -> Hsla {
    rgb(0xd93025).into()
}

/// The ground where a picture, a video or a file stands.
pub(super) fn media() -> Hsla {
    rgb(0xdfe3e6).into()
}

/// The icon on that ground.
pub(super) fn media_icon() -> Hsla {
    rgb(0x7d8990).into()
}

/// The ground, the roads and the park of a small map, in a light or a dark chat.
pub(super) fn map(dark: bool) -> [Hsla; 3] {
    let colors = if dark {
        [0x27313a, 0x3a4650, 0x2f4636]
    } else {
        [0xeef0ec, 0xffffff, 0xcfe3c6]
    };
    colors.map(|color| rgb(color).into())
}

/// The pin on a small map.
pub(super) fn pin() -> Hsla {
    rgb(0xd33b2c).into()
}

/// The answer to a question about calls, before and after it is chosen.
pub(super) fn answer() -> Hsla {
    rgb(0x5c6674).into()
}

/// The ground of a message from the person who holds the phone.
pub(super) fn mine() -> Hsla {
    rgb(0xd9fdd3).into()
}

/// The line around the ways on from a business's page.
pub(super) fn way_line() -> Hsla {
    rgb(0xe2e6e9).into()
}

/// The icons in them.
pub(super) fn way() -> Hsla {
    rgb(0x00805f).into()
}

/// A business's blue tick.
pub(super) fn tick() -> Hsla {
    rgb(0x1d9bf0).into()
}

/// The dark screen of a call.
pub(super) fn call_ground() -> Hsla {
    rgb(0x0b141a).into()
}

/// The button that mutes a call.
pub(super) fn call_button() -> Hsla {
    rgb(0x26343d).into()
}

/// The chat behind the invite of a group.
pub(super) fn lighter_dim() -> Hsla {
    rgba(0x0b141a6b).into()
}

/// The short line at the top of such an invite.
pub(super) fn grip() -> Hsla {
    rgb(0xd1d7db).into()
}
