//! WhatsApp on the server: what its screens ask for, the functions a button and an agent
//! run, and the line to Meta. Every call is answered as the person who asks.

use std::{
    net::SocketAddr,
    path::Path,
    pin::Pin,
    sync::{Arc, OnceLock},
};

use blank_db::Database;
use blank_protocol::{
    Failure, Method, Nothing, Notice, call, code,
    whatsapp::{DoOf, DoneOr, ListName, Part},
};
use serde_json::Value;
use tokio::sync::Notify;

use crate::{
    person::Person,
    shared::{Caller, Shared},
};

mod account;
mod account_news;
mod ask_person;
pub(crate) mod calls;
pub(crate) mod campaigns;
pub(crate) mod catalog;
mod connect;
mod current;
mod door;
pub(crate) mod events;
pub(crate) mod fetch;
mod figures;
mod files;
mod flows;
mod functions;
mod groups;
mod key;
pub(crate) mod library;
mod links;
mod look;
mod mark;
mod may;
mod meta;
mod news;
mod offers;
pub(crate) mod outbox;
mod pages;
mod parts;
pub(crate) mod payments;
mod photo;
mod prices;
mod profile;
mod reading;
mod save_number;
pub(crate) mod send;
mod service;
mod set_up;
#[allow(dead_code)]
mod templates;
mod uploads;
mod voice;

use functions::{By, Step, Work};
use reading::{chats, numbers, selling, standing};

/// What the server keeps for WhatsApp while it runs.
pub(crate) struct WhatsApp {
    meta: meta::Line,
    news: news::News,
    /// The online service of a machine on Cloud.
    service: OnceLock<service::Service>,
    /// The port and the secret path on which Meta reaches this machine.
    door: OnceLock<(u16, String)>,
    /// Something came in by the door, and files that have to be fetched with it.
    came: Notify,
    files: Notify,
    tries: connect::Tries,
    heard: account_news::Heard,
    missed: current::Missed,
    paying: account::paying::Watching,
    looked: account::look::Looked,
    copying: templates::copy::Copying,
    library: templates::library::Library,
    counting: templates::figures::Counting,
    figures: figures::Copying,
    greetings: links::greetings::Looked,
    /// When the flows were last read from Meta.
    flows: flows::copy::Looked,
    offers: offers::Looked,
    /// Only one account is set up, looked at or changed at a time.
    alone: tokio::sync::Mutex<()>,
    /// While a row on Today is written or carried out, nobody changes what it is about.
    decided: tokio::sync::RwLock<()>,
    /// Only one group of templates is changed at a time.
    grouping: tokio::sync::Mutex<()>,
    outbox: outbox::Outbox,
    campaigns: campaigns::going::Going,
    /// The campaigns where Meta chooses.
    at_meta: campaigns::chosen_by_meta::look::Looking,
    handing: campaigns::chosen_by_meta::Handing,
    uploads: uploads::Uploads,
    sent: send::Sent,
    syncing: send::Syncing,
    typing: send::Typing,
    pages: pages::Pages,
    calls: calls::Calls,
    payments: payments::look::Looking,
    payment_accounts: payments::accounts::Accounts,
    pub(crate) catalog: catalog::keeping::Keeping,
}

impl WhatsApp {
    pub(crate) fn new() -> WhatsApp {
        WhatsApp {
            meta: meta::Line::new(),
            news: news::News::default(),
            service: OnceLock::new(),
            door: OnceLock::new(),
            came: Notify::new(),
            files: Notify::new(),
            tries: connect::Tries::default(),
            heard: account_news::Heard::default(),
            missed: current::Missed::new(),
            paying: account::paying::Watching::default(),
            looked: account::look::Looked::default(),
            copying: templates::copy::Copying::default(),
            library: templates::library::Library::default(),
            counting: templates::figures::Counting::default(),
            figures: figures::Copying::default(),
            greetings: links::greetings::Looked::default(),
            flows: flows::copy::Looked::default(),
            offers: offers::Looked::default(),
            alone: tokio::sync::Mutex::default(),
            decided: tokio::sync::RwLock::default(),
            grouping: tokio::sync::Mutex::default(),
            outbox: outbox::Outbox::default(),
            campaigns: campaigns::going::Going::default(),
            at_meta: campaigns::chosen_by_meta::look::Looking::default(),
            handing: campaigns::chosen_by_meta::Handing::default(),
            uploads: uploads::Uploads::default(),
            sent: send::Sent::default(),
            syncing: send::Syncing::default(),
            typing: send::Typing::default(),
            pages: pages::Pages::default(),
            calls: calls::Calls::default(),
            payments: payments::look::Looking::default(),
            payment_accounts: payments::accounts::Accounts::default(),
            catalog: catalog::keeping::Keeping::default(),
        }
    }
}

/// Begins what goes on by itself on a machine that has a service. Meta reaches it on the port
/// after the one the machine listens on.
pub(crate) fn start(
    shared: &Arc<Shared>,
    service: crate::machine::Service,
    folder: &Path,
    listen: SocketAddr,
) {
    door::open(shared, folder, listen);
    current::start(shared, service);
}

/// Whether `method` is one of WhatsApp's calls.
pub(crate) fn is_call(method: &str) -> bool {
    method.starts_with("whatsapp_")
}

/// Whether `method` changes something, so that it has to wait while the business moves.
pub(crate) fn changes(method: &str) -> bool {
    [
        call::WhatsAppDo::NAME,
        call::WhatsAppCallStep::NAME,
        call::WhatsAppSeen::NAME,
        call::WhatsAppReviewAsked::NAME,
        call::WhatsAppFilePut::NAME,
        call::WhatsAppConnectBegin::NAME,
        call::WhatsAppDisconnect::NAME,
        call::WhatsAppChangePin::NAME,
        call::WhatsAppSendAgreement::NAME,
        call::WhatsAppCountWebsite::NAME,
        call::WhatsAppAddPaymentAccount::NAME,
        call::WhatsAppConnectPaymentAccount::NAME,
    ]
    .contains(&method)
}

/// Answers one of WhatsApp's calls.
pub(crate) async fn answer(
    shared: &Arc<Shared>,
    caller: Caller,
    method: &str,
    params: Value,
) -> Result<Value, Failure> {
    let person = caller.person.as_ref();
    let Some((person, db)) = person.and_then(|person| Some((person, person.database()?))) else {
        return Err(Failure::new(
            code::NOT_OPEN,
            "The workspace is not open.".to_string(),
        ));
    };
    let db = &db;
    match method {
        call::WhatsAppDo::NAME => {
            reply::<call::WhatsAppDo, _>(params, |asked| {
                run(shared, person.clone(), db, asked, Step::Do)
            })
            .await
        }
        call::WhatsAppCheck::NAME => {
            reply::<call::WhatsAppCheck, _>(params, |asked| {
                run(shared, person.clone(), db, asked, Step::Check)
            })
            .await
        }
        call::WhatsAppSeen::NAME => {
            reply::<call::WhatsAppSeen, _>(params, |asked| seen(shared, db, asked.chat)).await
        }
        call::WhatsAppReviewAsked::NAME => {
            let asked = |of| account::review::asked(shared, db, of);
            reply::<call::WhatsAppReviewAsked, _>(params, asked).await
        }
        call::WhatsAppTyping::NAME => {
            reply::<call::WhatsAppTyping, _>(params, async |asked| {
                send::typing(shared, db, &asked.chat).await;
                Ok(Nothing {})
            })
            .await
        }
        call::WhatsAppFile::NAME => {
            reply::<call::WhatsAppFile, _>(params, |asked| parts::give(shared, db, asked)).await
        }
        call::WhatsAppFilePut::NAME => {
            reply::<call::WhatsAppFilePut, _>(params, |asked| parts::take(shared, db, asked)).await
        }
        call::WhatsAppStanding::NAME => {
            reply::<call::WhatsAppStanding, _>(params, |_| standing::standing(shared, db)).await
        }
        call::WhatsAppValues::NAME => {
            reply::<call::WhatsAppValues, _>(params, async |asked| match asked.list {
                ListName::ReadyTemplates => templates::library::values(shared, db, asked).await,
                _ => reading::values(db, asked).await,
            })
            .await
        }
        call::WhatsAppChats::NAME => {
            reply::<call::WhatsAppChats, _>(params, |asked| chats::list(db, asked)).await
        }
        call::WhatsAppPeople::NAME => {
            reply::<call::WhatsAppPeople, _>(params, |asked| chats::people(db, asked)).await
        }
        call::WhatsAppRecords::NAME => {
            reply::<call::WhatsAppRecords, _>(params, |asked| chats::records(db, asked)).await
        }
        call::WhatsAppChat::NAME => {
            reply::<call::WhatsAppChat, _>(params, |asked| chats::one(shared, db, asked)).await
        }
        call::WhatsAppMessages::NAME => {
            reply::<call::WhatsAppMessages, _>(params, |asked| chats::messages(db, asked)).await
        }
        call::WhatsAppCalls::NAME => {
            reply::<call::WhatsAppCalls, _>(params, |asked| reading::calls::list(db, asked)).await
        }
        call::WhatsAppCallStep::NAME => {
            reply::<call::WhatsAppCallStep, _>(params, async |asked| {
                let work = Work {
                    shared: shared.clone(),
                    person: person.clone(),
                    db: db.clone(),
                    by: By::Hand,
                };
                calls::step(&work, asked).await
            })
            .await
        }
        call::WhatsAppCallNow::NAME => {
            reply::<call::WhatsAppCallNow, _>(params, async |asked| {
                calls::now(shared, person, db, &asked.call).await
            })
            .await
        }
        call::WhatsAppTemplates::NAME => {
            templates::copy::opened(shared);
            templates::figures::opened(shared);
            reply::<call::WhatsAppTemplates, _>(params, |asked| reading::templates::list(db, asked))
                .await
        }
        call::WhatsAppTemplate::NAME => {
            reply::<call::WhatsAppTemplate, _>(params, |asked| {
                templates::file::opened(shared, db, &asked);
                reading::templates::one(shared, db, asked)
            })
            .await
        }
        call::WhatsAppTemplateResults::NAME => {
            templates::figures::opened(shared);
            reply::<call::WhatsAppTemplateResults, _>(params, |asked| {
                reading::templates::results(db, asked)
            })
            .await
        }
        call::WhatsAppTemplateGroups::NAME => {
            reply::<call::WhatsAppTemplateGroups, _>(params, |_| reading::templates::groups(db))
                .await
        }
        call::WhatsAppReadyTemplates::NAME => {
            reply::<call::WhatsAppReadyTemplates, _>(params, |asked| {
                templates::library::list(shared, db, asked)
            })
            .await
        }
        call::WhatsAppFlows::NAME => {
            flows::copy::opened(shared);
            reply::<call::WhatsAppFlows, _>(params, |asked| reading::flows::list(db, asked)).await
        }
        call::WhatsAppFlow::NAME => {
            reply::<call::WhatsAppFlow, _>(params, |asked| reading::flows::one(db, asked.name))
                .await
        }
        call::WhatsAppFlowAnswers::NAME => {
            reply::<call::WhatsAppFlowAnswers, _>(params, |asked| {
                reading::flows::answers(db, asked)
            })
            .await
        }
        call::WhatsAppCampaigns::NAME => {
            templates::figures::opened(shared);
            reply::<call::WhatsAppCampaigns, _>(params, |asked| reading::campaigns::list(db, asked))
                .await
        }
        call::WhatsAppCampaign::NAME => {
            reply::<call::WhatsAppCampaign, _>(params, |asked| {
                reading::campaigns::one(shared, db, asked.name)
            })
            .await
        }
        call::WhatsAppCampaignPeople::NAME => {
            reply::<call::WhatsAppCampaignPeople, _>(params, |asked| {
                reading::campaigns::people(db, asked)
            })
            .await
        }
        call::WhatsAppAudienceLists::NAME => {
            reply::<call::WhatsAppAudienceLists, _>(params, |_| campaigns::lists(db)).await
        }
        call::WhatsAppAudience::NAME => {
            reply::<call::WhatsAppAudience, _>(params, |asked| {
                campaigns::audience(shared, db, asked)
            })
            .await
        }
        call::WhatsAppLinks::NAME => {
            reply::<call::WhatsAppLinks, _>(params, |asked| reading::links::list(db, asked)).await
        }
        call::WhatsAppAdGreetings::NAME => {
            links::greetings::opened(shared);
            reply::<call::WhatsAppAdGreetings, _>(params, |asked| {
                reading::links::ad_greetings(db, asked)
            })
            .await
        }
        call::WhatsAppSignupLinks::NAME => {
            reply::<call::WhatsAppSignupLinks, _>(params, |asked| {
                reading::links::signup_links(db, asked)
            })
            .await
        }
        call::WhatsAppCatalog::NAME => {
            catalog::keeping::opened(shared);
            reply::<call::WhatsAppCatalog, _>(params, |asked| selling::products(db, asked)).await
        }
        call::WhatsAppCatalogSetup::NAME => {
            reply::<call::WhatsAppCatalogSetup, _>(params, |_| selling::setup(db)).await
        }
        call::WhatsAppCatalogParts::NAME => {
            reply::<call::WhatsAppCatalogParts, _>(params, |_| catalog::parts::names(shared, db))
                .await
        }
        call::WhatsAppPayments::NAME => {
            reply::<call::WhatsAppPayments, _>(params, |asked| selling::payments(db, asked)).await
        }
        call::WhatsAppPaymentAccounts::NAME => {
            payments::accounts::opened(shared);
            reply::<call::WhatsAppPaymentAccounts, _>(params, |_| selling::accounts(shared, db))
                .await
        }
        call::WhatsAppAddPaymentAccount::NAME => {
            reply::<call::WhatsAppAddPaymentAccount, _>(params, |asked| {
                payments::set_up::add(shared, db, asked)
            })
            .await
        }
        call::WhatsAppConnectPaymentAccount::NAME => {
            reply::<call::WhatsAppConnectPaymentAccount, _>(params, async |asked| {
                payments::set_up::connect(shared, db, &asked.name).await
            })
            .await
        }
        call::WhatsAppBusinessDetails::NAME => {
            reply::<call::WhatsAppBusinessDetails, _>(params, |_| selling::details(db)).await
        }
        call::WhatsAppGroups::NAME => {
            reply::<call::WhatsAppGroups, _>(params, |asked| reading::groups::list(db, asked)).await
        }
        call::WhatsAppGroup::NAME => {
            reply::<call::WhatsAppGroup, _>(params, |asked| reading::groups::one(db, asked.id))
                .await
        }
        call::WhatsAppLinkPeople::NAME => {
            reply::<call::WhatsAppLinkPeople, _>(params, |asked| {
                reading::groups::link_people(db, asked)
            })
            .await
        }
        call::WhatsAppNumber::NAME => {
            account::look::opened(shared);
            reply::<call::WhatsAppNumber, _>(params, |asked| numbers::one(db, asked.name)).await
        }
        call::WhatsAppBlocked::NAME => {
            reply::<call::WhatsAppBlocked, _>(params, |asked| numbers::blocked(db, asked)).await
        }
        call::WhatsAppChangePin::NAME => {
            reply::<call::WhatsAppChangePin, _>(params, async |asked| {
                let work = Work {
                    shared: shared.clone(),
                    person: person.clone(),
                    db: db.clone(),
                    by: By::Hand,
                };
                Ok(match account::pin::change_pin(&work, asked).await {
                    Ok(set_at) => DoneOr {
                        done: Some(set_at.into()),
                        ..DoneOr::default()
                    },
                    Err(refused) => DoneOr {
                        refused,
                        ..DoneOr::default()
                    },
                })
            })
            .await
        }
        call::WhatsAppAccount::NAME => {
            account::look::opened(shared);
            reply::<call::WhatsAppAccount, _>(params, |_| numbers::account(db)).await
        }
        call::WhatsAppOffers::NAME => {
            offers::opened(shared);
            reply::<call::WhatsAppOffers, _>(params, |_| offers::offers(db)).await
        }
        call::WhatsAppOffersLook::NAME => {
            reply::<call::WhatsAppOffersLook, _>(params, |_| offers::look_now(shared, db)).await
        }
        call::WhatsAppSendAgreement::NAME => {
            reply::<call::WhatsAppSendAgreement, _>(params, |signer| {
                offers::send_agreement(shared, db, signer)
            })
            .await
        }
        call::WhatsAppCountWebsite::NAME => {
            reply::<call::WhatsAppCountWebsite, _>(params, |asked| {
                offers::count_website(shared, db, asked)
            })
            .await
        }
        call::WhatsAppInsights::NAME => {
            figures::opened(shared);
            reply::<call::WhatsAppInsights, _>(params, |asked| {
                reading::insights::insights(shared, db, asked)
            })
            .await
        }
        call::WhatsAppPrices::NAME => {
            reply::<call::WhatsAppPrices, _>(params, |asked| offers::prices(shared, db, asked))
                .await
        }
        call::WhatsAppConnectBegin::NAME => {
            reply::<call::WhatsAppConnectBegin, _>(params, |asked| {
                connect::begin(shared, person, db.clone(), asked)
            })
            .await
        }
        call::WhatsAppConnectState::NAME => {
            reply::<call::WhatsAppConnectState, _>(params, async |asked| {
                Ok(connect::state(shared, person, &asked))
            })
            .await
        }
        call::WhatsAppConnectCancel::NAME => {
            reply::<call::WhatsAppConnectCancel, _>(params, async |asked| {
                Ok(connect::cancel(shared, person, &asked).await)
            })
            .await
        }
        call::WhatsAppDisconnect::NAME => {
            reply::<call::WhatsAppDisconnect, _>(params, async |asked| {
                current::disconnect(shared, db, &asked.name).await
            })
            .await
        }
        _ => Err(Failure::new(
            code::UNKNOWN_METHOD,
            format!("There is no call named {method}."),
        )),
    }
}

/// What a window is told when it missed some notices.
pub(crate) async fn missed(person: Option<&Person>) -> Option<Notice> {
    news::everything(person?).await
}

/// Runs a function for somebody who pressed a button.
async fn run(
    shared: &Arc<Shared>,
    person: Arc<Person>,
    db: &Database,
    asked: DoOf,
    step: Step,
) -> Result<DoneOr, Failure> {
    let work = Work {
        shared: shared.clone(),
        person,
        db: db.clone(),
        by: By::Hand,
    };
    Ok(
        match library::today::run(&work, &asked.name, asked.with, step).await {
            Ok(came) => DoneOr {
                done: came.done,
                would: came.would,
                refused: came.warned,
            },
            Err(refused) => DoneOr {
                refused,
                ..DoneOr::default()
            },
        },
    )
}

/// Somebody looked at a chat. The customer sees that, as on a phone.
async fn seen(shared: &Arc<Shared>, db: &Database, chat: String) -> Result<Nothing, Failure> {
    let newest = db.whatsapp_seen(&chat).await.map_err(reading::failed)?;
    if let Some(newest) = newest {
        news::changed(shared, &[Part::Chats], Some(&chat));
        let (shared, db) = (shared.clone(), db.clone());
        tokio::spawn(async move { send::read(&shared, &db, &chat, &newest).await });
    }
    Ok(Nothing {})
}

/// A call that is being answered.
type Replying<'a> = Pin<Box<dyn Future<Output = Result<Value, Failure>> + Send + 'a>>;

/// Reads what a call was asked with, runs it and writes down what it answers. Each call is
/// made apart, or all of them together would fill the stack.
fn reply<'a, M, Fut>(params: Value, run: impl FnOnce(M::Params) -> Fut + Send + 'a) -> Replying<'a>
where
    M: Method + 'a,
    Fut: Future<Output = Result<M::Answer, Failure>> + Send + 'a,
{
    Box::pin(async move {
        let params = serde_json::from_value(params)
            .map_err(|error| Failure::new(code::INVALID_PARAMS, format!("{}: {error}", M::NAME)))?;
        let answer = run(params).await?;
        serde_json::to_value(answer).map_err(|error| Failure::new(code::FAILED, error.to_string()))
    })
}
