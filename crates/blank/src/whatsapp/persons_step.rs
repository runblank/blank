//! What an agent asked a person to do, as a row on Today has it: the words of its button, and
//! the place where the step is done.

use blank_core::PersonsStep;
use blank_whatsapp::PersonStep;
use gpui::App;

use super::{Frame, Place, parts::Help};

/// Where the terms for offers are accepted.
pub const MANAGER_PAGE: &str = "https://business.facebook.com/wa/manage/home/";

/// What the button of the row says. `None` for a step that isn't known here.
pub fn step_button(asked: &PersonsStep) -> Option<&'static str> {
    Some(match PersonStep::named(&asked.step)? {
        PersonStep::ConnectNumber => "Connect a number",
        PersonStep::NameNumber => "Rename",
        PersonStep::MoveNumber => "Use only in Blank",
        PersonStep::ConnectAgain => "Connect again",
        PersonStep::DisconnectNumber => "Disconnect",
        PersonStep::VerifyBusiness => "Verify with Meta",
        PersonStep::AddCard => "Add a card at Meta",
        PersonStep::AddMoney => "Add money at Meta",
        PersonStep::AcceptOfferTerms => "Open WhatsApp Manager",
        PersonStep::SignPriceAgreement => "Sign",
        PersonStep::ConnectPayments => "Connect",
        PersonStep::AskForReview => "Ask Meta for a review",
        PersonStep::ChangePin => "Change PIN",
        PersonStep::CallSomebody => "Call",
        PersonStep::AnswerCustomer => "Open chat",
    })
}

/// Opens the place where the step is done. What has no place of its own is done on
/// WhatsApp's page in Settings.
pub fn open_step(asked: &PersonsStep, frame: &Frame, cx: &mut App) {
    let Some(step) = PersonStep::named(&asked.step) else {
        return;
    };
    match (step, asked.about.clone()) {
        (PersonStep::ConnectNumber, _) => {
            open_from_settings(Place::Connect { again: None }, frame, cx);
        }
        (PersonStep::ConnectAgain, Some(number)) => Help::ConnectAgain(number).open(frame, cx),
        (PersonStep::MoveNumber, Some(number)) => {
            open_from_settings(Place::MoveNumber { number }, frame, cx);
        }
        (PersonStep::ChangePin, Some(number)) => {
            open_from_settings(Place::PinAndStorage { number }, frame, cx);
        }
        (PersonStep::VerifyBusiness, _) => open_from_settings(Place::AccountAtMeta, frame, cx),
        (PersonStep::AddCard, _) => Help::AddCard.open(frame, cx),
        (PersonStep::AddMoney, _) => Help::AddMoney.open(frame, cx),
        (PersonStep::AskForReview, _) => Help::ReviewAccount.open(frame, cx),
        (PersonStep::AcceptOfferTerms, _) => cx.open_url(MANAGER_PAGE),
        (PersonStep::SignPriceAgreement, _) => {
            open_from_settings(Place::Offers, frame, cx);
            frame.open(Place::PriceAgreement, cx);
        }
        (PersonStep::ConnectPayments, _) => open_from_settings(Place::Payments, frame, cx),
        (PersonStep::CallSomebody | PersonStep::AnswerCustomer, chat) => {
            frame.open(Place::Chats { chat }, cx);
        }
        _ => frame.open(Place::Numbers, cx),
    }
}

/// Opens a page that belongs to Settings and leads back there.
pub fn open_from_settings(page: Place, frame: &Frame, cx: &mut App) {
    frame.open(Place::Numbers, cx);
    frame.open(page, cx);
}
