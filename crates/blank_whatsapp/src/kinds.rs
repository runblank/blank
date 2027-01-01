//! The kinds of template and of button, with the fields only they have.

use serde::{Deserialize, Serialize};

use crate::FileRef;

/// Which kind of template it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TemplateKind {
    #[default]
    Default,
    Carousel(Carousel),
    LimitedOffer(LimitedOffer),
    Booking(Booking),
    /// A login code with a button that copies it.
    CopyCode,
    /// A login code the app fills in after one tap.
    OneTap(CodeApps),
    /// A login code the app fills in by itself.
    ZeroTap(CodeApps),
    Catalog,
    OneProduct,
    SeveralProducts,
    ProductCarousel(ProductCarousel),
    CheckoutButton {
        #[serde(default)]
        quick_replies: Vec<String>,
    },
    OrderDetails,
    OrderStatus,
}

/// Cards to slide through. Every card has the same parts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carousel {
    /// The cards have videos, not pictures.
    #[serde(default)]
    pub video: bool,
    /// The cards have a text.
    pub has_text: bool,
    /// The first and the second button of every card: a reply, a website or a phone number.
    pub buttons: [Option<ButtonKind>; 2],
    pub cards: Vec<CarouselCard>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CarouselCard {
    pub file: Option<FileRef>,
    pub text: String,
    /// The words on the two buttons, and the address or phone number behind each.
    pub labels: [String; 2],
    pub values: [String; 2],
}

/// An offer with a code that ends.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LimitedOffer {
    pub offer: String,
    pub shows_end: bool,
    /// A sample of the code.
    pub code: String,
    pub label: String,
    pub address: String,
    pub dynamic: bool,
    pub sample: String,
}

/// A visit or an appointment with its details behind a button.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Booking {
    /// The address to join or book.
    pub join: String,
    /// The address to change or cancel.
    pub change: String,
    pub notes: String,
}

/// The Android apps that take a login code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeApps {
    pub apps: Vec<CodeApp>,
    /// The words on the button that fills the code in.
    pub label: String,
    /// The business accepted Meta's terms for codes that are filled in without a tap.
    pub accepted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeApp {
    pub package: String,
    pub hash: String,
}

/// Cards with products. Without a label the button opens the product in WhatsApp.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProductCarousel {
    pub website: bool,
    pub label: String,
    pub address: String,
    pub dynamic: bool,
}

/// The buttons a template can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ButtonKind {
    #[serde(rename = "reply")]
    Reply,
    #[serde(rename = "stop promotions")]
    StopPromotions,
    #[serde(rename = "open website")]
    Website,
    #[serde(rename = "call us on WhatsApp")]
    WhatsAppCall,
    #[serde(rename = "call phone number")]
    PhoneNumber,
    #[serde(rename = "open flow")]
    Flow,
    /// Asks whether the business may call.
    #[serde(rename = "may we call you")]
    CallPermission,
    #[serde(rename = "copy code")]
    CopyCode,
    #[serde(rename = "share contact")]
    ShareContact,
}
