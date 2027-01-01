//! Why Meta didn't deliver a message, or why it slows a campaign down or stops it: from Meta's
//! own codes to the words on screen.

use crate::refusals::ONE_DAY;

/// What stands under a message when Blank has no better words.
pub const NOT_DELIVERED: &str = "Not delivered";

/// Why a message didn't arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotDelivered {
    NotOnWhatsApp,
    /// Meta held it back, because they get many offers or for another reason of its own.
    HeldBack,
    OffersStopped,
    /// The highest price was too low, or the quality of the template.
    Price,
    /// Nobody wrote in the last 24 hours, and it was no template.
    TooLate,
    /// Meta isn't paid. How the account pays decides which words of `refusals::business` fit.
    NoMoney,
    TemplatePaused,
    /// For good. `refusals::templates::disabled` has the words.
    TemplateDisabled,
    /// The account is locked. `refusals::business::locked` has the words.
    Locked,
    /// Meta took it and couldn't keep it.
    Lost,
    Other,
}

impl NotDelivered {
    /// The reason behind the number Meta gives.
    pub fn of(number: i64) -> NotDelivered {
        match number {
            131_026 => NotDelivered::NotOnWhatsApp,
            // The second one is a test of Meta's own that leaves some people out.
            131_049 | 130_472 => NotDelivered::HeldBack,
            131_050 => NotDelivered::OffersStopped,
            131_066 => NotDelivered::Price,
            131_047 => NotDelivered::TooLate,
            131_042 => NotDelivered::NoMoney,
            132_015 => NotDelivered::TemplatePaused,
            132_016 => NotDelivered::TemplateDisabled,
            131_031 => NotDelivered::Locked,
            131_035 | 131_036 => NotDelivered::Lost,
            _ => NotDelivered::Other,
        }
    }

    /// What stands under the message. Missing when the words need a date or a name, or when
    /// there are none beside `NOT_DELIVERED`.
    pub fn words(self) -> Option<&'static str> {
        Some(match self {
            NotDelivered::NotOnWhatsApp => "Not delivered. This number may not be on WhatsApp.",
            NotDelivered::HeldBack => "Not delivered. Meta limits how many offers a person gets.",
            NotDelivered::OffersStopped => "Not delivered. They stopped your offers in WhatsApp.",
            NotDelivered::Price => {
                "Not delivered. Your highest price or the quality of the template was too low."
            }
            NotDelivered::TooLate => {
                "No message from them in the last 24 hours. Until they reply, you can only send a \
                 template."
            }
            NotDelivered::TemplatePaused => {
                "Meta paused the template because people reported it or didn't read it."
            }
            NotDelivered::Lost => "Meta lost this message. Send it again.",
            _ => return None,
        })
    }

    /// What follows the number of people a campaign didn't reach: `12 held back by Meta`.
    pub fn of_people(self) -> Option<&'static str> {
        Some(match self {
            NotDelivered::NotOnWhatsApp => "may not be on WhatsApp",
            NotDelivered::HeldBack => "held back by Meta",
            NotDelivered::OffersStopped => "stopped your offers",
            NotDelivered::Price => "not reached at your price",
            _ => return None,
        })
    }

    /// After how many seconds the same message may be sent again. Missing when that can't help.
    pub fn again_after(self) -> Option<i64> {
        match self {
            NotDelivered::HeldBack => Some(ONE_DAY),
            NotDelivered::Price | NotDelivered::Lost => Some(0),
            _ => None,
        }
    }
}

/// What Meta does to a campaign where it chooses who gets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CampaignTrouble {
    pub effect: Effect,
    pub why: &'static str,
    /// What the person can do about it.
    pub way_out: Option<WayOut>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Meta hasn't decided yet.
    InReview,
    Slower,
    Stopped,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayOut {
    OpenMeta,
    ChangeAudience,
    EditTemplate,
}

impl WayOut {
    /// The words on the button.
    pub fn words(self) -> &'static str {
        match self {
            WayOut::OpenMeta => "Open Meta",
            WayOut::ChangeAudience => "Change audience",
            WayOut::EditTemplate => "Edit template",
        }
    }
}

impl CampaignTrouble {
    /// The trouble behind a code like `TEMPLATE_PAUSED`.
    pub fn of(code: &str) -> Option<CampaignTrouble> {
        use Effect::{InReview, Rejected, Slower, Stopped};
        use WayOut::{ChangeAudience, EditTemplate, OpenMeta};
        let (effect, why, way_out) = match code {
            "NO_PAYMENT_SETUP" => (
                Stopped,
                "Meta has no payment method for you. Add one at Meta.",
                Some(OpenMeta),
            ),
            "PAYMENT_EXPIRED" => (Stopped, "The card at Meta has expired.", Some(OpenMeta)),
            "CREDIT_LIMIT_REACHED" => (
                Stopped,
                "An invoice from Meta is unpaid, or your credit there is used up.",
                Some(OpenMeta),
            ),
            "CREDIT_LINE_UNAVAILABLE" => (
                Stopped,
                "The credit paying for this campaign is gone.",
                Some(OpenMeta),
            ),
            "ACCOUNT_SPEND_LIMIT_REACHED" => (
                Stopped,
                "Your account reached the spending limit set at Meta.",
                Some(OpenMeta),
            ),
            "ACCOUNT_BILLING_LIMIT_REACHED" => (
                Slower,
                "You've reached your billing limit at Meta. Pay what you owe to send at full \
                 speed again.",
                Some(OpenMeta),
            ),
            "ACCOUNT_PREPAY_LIMIT_REACHED" => (
                Slower,
                "You've used up the money you added at Meta.",
                Some(OpenMeta),
            ),
            "LIMITED_AUDIENCE_SIZE" => (
                Stopped,
                "Fewer than 100 people are left in the audience.",
                Some(ChangeAudience),
            ),
            "CUSTOMER_LIST_REMOVED" => (
                Stopped,
                "The audience is no longer at Meta.",
                Some(ChangeAudience),
            ),
            "TEMPLATE_PAUSED" => (
                Slower,
                "Meta paused the template because people reported it or didn't read it.",
                Some(EditTemplate),
            ),
            "TEMPLATE_DISABLED" => (
                Stopped,
                "Meta disabled the template. Create a new campaign with another one.",
                None,
            ),
            "TEMPLATE_DELETED" => (
                Stopped,
                "The template was deleted. Create a new campaign with another one.",
                None,
            ),
            "TEMPLATE_REJECTED" => (Rejected, "Meta rejected the message.", Some(EditTemplate)),
            "PHONE_NUMBER_MESSAGING_LIMIT_REACHED" => (
                Slower,
                "Your numbers have reached their daily limit of people.",
                None,
            ),
            "PHONE_NUMBER_DISPLAY_NAME_AWAITING_APPROVAL" => (
                InReview,
                "Meta is still checking the name of the number.",
                None,
            ),
            "WABA_WARNING" => (
                Slower,
                "Meta has a warning open for your account.",
                Some(OpenMeta),
            ),
            "WABA_RESTRICTED" => (Stopped, "Meta restricted your account.", Some(OpenMeta)),
            "WABA_DISABLED" => (Stopped, "Meta disabled your account.", Some(OpenMeta)),
            "DISABLED_PIXEL_OPTIMIZATION" => (
                Stopped,
                "The pixel on your website is turned off.",
                Some(OpenMeta),
            ),
            "INTERNAL_ERROR" => (
                Stopped,
                "Something went wrong at Meta. If it keeps happening, write to Meta support.",
                None,
            ),
            _ => return None,
        };
        Some(CampaignTrouble {
            effect,
            why,
            way_out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_become_words() {
        let of = NotDelivered::of;
        assert_eq!(of(131_026).of_people(), Some("may not be on WhatsApp"));
        assert_eq!(of(131_049).again_after(), Some(86_400));
        assert_eq!(of(131_050).again_after(), None);
        assert_eq!(of(131_066).again_after(), Some(0));
        assert!(of(131_047).words().unwrap().ends_with("send a template."));
        assert!(of(132_015).words().unwrap().starts_with("Meta paused"));
        assert_eq!(of(131_042), NotDelivered::NoMoney);
        assert_eq!(of(1).words(), None);
        let paused = CampaignTrouble::of("TEMPLATE_PAUSED").unwrap();
        assert_eq!(paused.effect, Effect::Slower);
        assert_eq!(CampaignTrouble::of("SOMETHING_NEW"), None);
    }
}
