//! WhatsApp: what its screens ask the server for, and what the server answers.
//!
//! Times are whole seconds since 1970 in UTC. A list is answered in parts, with the true
//! count of all its rows. Types that carry names, numbers or words of messages have no
//! `Debug`, so that none of them is printed by accident.

mod account;
mod audience;
mod calls;
mod campaigns;
mod chats;
mod connecting;
mod doing;
mod files;
mod flows;
mod groups;
mod insights;
mod links;
mod messages;
mod news;
mod numbers;
mod offers;
mod page;
mod selling;
mod standing;
mod templates;

pub use account::{Account, AccountNumber, Paying};
pub use audience::{Audience, AudienceList, AudienceOf, AudiencePerson, LeftOut, LeftOutWhy};
pub use calls::{Call, CallKind, CallNow, CallOf, CallState, CallStep, CallStepped, CallsOf, Said};
pub use campaigns::{
    Campaign, CampaignLine, CampaignPeople, CampaignPeopleOf, CampaignPerson, CampaignState,
    CampaignTab, CampaignsOf, LooksFor, MetaChooses, OnWebsite,
};
pub use chats::{
    Chat, ChatLine, ChatOf, FromAd, LastLine, MayCall, PersonFound, Pinned, Record, RecordValue,
};
pub use connecting::{AttemptOf, ConnectBegin, ConnectState, ConnectUrl, InChat, ReviewAsked};
pub use doing::{DoOf, DoneOr};
pub use files::{FileOf, FilePart, FilePut, FileTaken, MOST_PART_BYTES};
pub use flows::{FlowAnswerLine, FlowAnswersOf, FlowFound, FlowLine, FlowState, SavedRow};
pub use groups::{Group, GroupLine, GroupOf, GroupState, LinkPeopleOf, LinkPerson, Member};
pub use insights::{Charged, Figures, FiguresOf, FreeReplies, Insights, InsightsOf, Stretch};
pub use links::{AdGreeting, LinkLine, Opens, SignupLink};
pub use messages::{
    Line, Message, MessagePage, MessageState, MessagesOf, PaidAgain, PaymentNow, Place, Quoted,
    Reason, RefundNow, RefundState, WebPage, WhyNot,
};
pub use news::{Part, WhatsAppNews};
pub use numbers::{
    BlockedOf, BlockedPerson, BlueTick, BlueTickAnswer, ButtonFor, CallSettings, Command, Greeting,
    Hours, KeptIn, NewChat, NewPin, NumberFound, PhoneSystem, Profile, Recording, SpecialDay,
    Usernames, Voicemail,
};
pub use offers::{Agreement, CountWebsite, Estimate, Offers, Prices, PricesOf, Signer};
pub use page::{ByName, ListName, ListOf, Listed, MOST_ROWS, ValuesOf};
pub use selling::{
    BusinessDetails, CatalogFrom, CatalogNumber, CatalogSetup, NewPaymentAccount, PaymentAccount,
    PaymentAccounts, PaymentLine, PaymentSignIn, PaymentState, ProductColumns, ProductLine,
    ProductState, Reachable,
};
pub use standing::{Counts, Number, NumberState, Problem, Ringing, Standing};
pub use templates::{
    Compared, EditLock, Moves, Quality, ReadyTemplate, TemplateDay, TemplateFound, TemplateGroup,
    TemplateLine, TemplateOf, TemplatePage, TemplateResults, TemplateResultsOf, TemplateState,
};
