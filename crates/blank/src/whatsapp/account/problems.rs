//! What is wrong with the account at Meta and the names and quality of its numbers, in words.

use blank_protocol::whatsapp::Problem;
use blank_whatsapp::country_name;
use gpui::{AnyElement, div, prelude::*};

use crate::whatsapp::{
    Frame,
    parts::{Help, Notice, NoticeSign, Trouble, When, amount::currency_name},
};

/// What a notice says, with the sign of something that passes by itself and what helps.
type Said = (String, NoticeSign, Option<Help>);

/// Whether the page of the account says this. What stops messages until a day stands on the page
/// with the numbers and in the chats, and a disconnected number says so in its own row.
pub fn belongs_here(problem: &Problem) -> bool {
    said(problem).is_some()
}

/// The notices for everything that is wrong, in the order the server has them.
pub(super) fn notices(problems: &[Problem], frame: &Frame) -> Vec<AnyElement> {
    let said = problems.iter().filter_map(said).enumerate();
    said.map(|(at, (words, sign, help))| {
        let notice = Notice::new(words).sign(sign);
        let notice = match help {
            Some(help) => notice.button(help.button(frame)),
            None => notice,
        };
        div().id(at).child(notice).into_any_element()
    })
    .collect()
}

fn said(problem: &Problem) -> Option<Said> {
    let alert = NoticeSign::Alert;
    Some(match problem {
        Problem::Locked { at } => {
            let day = When::at(*at).full_date();
            let words = format!(
                "Meta locked your account on {day}. You can't send anything until Meta unlocks it."
            );
            (words, alert, Some(Help::Account))
        }
        Problem::NoCard | Problem::MoneyUsedUp | Problem::CardFailed { .. } => {
            let trouble = Trouble::unpaid(problem)?;
            (trouble.words, alert, trouble.help)
        }
        Problem::Currency { now, needs, from } => {
            // Meta's day begins everywhere at the same moment, so it is named as Meta names it.
            let from = When::in_zone(*from, Some("UTC")).full_date();
            let (now, needed) = (currency_name(now), currency_name(needs));
            let country = match needs.as_str() {
                "INR" => country_name("IN")?,
                _ => return None,
            };
            let words = format!(
                "Your account at Meta pays in {now}. From {from}, you need one that pays in \
                 {needed} to reach people in {country}."
            );
            (words, alert, Some(Help::Pay))
        }
        Problem::NameInReview { number } => {
            let words = format!(
                "Meta is still checking the name of {number}. Until that's done, {number} can \
                 write to fewer people."
            );
            (words, NoticeSign::Clock, Some(Help::Names))
        }
        Problem::LowQuality { number } => {
            let words = format!(
                "{number} has low quality because people blocked or reported its messages."
            );
            (words, NoticeSign::Clock, None)
        }
        _ => return None,
    })
}
