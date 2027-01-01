//! The calls of WhatsApp. Each is answered as the person who asks: what they may not see is
//! left out, and nothing says that it is there.

use super::Method;
use crate::{
    Nothing,
    whatsapp::{
        BusinessDetails, Call, CallsOf, CatalogSetup, Chat, ChatLine, ChatOf, ListOf, Listed,
        MessagePage, MessagesOf, PaymentAccounts, PaymentLine, PersonFound, ProductLine, Standing,
        ValuesOf,
    },
};

/// The values one column of a WhatsApp list holds, for the menu of its filter.
pub struct WhatsAppValues;

impl Method for WhatsAppValues {
    const NAME: &'static str = "whatsapp_values";
    type Params = ValuesOf;
    type Answer = crate::Values;
}

/// How WhatsApp stands: the numbers, the counts on the tabs, a ringing call and what is wrong.
pub struct WhatsAppStanding;

impl Method for WhatsAppStanding {
    const NAME: &'static str = "whatsapp_standing";
    type Params = Nothing;
    type Answer = Standing;
}

/// A part of the list of calls.
pub struct WhatsAppCalls;

impl Method for WhatsAppCalls {
    const NAME: &'static str = "whatsapp_calls";
    type Params = CallsOf;
    type Answer = Listed<Call>;
}

/// A part of the products of the catalog.
pub struct WhatsAppCatalog;

impl Method for WhatsAppCatalog {
    const NAME: &'static str = "whatsapp_catalog";
    type Params = ListOf;
    type Answer = Listed<ProductLine>;
}

/// How the catalog is set up, or nothing when it is not.
pub struct WhatsAppCatalogSetup;

impl Method for WhatsAppCatalogSetup {
    const NAME: &'static str = "whatsapp_catalog_setup";
    type Params = Nothing;
    type Answer = Option<CatalogSetup>;
}

/// A part of the payments that were asked for.
pub struct WhatsAppPayments;

impl Method for WhatsAppPayments {
    const NAME: &'static str = "whatsapp_payments";
    type Params = ListOf;
    type Answer = Listed<PaymentLine>;
}

/// The ways the business takes payments.
pub struct WhatsAppPaymentAccounts;

impl Method for WhatsAppPaymentAccounts {
    const NAME: &'static str = "whatsapp_payment_accounts";
    type Params = Nothing;
    type Answer = PaymentAccounts;
}

/// What a business that sells online has to say about itself, or nothing when nobody has filled
/// it in.
pub struct WhatsAppBusinessDetails;

impl Method for WhatsAppBusinessDetails {
    const NAME: &'static str = "whatsapp_business_details";
    type Params = Nothing;
    type Answer = Option<BusinessDetails>;
}

/// A part of what was written in one chat, with its calls.
pub struct WhatsAppMessages;

impl Method for WhatsAppMessages {
    const NAME: &'static str = "whatsapp_messages";
    type Params = MessagesOf;
    type Answer = MessagePage;
}

/// A part of the list of chats, the newest first.
pub struct WhatsAppChats;

impl Method for WhatsAppChats {
    const NAME: &'static str = "whatsapp_chats";
    type Params = ListOf;
    type Answer = Listed<ChatLine>;
}

/// What stands around one chat, or nothing when there is none the person may see.
pub struct WhatsAppChat;

impl Method for WhatsAppChat {
    const NAME: &'static str = "whatsapp_chat";
    type Params = ChatOf;
    type Answer = Option<Chat>;
}

/// A part of the people with a phone number in the owner's lists, each once.
pub struct WhatsAppPeople;

impl Method for WhatsAppPeople {
    const NAME: &'static str = "whatsapp_people";
    type Params = ListOf;
    type Answer = Listed<PersonFound>;
}
