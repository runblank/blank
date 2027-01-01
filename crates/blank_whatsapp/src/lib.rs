//! WhatsApp as plain data and rules: what a message or a template is, what each function takes
//! and gives, and what Meta allows. This crate knows nothing of the network, of the database
//! or of the screen, so the app and the server can both use it.

mod file;
mod flow;
mod function;
mod money;
mod parts;
mod refusal;
mod selling;

pub use file::{FileRef, Header};
pub use flow::{
    AnswerKind, Answered, Flow, FlowAnswer, FlowAnswers, FlowPart, FlowPartKind, FlowScreen,
};
pub use function::{Function, Reach, Right};
pub use money::Money;
pub use parts::{AskedFor, CallAnswer, Card, Contact, ListOption, ListSection, Location, Reaction};
pub use refusal::{Fix, Refusal, stops};
pub use selling::{
    DeliverTo, Order, OrderItem, OrderState, OrderStatus, PayButton, Payment, Product,
    ProductSection,
};
