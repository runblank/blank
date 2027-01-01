//! Why Meta didn't deliver a message: from its own numbers to the words on screen.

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
            NotDelivered::Price => Some(0),
            _ => None,
        }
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
    }
}
