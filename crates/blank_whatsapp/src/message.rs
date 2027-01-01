//! What one message holds: what a person wrote, sent or tapped, on either side.

use serde::{Deserialize, Serialize};

use crate::{
    AskedFor, CallAnswer, Card, Contact, FileRef, FlowAnswers, GroupNews, Header, ListSection,
    Location, Order, OrderStatus, Payment, Product, ProductSection, SentTemplate, SystemNews,
};

/// What one message holds. It is kept as it stands here, drawn by the chat and by the phone,
/// and sent by the server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Content {
    Text {
        text: String,
    },
    Photo {
        file: FileRef,
        #[serde(default)]
        text: String,
    },
    Video {
        file: FileRef,
        #[serde(default)]
        text: String,
    },
    Document {
        file: FileRef,
        #[serde(default)]
        text: String,
    },
    Sticker {
        file: FileRef,
    },
    /// A voice message and how long it lasts.
    Voice {
        file: FileRef,
        seconds: u32,
    },
    /// Up to three answers to tap.
    Buttons {
        #[serde(default)]
        header: Header,
        text: String,
        #[serde(default)]
        footer: String,
        buttons: Vec<String>,
    },
    /// Options behind one button.
    List {
        #[serde(default)]
        header: String,
        text: String,
        #[serde(default)]
        footer: String,
        button: String,
        sections: Vec<ListSection>,
    },
    /// A button that opens a page.
    Link {
        #[serde(default)]
        header: Header,
        text: String,
        #[serde(default)]
        footer: String,
        label: String,
        address: String,
    },
    /// A button that calls the business on WhatsApp, and how many minutes it works.
    CallButton {
        text: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minutes: Option<u32>,
    },
    /// Cards to slide through, each with a picture and the same kind of buttons.
    Cards {
        text: String,
        cards: Vec<Card>,
    },
    Location(Location),
    Contact(Contact),
    /// A button that lets somebody send one thing with a tap.
    AskFor {
        text: String,
        what: AskedFor,
    },
    /// The address somebody filled in, line by line: what it is and what they wrote.
    Address {
        lines: Vec<(String, String)>,
    },
    /// A button that opens a form inside WhatsApp.
    Flow {
        text: String,
        label: String,
        /// The flow's name.
        flow: String,
    },
    /// One product of the catalog.
    Product {
        product: Product,
        #[serde(default)]
        text: String,
        #[serde(default)]
        footer: String,
    },
    /// Several products in sections.
    Products {
        header: String,
        text: String,
        #[serde(default)]
        footer: String,
        sections: Vec<ProductSection>,
    },
    /// Cards to slide through, each with a product.
    ProductCards {
        text: String,
        products: Vec<Product>,
    },
    /// The whole catalog, shown with the picture of one product.
    Catalog {
        text: String,
        #[serde(default)]
        footer: String,
        product: Option<Product>,
        /// How many products the catalog had.
        products: u32,
    },
    /// What a customer ordered from the catalog.
    Order(Order),
    /// An order the customer can pay in the chat.
    Payment(Box<Payment>),
    /// How far an order is.
    OrderStatus(OrderStatus),
    /// A template as it was sent, with the values in it.
    Template(Box<SentTemplate>),
    /// A tapped button, or a choice from a list with the line under it.
    Answer {
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        note: String,
        /// The message whose button it was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    /// What a customer filled in in a flow.
    FlowAnswer(FlowAnswers),
    /// The question whether the business may call, and how it was answered.
    CallPermission {
        #[serde(default)]
        text: String,
        answer: CallAnswer,
    },
    /// The link that lets somebody join a group.
    GroupLink {
        text: String,
        /// The group's name.
        group: String,
        link: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        photo: Option<FileRef>,
        /// People have to be let in.
        #[serde(default)]
        approved: bool,
        /// The group's id here. Empty when the link came from elsewhere.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        id: String,
    },
    /// A line in a group about the group itself.
    GroupNews(GroupNews),
    /// A line in a chat about the chat itself.
    System(SystemNews),
    /// The customer took the message back.
    Deleted,
    /// Something Meta doesn't pass on.
    Unsupported,
}
