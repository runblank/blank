//! The Lucide icons Blank draws, each under its Lucide name.
//!
//! The SVG files are Lucide's own, copied unchanged from `lucide-static` 1.96.0. GPUI draws
//! an SVG as a monochrome shape in the colour of the text around it.

/// One icon from the home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    /// The icon's Lucide name.
    pub name: &'static str,
    /// The icon's SVG file.
    pub svg: &'static [u8],
}

/// An arrow pointing down.
pub const ARROW_DOWN: &[u8] = include_bytes!("../assets/icons/arrow-down.svg");
/// An arrow pointing left.
pub const ARROW_LEFT: &[u8] = include_bytes!("../assets/icons/arrow-left.svg");
/// An arrow pointing up.
pub const ARROW_UP: &[u8] = include_bytes!("../assets/icons/arrow-up.svg");
/// An arrow up beside an arrow down.
pub const ARROW_UP_DOWN: &[u8] = include_bytes!("../assets/icons/arrow-up-down.svg");
/// A circle with a line across.
pub const BAN: &[u8] = include_bytes!("../assets/icons/ban.svg");
/// A bell.
pub const BELL: &[u8] = include_bytes!("../assets/icons/bell.svg");
/// A bell with a line across.
pub const BELL_OFF: &[u8] = include_bytes!("../assets/icons/bell-off.svg");
/// Makes words bold.
pub const BOLD: &[u8] = include_bytes!("../assets/icons/bold.svg");
/// A calendar page.
pub const CALENDAR: &[u8] = include_bytes!("../assets/icons/calendar.svg");
/// A camera.
pub const CAMERA: &[u8] = include_bytes!("../assets/icons/camera.svg");
/// A timeline's bars.
pub const CHART_GANTT: &[u8] = include_bytes!("../assets/icons/chart-gantt.svg");
/// A tick.
pub const CHECK: &[u8] = include_bytes!("../assets/icons/check.svg");
/// Two ticks.
pub const CHECK_CHECK: &[u8] = include_bytes!("../assets/icons/check-check.svg");
/// A chevron pointing down.
pub const CHEVRON_DOWN: &[u8] = include_bytes!("../assets/icons/chevron-down.svg");
/// A chevron pointing left.
pub const CHEVRON_LEFT: &[u8] = include_bytes!("../assets/icons/chevron-left.svg");
/// A chevron pointing right.
pub const CHEVRON_RIGHT: &[u8] = include_bytes!("../assets/icons/chevron-right.svg");
/// A chevron pointing up.
pub const CHEVRON_UP: &[u8] = include_bytes!("../assets/icons/chevron-up.svg");
/// An exclamation mark in a circle.
pub const CIRCLE_ALERT: &[u8] = include_bytes!("../assets/icons/circle-alert.svg");
/// A dashed ring.
pub const CIRCLE_DASHED: &[u8] = include_bytes!("../assets/icons/circle-dashed.svg");
/// A ring with a cross in it.
pub const CIRCLE_X: &[u8] = include_bytes!("../assets/icons/circle-x.svg");
/// A clock.
pub const CLOCK: &[u8] = include_bytes!("../assets/icons/clock.svg");
/// Shows words as code.
pub const CODE: &[u8] = include_bytes!("../assets/icons/code.svg");
/// A person on a card.
pub const CONTACT_ROUND: &[u8] = include_bytes!("../assets/icons/contact-round.svg");
/// Two sheets, one over the other.
pub const COPY: &[u8] = include_bytes!("../assets/icons/copy.svg");
/// An arrow down into a tray.
pub const DOWNLOAD: &[u8] = include_bytes!("../assets/icons/download.svg");
/// Three dots in a row.
pub const ELLIPSIS: &[u8] = include_bytes!("../assets/icons/ellipsis.svg");
/// Three dots in a column.
pub const ELLIPSIS_VERTICAL: &[u8] = include_bytes!("../assets/icons/ellipsis-vertical.svg");
/// An arrow leaving a box.
pub const EXTERNAL_LINK: &[u8] = include_bytes!("../assets/icons/external-link.svg");
/// An eye.
pub const EYE: &[u8] = include_bytes!("../assets/icons/eye.svg");
/// A page with lines of text.
pub const FILE_TEXT: &[u8] = include_bytes!("../assets/icons/file-text.svg");
/// An arrow pointing right.
pub const FORWARD: &[u8] = include_bytes!("../assets/icons/forward.svg");
/// Cards side by side.
pub const GALLERY_HORIZONTAL: &[u8] = include_bytes!("../assets/icons/gallery-horizontal.svg");
/// The website of a business.
pub const GLOBE: &[u8] = include_bytes!("../assets/icons/globe.svg");
/// Two rows of dots, to hold something by while it is moved.
pub const GRIP_VERTICAL: &[u8] = include_bytes!("../assets/icons/grip-vertical.svg");
/// A number sign.
pub const HASH: &[u8] = include_bytes!("../assets/icons/hash.svg");
/// A house.
pub const HOUSE: &[u8] = include_bytes!("../assets/icons/house.svg");
/// A picture.
pub const IMAGE: &[u8] = include_bytes!("../assets/icons/image.svg");
/// The sign of the rupee.
pub const INDIAN_RUPEE: &[u8] = include_bytes!("../assets/icons/indian-rupee.svg");
/// Makes words italic.
pub const ITALIC: &[u8] = include_bytes!("../assets/icons/italic.svg");
/// A board's columns.
pub const KANBAN: &[u8] = include_bytes!("../assets/icons/kanban.svg");
/// A key with a round head.
pub const KEY_ROUND: &[u8] = include_bytes!("../assets/icons/key-round.svg");
/// A list with pictures.
pub const LAYOUT_LIST: &[u8] = include_bytes!("../assets/icons/layout-list.svg");
/// A bulleted list.
pub const LIST: &[u8] = include_bytes!("../assets/icons/list.svg");
/// A list with ticks.
pub const LIST_CHECKS: &[u8] = include_bytes!("../assets/icons/list-checks.svg");
/// A ring with a gap, for something working.
pub const LOADER_CIRCLE: &[u8] = include_bytes!("../assets/icons/loader-circle.svg");
/// An envelope.
pub const MAIL: &[u8] = include_bytes!("../assets/icons/mail.svg");
/// A pin on a map.
pub const MAP_PIN: &[u8] = include_bytes!("../assets/icons/map-pin.svg");
/// A megaphone.
pub const MEGAPHONE: &[u8] = include_bytes!("../assets/icons/megaphone.svg");
/// A speech bubble.
pub const MESSAGE_CIRCLE: &[u8] = include_bytes!("../assets/icons/message-circle.svg");
/// A microphone.
pub const MIC: &[u8] = include_bytes!("../assets/icons/mic.svg");
/// A microphone with a line through it.
pub const MIC_OFF: &[u8] = include_bytes!("../assets/icons/mic-off.svg");
/// A minus.
pub const MINUS: &[u8] = include_bytes!("../assets/icons/minus.svg");
/// A pointer that clicks.
pub const MOUSE_POINTER_CLICK: &[u8] = include_bytes!("../assets/icons/mouse-pointer-click.svg");
/// An arrow that shows the way.
pub const NAVIGATION: &[u8] = include_bytes!("../assets/icons/navigation.svg");
/// A parcel.
pub const PACKAGE: &[u8] = include_bytes!("../assets/icons/package.svg");
/// A window with a part at its left side.
pub const PANEL_LEFT: &[u8] = include_bytes!("../assets/icons/panel-left.svg");
/// A paperclip.
pub const PAPERCLIP: &[u8] = include_bytes!("../assets/icons/paperclip.svg");
/// Two pause bars.
pub const PAUSE: &[u8] = include_bytes!("../assets/icons/pause.svg");
/// A telephone.
pub const PHONE: &[u8] = include_bytes!("../assets/icons/phone.svg");
/// A phone with an arrow coming in.
pub const PHONE_INCOMING: &[u8] = include_bytes!("../assets/icons/phone-incoming.svg");
/// A phone with a cross.
pub const PHONE_MISSED: &[u8] = include_bytes!("../assets/icons/phone-missed.svg");
/// A telephone put down.
pub const PHONE_OFF: &[u8] = include_bytes!("../assets/icons/phone-off.svg");
/// A phone with an arrow going out.
pub const PHONE_OUTGOING: &[u8] = include_bytes!("../assets/icons/phone-outgoing.svg");
/// A pin that holds something in its place.
pub const PIN: &[u8] = include_bytes!("../assets/icons/pin.svg");
/// A play triangle.
pub const PLAY: &[u8] = include_bytes!("../assets/icons/play.svg");
/// A plus.
pub const PLUS: &[u8] = include_bytes!("../assets/icons/plus.svg");
/// An arrow turning back to reply.
pub const REPLY: &[u8] = include_bytes!("../assets/icons/reply.svg");
/// Two arrows turning back to reply to all.
pub const REPLY_ALL: &[u8] = include_bytes!("../assets/icons/reply-all.svg");
/// A magnifying glass.
pub const SEARCH: &[u8] = include_bytes!("../assets/icons/search.svg");
/// A gear.
pub const SETTINGS: &[u8] = include_bytes!("../assets/icons/settings.svg");
/// A shield with a tick.
pub const SHIELD_CHECK: &[u8] = include_bytes!("../assets/icons/shield-check.svg");
/// A smiling face.
pub const SMILE: &[u8] = include_bytes!("../assets/icons/smile.svg");
/// A square.
pub const SQUARE: &[u8] = include_bytes!("../assets/icons/square.svg");
/// A square with a pen, for writing.
pub const SQUARE_PEN: &[u8] = include_bytes!("../assets/icons/square-pen.svg");
/// A sticker.
pub const STICKER: &[u8] = include_bytes!("../assets/icons/sticker.svg");
/// A shop, or the kind of business somebody has.
pub const STORE: &[u8] = include_bytes!("../assets/icons/store.svg");
/// Crosses words out.
pub const STRIKETHROUGH: &[u8] = include_bytes!("../assets/icons/strikethrough.svg");
/// The sun.
pub const SUN: &[u8] = include_bytes!("../assets/icons/sun.svg");
/// A price tag.
pub const TAG: &[u8] = include_bytes!("../assets/icons/tag.svg");
/// A trash can.
pub const TRASH_2: &[u8] = include_bytes!("../assets/icons/trash-2.svg");
/// Two people.
pub const USERS: &[u8] = include_bytes!("../assets/icons/users.svg");
/// A video camera.
pub const VIDEO: &[u8] = include_bytes!("../assets/icons/video.svg");
/// The two reels of a tape.
pub const VOICEMAIL: &[u8] = include_bytes!("../assets/icons/voicemail.svg");
/// A cross.
pub const X: &[u8] = include_bytes!("../assets/icons/x.svg");

/// Every icon in the home, in Lucide name order.
pub const ALL: &[Icon] = &[
    Icon {
        name: "arrow-down",
        svg: ARROW_DOWN,
    },
    Icon {
        name: "arrow-left",
        svg: ARROW_LEFT,
    },
    Icon {
        name: "arrow-up",
        svg: ARROW_UP,
    },
    Icon {
        name: "arrow-up-down",
        svg: ARROW_UP_DOWN,
    },
    Icon {
        name: "ban",
        svg: BAN,
    },
    Icon {
        name: "bell",
        svg: BELL,
    },
    Icon {
        name: "bell-off",
        svg: BELL_OFF,
    },
    Icon {
        name: "bold",
        svg: BOLD,
    },
    Icon {
        name: "calendar",
        svg: CALENDAR,
    },
    Icon {
        name: "camera",
        svg: CAMERA,
    },
    Icon {
        name: "chart-gantt",
        svg: CHART_GANTT,
    },
    Icon {
        name: "check",
        svg: CHECK,
    },
    Icon {
        name: "check-check",
        svg: CHECK_CHECK,
    },
    Icon {
        name: "chevron-down",
        svg: CHEVRON_DOWN,
    },
    Icon {
        name: "chevron-left",
        svg: CHEVRON_LEFT,
    },
    Icon {
        name: "chevron-right",
        svg: CHEVRON_RIGHT,
    },
    Icon {
        name: "chevron-up",
        svg: CHEVRON_UP,
    },
    Icon {
        name: "circle-alert",
        svg: CIRCLE_ALERT,
    },
    Icon {
        name: "circle-dashed",
        svg: CIRCLE_DASHED,
    },
    Icon {
        name: "circle-x",
        svg: CIRCLE_X,
    },
    Icon {
        name: "clock",
        svg: CLOCK,
    },
    Icon {
        name: "code",
        svg: CODE,
    },
    Icon {
        name: "contact-round",
        svg: CONTACT_ROUND,
    },
    Icon {
        name: "copy",
        svg: COPY,
    },
    Icon {
        name: "download",
        svg: DOWNLOAD,
    },
    Icon {
        name: "ellipsis",
        svg: ELLIPSIS,
    },
    Icon {
        name: "ellipsis-vertical",
        svg: ELLIPSIS_VERTICAL,
    },
    Icon {
        name: "external-link",
        svg: EXTERNAL_LINK,
    },
    Icon {
        name: "eye",
        svg: EYE,
    },
    Icon {
        name: "file-text",
        svg: FILE_TEXT,
    },
    Icon {
        name: "forward",
        svg: FORWARD,
    },
    Icon {
        name: "gallery-horizontal",
        svg: GALLERY_HORIZONTAL,
    },
    Icon {
        name: "globe",
        svg: GLOBE,
    },
    Icon {
        name: "grip-vertical",
        svg: GRIP_VERTICAL,
    },
    Icon {
        name: "hash",
        svg: HASH,
    },
    Icon {
        name: "house",
        svg: HOUSE,
    },
    Icon {
        name: "image",
        svg: IMAGE,
    },
    Icon {
        name: "indian-rupee",
        svg: INDIAN_RUPEE,
    },
    Icon {
        name: "italic",
        svg: ITALIC,
    },
    Icon {
        name: "kanban",
        svg: KANBAN,
    },
    Icon {
        name: "key-round",
        svg: KEY_ROUND,
    },
    Icon {
        name: "layout-list",
        svg: LAYOUT_LIST,
    },
    Icon {
        name: "list",
        svg: LIST,
    },
    Icon {
        name: "list-checks",
        svg: LIST_CHECKS,
    },
    Icon {
        name: "loader-circle",
        svg: LOADER_CIRCLE,
    },
    Icon {
        name: "mail",
        svg: MAIL,
    },
    Icon {
        name: "map-pin",
        svg: MAP_PIN,
    },
    Icon {
        name: "megaphone",
        svg: MEGAPHONE,
    },
    Icon {
        name: "message-circle",
        svg: MESSAGE_CIRCLE,
    },
    Icon {
        name: "mic",
        svg: MIC,
    },
    Icon {
        name: "mic-off",
        svg: MIC_OFF,
    },
    Icon {
        name: "minus",
        svg: MINUS,
    },
    Icon {
        name: "mouse-pointer-click",
        svg: MOUSE_POINTER_CLICK,
    },
    Icon {
        name: "navigation",
        svg: NAVIGATION,
    },
    Icon {
        name: "package",
        svg: PACKAGE,
    },
    Icon {
        name: "panel-left",
        svg: PANEL_LEFT,
    },
    Icon {
        name: "paperclip",
        svg: PAPERCLIP,
    },
    Icon {
        name: "pause",
        svg: PAUSE,
    },
    Icon {
        name: "phone",
        svg: PHONE,
    },
    Icon {
        name: "phone-incoming",
        svg: PHONE_INCOMING,
    },
    Icon {
        name: "phone-missed",
        svg: PHONE_MISSED,
    },
    Icon {
        name: "phone-off",
        svg: PHONE_OFF,
    },
    Icon {
        name: "phone-outgoing",
        svg: PHONE_OUTGOING,
    },
    Icon {
        name: "pin",
        svg: PIN,
    },
    Icon {
        name: "play",
        svg: PLAY,
    },
    Icon {
        name: "plus",
        svg: PLUS,
    },
    Icon {
        name: "reply",
        svg: REPLY,
    },
    Icon {
        name: "reply-all",
        svg: REPLY_ALL,
    },
    Icon {
        name: "search",
        svg: SEARCH,
    },
    Icon {
        name: "settings",
        svg: SETTINGS,
    },
    Icon {
        name: "shield-check",
        svg: SHIELD_CHECK,
    },
    Icon {
        name: "smile",
        svg: SMILE,
    },
    Icon {
        name: "square",
        svg: SQUARE,
    },
    Icon {
        name: "square-pen",
        svg: SQUARE_PEN,
    },
    Icon {
        name: "sticker",
        svg: STICKER,
    },
    Icon {
        name: "store",
        svg: STORE,
    },
    Icon {
        name: "strikethrough",
        svg: STRIKETHROUGH,
    },
    Icon {
        name: "sun",
        svg: SUN,
    },
    Icon {
        name: "tag",
        svg: TAG,
    },
    Icon {
        name: "trash-2",
        svg: TRASH_2,
    },
    Icon {
        name: "users",
        svg: USERS,
    },
    Icon {
        name: "video",
        svg: VIDEO,
    },
    Icon {
        name: "voicemail",
        svg: VOICEMAIL,
    },
    Icon { name: "x", svg: X },
];
