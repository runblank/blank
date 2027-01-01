//! The calls of WhatsApp. Each is answered as the person who asks: what they may not see is
//! left out, and nothing says that it is there.

use super::Method;
use crate::{
    Nothing,
    whatsapp::{
        Account, AdGreeting, AttemptOf, Audience, AudienceList, AudienceOf, BlockedOf,
        BlockedPerson, BusinessDetails, ByName, Call, CallNow, CallOf, CallStep, CallStepped,
        CallsOf, Campaign, CampaignLine, CampaignPeople, CampaignPeopleOf, CampaignsOf,
        CatalogSetup, Chat, ChatLine, ChatOf, ConnectBegin, ConnectState, ConnectUrl, CountWebsite,
        DoOf, DoneOr, FileOf, FilePart, FilePut, FileTaken, FlowAnswerLine, FlowAnswersOf,
        FlowFound, FlowLine, Group, GroupLine, GroupOf, InChat, Insights, InsightsOf, LinkLine,
        LinkPeopleOf, LinkPerson, ListOf, Listed, MessagePage, MessagesOf, NewPaymentAccount,
        NewPin, NumberFound, Offers, PaymentAccounts, PaymentLine, PersonFound, Prices, PricesOf,
        ProductLine, ReadyTemplate, Record, ReviewAsked, Signer, SignupLink, Standing,
        TemplateFound, TemplateGroup, TemplateOf, TemplatePage, TemplateResults, TemplateResultsOf,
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

/// Does one thing with a call: takes it, makes it, passes on what this computer says of its
/// sound, or ends it.
pub struct WhatsAppCallStep;

impl Method for WhatsAppCallStep {
    const NAME: &'static str = "whatsapp_call_step";
    type Params = CallStep;
    type Answer = CallStepped;
}

/// How one call stands, with what Meta says of its sound. Asked again when a notice says that
/// calls changed. Nothing when there is no such call.
pub struct WhatsAppCallNow;

impl Method for WhatsAppCallNow {
    const NAME: &'static str = "whatsapp_call_now";
    type Params = CallOf;
    type Answer = Option<CallNow>;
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

/// What the parts of the catalog at Meta are called, such as all shelves. Meta can pick products
/// for each person from one of them.
pub struct WhatsAppCatalogParts;

impl Method for WhatsAppCatalogParts {
    const NAME: &'static str = "whatsapp_catalog_parts";
    type Params = Nothing;
    type Answer = Vec<String>;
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

/// Adds a way to take payments. What it gives is a [`PaymentSignIn`](crate::whatsapp::PaymentSignIn).
pub struct WhatsAppAddPaymentAccount;

impl Method for WhatsAppAddPaymentAccount {
    const NAME: &'static str = "whatsapp_add_payment_account";
    type Params = NewPaymentAccount;
    type Answer = DoneOr;
}

/// Asks for a new address to sign in to the payment service of the account with this name.
/// What it gives is a [`PaymentSignIn`](crate::whatsapp::PaymentSignIn).
pub struct WhatsAppConnectPaymentAccount;

impl Method for WhatsAppConnectPaymentAccount {
    const NAME: &'static str = "whatsapp_connect_payment_account";
    type Params = ByName;
    type Answer = DoneOr;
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

/// The rows of the owner's lists that stand beside a chat, as the lists' settings say. None
/// when nothing says so, or the person may see none.
pub struct WhatsAppRecords;

impl Method for WhatsAppRecords {
    const NAME: &'static str = "whatsapp_records";
    type Params = ChatOf;
    type Answer = Vec<Record>;
}

/// A part of the people with a phone number in the owner's lists, each once.
pub struct WhatsAppPeople;

impl Method for WhatsAppPeople {
    const NAME: &'static str = "whatsapp_people";
    type Params = ListOf;
    type Answer = Listed<PersonFound>;
}

/// A part of the list of templates.
pub struct WhatsAppTemplates;

impl Method for WhatsAppTemplates {
    const NAME: &'static str = "whatsapp_templates";
    type Params = ListOf;
    type Answer = TemplatePage;
}

/// One template with everything that is known about it.
pub struct WhatsAppTemplate;

impl Method for WhatsAppTemplate {
    const NAME: &'static str = "whatsapp_template";
    type Params = TemplateOf;
    type Answer = Option<TemplateFound>;
}

/// What became of the messages of one template.
pub struct WhatsAppTemplateResults;

impl Method for WhatsAppTemplateResults {
    const NAME: &'static str = "whatsapp_template_results";
    type Params = TemplateResultsOf;
    type Answer = TemplateResults;
}

/// Every group of templates.
pub struct WhatsAppTemplateGroups;

impl Method for WhatsAppTemplateGroups {
    const NAME: &'static str = "whatsapp_template_groups";
    type Params = Nothing;
    type Answer = Vec<TemplateGroup>;
}

/// A part of the ready templates of Meta's library.
pub struct WhatsAppReadyTemplates;

impl Method for WhatsAppReadyTemplates {
    const NAME: &'static str = "whatsapp_ready_templates";
    type Params = ListOf;
    type Answer = Listed<ReadyTemplate>;
}

/// A part of the list of flows.
pub struct WhatsAppFlows;

impl Method for WhatsAppFlows {
    const NAME: &'static str = "whatsapp_flows";
    type Params = ListOf;
    type Answer = Listed<FlowLine>;
}

/// One flow by its name.
pub struct WhatsAppFlow;

impl Method for WhatsAppFlow {
    const NAME: &'static str = "whatsapp_flow";
    type Params = ByName;
    type Answer = Option<FlowFound>;
}

/// A part of what people filled in in one flow, the newest first.
pub struct WhatsAppFlowAnswers;

impl Method for WhatsAppFlowAnswers {
    const NAME: &'static str = "whatsapp_flow_answers";
    type Params = FlowAnswersOf;
    type Answer = Listed<FlowAnswerLine>;
}

/// A part of the list of campaigns.
pub struct WhatsAppCampaigns;

impl Method for WhatsAppCampaigns {
    const NAME: &'static str = "whatsapp_campaigns";
    type Params = CampaignsOf;
    type Answer = Listed<CampaignLine>;
}

/// One campaign by its name.
pub struct WhatsAppCampaign;

impl Method for WhatsAppCampaign {
    const NAME: &'static str = "whatsapp_campaign";
    type Params = ByName;
    type Answer = Option<Campaign>;
}

/// A part of the people a campaign did not reach for one reason.
pub struct WhatsAppCampaignPeople;

impl Method for WhatsAppCampaignPeople {
    const NAME: &'static str = "whatsapp_campaign_people";
    type Params = CampaignPeopleOf;
    type Answer = CampaignPeople;
}

/// The owner's lists that have a column with phone numbers.
pub struct WhatsAppAudienceLists;

impl Method for WhatsAppAudienceLists {
    const NAME: &'static str = "whatsapp_audience_lists";
    type Params = Nothing;
    type Answer = Vec<AudienceList>;
}

/// Who would get a campaign, who is left out and about what it costs.
pub struct WhatsAppAudience;

impl Method for WhatsAppAudience {
    const NAME: &'static str = "whatsapp_audience";
    type Params = AudienceOf;
    type Answer = Audience;
}

/// A part of the links that open a chat or a call.
pub struct WhatsAppLinks;

impl Method for WhatsAppLinks {
    const NAME: &'static str = "whatsapp_links";
    type Params = ListOf;
    type Answer = Listed<LinkLine>;
}

/// A part of the greetings for ads.
pub struct WhatsAppAdGreetings;

impl Method for WhatsAppAdGreetings {
    const NAME: &'static str = "whatsapp_ad_greetings";
    type Params = ListOf;
    type Answer = Listed<AdGreeting>;
}

/// A part of the links to sign up for offers.
pub struct WhatsAppSignupLinks;

impl Method for WhatsAppSignupLinks {
    const NAME: &'static str = "whatsapp_signup_links";
    type Params = ListOf;
    type Answer = Listed<SignupLink>;
}

/// A part of the list of groups.
pub struct WhatsAppGroups;

impl Method for WhatsAppGroups {
    const NAME: &'static str = "whatsapp_groups";
    type Params = ListOf;
    type Answer = Listed<GroupLine>;
}

/// One group by its id, with its people.
pub struct WhatsAppGroup;

impl Method for WhatsAppGroup {
    const NAME: &'static str = "whatsapp_group";
    type Params = GroupOf;
    type Answer = Option<Group>;
}

/// A part of the people who can get the link to a group. Who wrote in the last 24 hours comes
/// first.
pub struct WhatsAppLinkPeople;

impl Method for WhatsAppLinkPeople {
    const NAME: &'static str = "whatsapp_link_people";
    type Params = LinkPeopleOf;
    type Answer = Listed<LinkPerson>;
}

/// One number by its name, with everything that is set for it.
pub struct WhatsAppNumber;

impl Method for WhatsAppNumber {
    const NAME: &'static str = "whatsapp_number";
    type Params = ByName;
    type Answer = Option<NumberFound>;
}

/// A part of the people one number has blocked, the newest first.
pub struct WhatsAppBlocked;

impl Method for WhatsAppBlocked {
    const NAME: &'static str = "whatsapp_blocked";
    type Params = BlockedOf;
    type Answer = Listed<BlockedPerson>;
}

/// Gives a number another PIN at Meta. What is done says since when it stands.
pub struct WhatsAppChangePin;

impl Method for WhatsAppChangePin {
    const NAME: &'static str = "whatsapp_change_pin";
    type Params = NewPin;
    type Answer = DoneOr;
}

/// How the account at Meta stands, or nothing when no number is connected.
pub struct WhatsAppAccount;

impl Method for WhatsAppAccount {
    const NAME: &'static str = "whatsapp_account";
    type Params = Nothing;
    type Answer = Option<Account>;
}

/// What was sent, what it cost, and calls, for some time.
pub struct WhatsAppInsights;

impl Method for WhatsAppInsights {
    const NAME: &'static str = "whatsapp_insights";
    type Params = InsightsOf;
    type Answer = Insights;
}

/// How the business stands with Meta's service for offers.
pub struct WhatsAppOffers;

impl Method for WhatsAppOffers {
    const NAME: &'static str = "whatsapp_offers";
    type Params = Nothing;
    type Answer = Offers;
}

/// Asks Meta anew how the business stands with its service for offers.
pub struct WhatsAppOffersLook;

impl Method for WhatsAppOffersLook {
    const NAME: &'static str = "whatsapp_offers_look";
    type Params = Nothing;
    type Answer = Offers;
}

/// Has Meta send the agreement for a highest price to who signs it.
pub struct WhatsAppSendAgreement;

impl Method for WhatsAppSendAgreement {
    const NAME: &'static str = "whatsapp_send_agreement";
    type Params = Signer;
    type Answer = DoneOr;
}

/// Counts what people do on the website, as soon as Meta hears of it, or stops counting.
pub struct WhatsAppCountWebsite;

impl Method for WhatsAppCountWebsite {
    const NAME: &'static str = "whatsapp_count_website";
    type Params = CountWebsite;
    type Answer = Offers;
}

/// What Meta expects at different highest prices, or nothing when it does not say.
pub struct WhatsAppPrices;

impl Method for WhatsAppPrices {
    const NAME: &'static str = "whatsapp_prices";
    type Params = PricesOf;
    type Answer = Option<Prices>;
}

/// Begins connecting a number and answers where the browser should go.
pub struct WhatsAppConnectBegin;

impl Method for WhatsAppConnectBegin {
    const NAME: &'static str = "whatsapp_connect_begin";
    type Params = ConnectBegin;
    type Answer = ConnectUrl;
}

/// How a try to connect a number stands.
pub struct WhatsAppConnectState;

impl Method for WhatsAppConnectState {
    const NAME: &'static str = "whatsapp_connect_state";
    type Params = AttemptOf;
    type Answer = ConnectState;
}

/// Gives up a try to connect a number.
pub struct WhatsAppConnectCancel;

impl Method for WhatsAppConnectCancel {
    const NAME: &'static str = "whatsapp_connect_cancel";
    type Params = AttemptOf;
    type Answer = Nothing;
}

/// Takes the number with this name out of use in Blank. Its chats stay.
pub struct WhatsAppDisconnect;

impl Method for WhatsAppDisconnect {
    const NAME: &'static str = "whatsapp_disconnect";
    type Params = ByName;
    type Answer = Nothing;
}

/// Somebody looked at a chat, so its messages count as seen.
pub struct WhatsAppSeen;

impl Method for WhatsAppSeen {
    const NAME: &'static str = "whatsapp_seen";
    type Params = InChat;
    type Answer = Nothing;
}

/// Somebody goes to Meta to ask for a review, so nobody is told to do it again.
pub struct WhatsAppReviewAsked;

impl Method for WhatsAppReviewAsked {
    const NAME: &'static str = "whatsapp_review_asked";
    type Params = ReviewAsked;
    type Answer = Nothing;
}

/// Somebody types in a chat, which the customer sees for a moment.
pub struct WhatsAppTyping;

impl Method for WhatsAppTyping {
    const NAME: &'static str = "whatsapp_typing";
    type Params = InChat;
    type Answer = Nothing;
}

/// A part of a file of a message.
pub struct WhatsAppFile;

impl Method for WhatsAppFile {
    const NAME: &'static str = "whatsapp_file";
    type Params = FileOf;
    type Answer = FilePart;
}

/// Hands over a part of a file that a message or template will take.
pub struct WhatsAppFilePut;

impl Method for WhatsAppFilePut {
    const NAME: &'static str = "whatsapp_file_put";
    type Params = FilePut;
    type Answer = FileTaken;
}

/// Runs one function of WhatsApp for the person, as an agent would.
pub struct WhatsAppDo;

impl Method for WhatsAppDo {
    const NAME: &'static str = "whatsapp_do";
    type Params = DoOf;
    type Answer = DoneOr;
}

/// Says what one function would do and what stands in its way, and does nothing.
pub struct WhatsAppCheck;

impl Method for WhatsAppCheck {
    const NAME: &'static str = "whatsapp_check";
    type Params = DoOf;
    type Answer = DoneOr;
}
