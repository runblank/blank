//! WhatsApp as plain data and rules: what a message or a template is, what each function takes
//! and gives, and what Meta allows. This crate knows nothing of the network, of the database
//! or of the screen, so the app and the server can both use it.

mod account;
mod at_meta;
pub mod catalog;
mod clock;
mod content;
mod countries;
pub mod events;
pub mod failures;
mod file;
mod filled;
mod flow;
mod flows;
mod function;
mod functions;
mod kinds;
mod language;
mod message;
mod money;
mod news;
mod offers;
mod parts;
mod payments;
mod prices;
mod profile;
mod qr;
mod refusal;
pub mod refusals;
pub mod rules;
mod said;
mod selling;
mod send;
mod sent;
mod shape;
mod storage;
mod template;
mod templates;

pub use account::{
    ACCOUNT_FIELDS, AccountNews, AccountSaid, Held, Stop, Stopped, WhyLeft, WithoutTemplate, digits,
};
pub use at_meta::{
    AccountAtMeta, MoreOfNumber, NumberAtMeta, PeopleADay, Quality, TickAtMeta, just_connected,
};
pub use clock::Clock;
pub use countries::{countries, country_code, country_name, country_of_phone};
pub use file::{FileRef, Header};
pub use filled::Found;
pub use flow::{
    AnswerKind, Answered, Flow, FlowAnswer, FlowAnswers, FlowPart, FlowPartKind, FlowScreen,
};
pub use flows::{
    Asked, FLOW_FIELD, FlowAtMeta, FlowInside, FlowNews, FlowSaid, FlowStands, NO_NAME,
    flow_mistakes, in_words,
};
pub use function::{Function, Reach, Right};
pub use functions::*;
pub use kinds::{
    Booking, ButtonKind, Carousel, CarouselCard, CodeApp, CodeApps, LimitedOffer, ProductCarousel,
    TemplateKind,
};
pub use language::{LANGUAGES, language_called, language_code};
pub use message::Content;
pub use money::{Money, decimals};
pub use news::{GroupNews, SystemNews};
pub use offers::{
    Chooses, ChosenHas, ChosenStands, ChosenTemplate, OthersReach, PRICE_COUNTRIES, Turns,
    WebsiteDay, price_country,
};
pub use parts::{AskedFor, CallAnswer, Card, Contact, ListOption, ListSection, Location, Reaction};
pub use payments::{
    AccountStands, BY_UPI, PAYMENT_FIELD, PAYMENT_TERMS, PaymentAccountAtMeta, PaymentAccountNews,
    PaymentAtMeta, PaymentTold, RefundAtMeta, TriedToPay, Went, is_payment_company,
    payment_companies, payment_company, payment_terms_at,
};
pub use prices::{Charge, list_price};
pub use profile::{ProfileAtMeta, business_categories};
pub use qr::QrCode;
pub use refusal::{Fix, Refusal, stops};
pub use said::{CALL_LANGUAGES, GREETINGS, before_recording, call_language, greeting};
pub use selling::{
    DeliverTo, Order, OrderItem, OrderState, OrderStatus, PayButton, Payment, Product,
    ProductSection, SavedRow,
};
pub use send::MetaIds;
pub use sent::{SentBooking, SentButton, SentCard, SentSpecial, SentTemplate};
pub use shape::{Field, Shape};
pub use storage::{META_DECIDES, ONE_HOUR, STORAGE_COUNTRIES, storage_country};
pub use template::{
    Category, CodeText, HighestPrice, OfferChanges, Template, TemplateButton, VariableKind,
};
pub use templates::{
    ARCHIVED_FOR, COMPARED_DAYS, ComparedAtMeta, FEWEST_COMPARED, MOST_EDITS, NAME_TAKEN_FOR,
    OFFER_FIELD, ReadyAtMeta, SampleFile, TAKES_GROUP, TEMPLATE_FIELDS, TemplateAtMeta,
    TemplateDayAtMeta, TemplateIds, TemplateNews, TemplateSaid, TemplateStands, TemplateState,
    best_ready, editable_again, group_link_text, read_as_offer,
};
