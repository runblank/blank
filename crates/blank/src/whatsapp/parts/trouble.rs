//! What is wrong with the account at Meta or with a number, in words, and the one thing that
//! helps.

use blank_protocol::{
    call,
    whatsapp::{Problem, ReviewAsked, Standing},
};
use blank_ui::Button;
use gpui::App;

use super::{Notice, When, amount::cost};
use crate::{
    cloud_time::month_name,
    whatsapp::{Frame, Place},
};

/// Where Meta reviews an account, and where a card or money is added.
const REVIEW_PAGE: &str = "https://business.facebook.com/business-support-home/";
const BILLING_PAGE: &str = "https://business.facebook.com/billing_hub/payment_settings/";

/// Where Meta verifies a business.
const SECURITY_PAGE: &str = "https://business.facebook.com/settings/security";

/// Where the names of the numbers stand.
const NUMBERS_PAGE: &str = "https://business.facebook.com/wa/manage/phone-numbers/";

/// What a person can do about it.
#[derive(Clone, PartialEq, Eq)]
pub enum Help {
    Review,
    /// The same for what Meta holds back from the account.
    ReviewAccount,
    /// Connect the number with this name again.
    ConnectAgain(String),
    AddCard,
    AddMoney,
    Verify,
    /// See how Meta is paid, and change it there.
    Pay,
    /// See the names of the numbers at Meta.
    Names,
    /// See how the account stands at Meta.
    Account,
}

impl Help {
    /// What its button says.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Review | Self::ReviewAccount => "Ask Meta for a review",
            Self::ConnectAgain(_) => "Connect again",
            Self::AddCard => "Add a card at Meta",
            Self::AddMoney => "Add money at Meta",
            Self::Verify => "Verify with Meta",
            Self::Pay | Self::Names | Self::Account => "Open Meta",
        }
    }

    /// The button that opens it.
    pub fn button(self, frame: &Frame) -> Button {
        let frame = frame.clone();
        let button = Button::new("trouble-help", self.name());
        button.on_click(move |_, _, cx| self.open(&frame, cx))
    }

    /// Opens what helps: a page of Meta's in the browser, or the way to connect.
    pub fn open(&self, frame: &Frame, cx: &mut App) {
        match self {
            Self::Review | Self::Account => cx.open_url(REVIEW_PAGE),
            Self::ReviewAccount => ask_for_review(None, frame, cx),
            Self::AddCard | Self::AddMoney | Self::Pay => cx.open_url(BILLING_PAGE),
            Self::Verify => cx.open_url(SECURITY_PAGE),
            Self::Names => cx.open_url(NUMBERS_PAGE),
            Self::ConnectAgain(number) => {
                // Connecting belongs to Settings, and leads back there.
                frame.open(Place::Numbers, cx);
                let again = Some(number.clone());
                frame.open(Place::Connect { again }, cx);
            }
        }
    }
}

/// Opens the page where Meta is asked for a review, and keeps that somebody did: of the message
/// in `chat` that Meta read as an offer, or of what it holds back from the account.
pub fn ask_for_review(chat: Option<String>, frame: &Frame, cx: &mut App) {
    cx.open_url(REVIEW_PAGE);
    let store = frame.store().map(|store| store.read(cx));
    let asked = ReviewAsked { chat };
    if let Some(told) =
        store.and_then(|store| store.whatsapp_ask::<call::WhatsAppReviewAsked>(asked, cx))
    {
        told.detach();
    }
}

/// Something that keeps messages from going out. It has no `Debug`, because of the names in it.
#[derive(Clone, PartialEq, Eq)]
pub struct Trouble {
    pub words: String,
    /// Missing once nobody here can do more about it.
    pub help: Option<Help>,
}

impl Trouble {
    fn new(words: impl Into<String>, help: Help) -> Self {
        Self {
            words: words.into(),
            help: Some(help),
        }
    }

    /// What Meta has stopped or locked for all numbers.
    pub fn of_account(standing: &Standing) -> Option<Self> {
        let words = standing.problems.iter().find_map(|problem| {
            let day = |at: &i64| When::at(*at).full_date();
            Some(match problem {
                Problem::Locked { at } => format!(
                    "Meta locked your WhatsApp account on {}. You can't send anything unless \
                     Meta unlocks it after a review.",
                    day(at)
                ),
                Problem::MessagesStopped { until } => format!(
                    "Meta has stopped all messages from your numbers until {} because people \
                     reported them.",
                    day(until)
                ),
                Problem::TemplatesStopped { until } => format!(
                    "Meta has stopped your templates until {} because people reported them. You \
                     can still reply to anyone who wrote in the last 24 hours.",
                    day(until)
                ),
                _ => return None,
            })
        })?;
        let asked = standing.review_asked_at.is_some();
        Some(Self {
            words,
            help: (!asked).then_some(Help::ReviewAccount),
        })
    }

    /// What keeps a chat of `number` from being written in. `open` says that the person wrote
    /// in the last 24 hours, so that they can be answered without a template.
    pub fn of_chat(standing: &Standing, number: &str, open: bool) -> Option<Self> {
        let problems = &standing.problems;
        let only_templates = !problems.iter().any(|problem| {
            matches!(
                problem,
                Problem::Locked { .. } | Problem::MessagesStopped { .. }
            )
        });
        let account = Self::of_account(standing).filter(|_| !(only_templates && open));
        account
            .or_else(|| {
                problems
                    .iter()
                    .find_map(|one| Self::disconnected(one, number))
            })
            .or_else(|| problems.iter().find_map(Self::unpaid))
    }

    fn disconnected(problem: &Problem, number: &str) -> Option<Self> {
        let Problem::Disconnected {
            number: name,
            at,
            phone_unused,
            on_its_phone,
        } = problem
        else {
            return None;
        };
        let day = When::at(*at).full_date();
        let words = if *phone_unused {
            format!(
                "{name} was disconnected on {day} because nobody opened WhatsApp Business on its \
                 phone for two weeks."
            )
        } else if *on_its_phone {
            format!("{name} was disconnected on its phone on {day}.")
        } else {
            format!("{name} was disconnected on {day}.")
        };
        (name == number).then(|| Self::new(words, Help::ConnectAgain(name.clone())))
    }

    /// That the money added at Meta is used up, or soon will be.
    pub fn of_money(standing: &Standing) -> Option<Self> {
        standing.problems.iter().find_map(|problem| match problem {
            Problem::MoneyUsedUp => Self::unpaid(problem),
            Problem::MoneyLow { left } => {
                let left = cost(left.amount, &left.currency);
                let words =
                    format!("You have {left} left at Meta. When it runs out, your messages stop.");
                Some(Self::new(words, Help::AddMoney))
            }
            _ => None,
        })
    }

    /// What Meta wasn't paid, which keeps every number from sending.
    pub fn unpaid(problem: &Problem) -> Option<Self> {
        match problem {
            Problem::CardFailed { at } => {
                let day = When::at(*at).full_date();
                let words = format!(
                    "Meta couldn't charge your card on {day}. You can't send anything until you \
                     pay."
                );
                Some(Self::new(words, Help::Pay))
            }
            Problem::NoCard => {
                let today = When::now().day();
                let words = format!(
                    "You've used your 1,000 free replies for {} {}. Add a card at Meta to send \
                     more.",
                    month_name(today.month),
                    today.year
                );
                Some(Self::new(words, Help::AddCard))
            }
            Problem::MoneyUsedUp => Some(Self::new(
                "You've used up the money you added at Meta. Add more to send again.",
                Help::AddMoney,
            )),
            _ => None,
        }
    }

    /// The notice that says it, with the button that helps.
    pub fn notice(self, frame: &Frame) -> Notice {
        let notice = Notice::new(self.words);
        match self.help {
            Some(help) => notice.button(help.button(frame)),
            None => notice,
        }
    }
}
