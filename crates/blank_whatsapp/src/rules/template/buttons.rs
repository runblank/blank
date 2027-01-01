//! The buttons under a template.

use crate::{ButtonKind, Category};

use super::LONGEST_BUTTON;

impl ButtonKind {
    /// Every kind, in the order the form offers them: first the replies, then the rest.
    pub const ALL: [ButtonKind; 9] = [
        ButtonKind::StopPromotions,
        ButtonKind::Reply,
        ButtonKind::Website,
        ButtonKind::WhatsAppCall,
        ButtonKind::PhoneNumber,
        ButtonKind::Flow,
        ButtonKind::CallPermission,
        ButtonKind::CopyCode,
        ButtonKind::ShareContact,
    ];

    /// Meta's own words, for a button whose text can't be changed.
    pub fn own_text(self) -> Option<&'static str> {
        match self {
            ButtonKind::StopPromotions => Some("Stop promotions"),
            ButtonKind::CallPermission => Some("Choose preference"),
            ButtonKind::CopyCode => Some("Copy offer code"),
            ButtonKind::ShareContact => Some("Share Contact Info"),
            _ => None,
        }
    }

    /// Whether tapping it answers in the chat.
    pub fn is_reply(self) -> bool {
        matches!(self, ButtonKind::Reply | ButtonKind::StopPromotions)
    }

    /// How many of it one template can have, when that is fewer than all.
    pub fn most(self) -> Option<usize> {
        match self {
            ButtonKind::Reply => None,
            ButtonKind::Website => Some(2),
            _ => Some(1),
        }
    }

    /// The only categories that can have it.
    pub fn only_in(self) -> Option<&'static [Category]> {
        match self {
            ButtonKind::StopPromotions | ButtonKind::WhatsAppCall => Some(&[Category::Marketing]),
            ButtonKind::CallPermission | ButtonKind::ShareContact => {
                Some(&[Category::Marketing, Category::Utility])
            }
            _ => None,
        }
    }

    /// Whether no other button can stand next to it.
    pub fn stands_alone(self) -> bool {
        self == ButtonKind::CallPermission
    }
}

impl Category {
    /// The category as Meta writes it.
    pub fn name(self) -> &'static str {
        match self {
            Category::Marketing => "Marketing",
            Category::Utility => "Utility",
            Category::Authentication => "Authentication",
        }
    }
}

/// The most characters on a button of this kind.
pub fn most_button_text(kind: ButtonKind) -> usize {
    match kind {
        ButtonKind::WhatsAppCall => 20,
        ButtonKind::Flow => 25,
        _ => LONGEST_BUTTON,
    }
}
