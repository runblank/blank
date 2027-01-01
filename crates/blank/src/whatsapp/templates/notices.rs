//! What stands over the list of templates: that they are still coming, that Meta takes no
//! more, that Meta can't be reached, or what Meta has stopped.

use std::time::Duration;

use blank_protocol::whatsapp::{Problem, Standing};
use blank_ui::Button;
use gpui::{App, Context, Div, div, prelude::*, px};

use super::list::TemplateList;
use crate::whatsapp::parts::{Help, Notice, NoticeSign, Trouble, When, amount::count};

/// How many templates a business has at most once Meta has verified it.
const MOST_WHEN_VERIFIED: u64 = 6000;

/// For how long the button at least shows that Blank tries again.
const TRYING: Duration = Duration::from_millis(900);

impl TemplateList {
    /// How WhatsApp stands, once the server has said.
    pub(super) fn standing<'a>(&self, cx: &'a App) -> Option<&'a Standing> {
        self.frame.store()?.read(cx).whatsapp()
    }

    /// Whether Meta takes no more templates.
    pub(super) fn is_full(&self) -> bool {
        self.known
            .is_some_and(|known| known.most > 0 && known.all >= known.most)
    }

    /// The notice over the list, when there is something to know.
    pub(super) fn notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let notice = match &self.refused {
            Some(why) => Notice::new(why.clone()),
            None => self.standing_notice(cx)?,
        };
        let notice = div()
            .flex_none()
            .ml(px(26.0))
            .mr(px(20.0))
            .mb(px(12.0))
            .child(notice);
        Some(notice)
    }

    fn standing_notice(&self, cx: &mut Context<Self>) -> Option<Notice> {
        let standing = self.standing(cx)?;
        if let Some(coming) = standing.templates_coming {
            let coming = count(coming);
            let words = format!("Copying your templates from Meta. {coming} so far.");
            let notice = Notice::new(words).sign(NoticeSign::Working);
            return Some(notice.strong(coming));
        }
        if self.is_full() {
            return Some(self.full_notice());
        }
        let since = standing.problems.iter().find_map(|problem| match problem {
            Problem::NotReached { since } => Some(*since),
            _ => None,
        });
        let Some(since) = since else {
            return Some(Trouble::of_account(standing)?.notice(&self.frame));
        };
        let read_at = self.known.and_then(|known| known.read_at);
        let at = When::at(read_at.unwrap_or(since)).full_date_and_time();
        let again = Button::new("templates-again", "Try again").working(self.trying.is_some());
        let again = again.on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
        let words = format!("Blank can't reach Meta. This is your list from {at}.");
        Some(Notice::new(words).button(again))
    }

    fn full_notice(&self) -> Notice {
        let most = self.known.map_or(0, |known| known.most);
        let words = format!("You've reached the limit of {} templates.", count(most));
        if most >= MOST_WHEN_VERIFIED {
            return Notice::new(words);
        }
        let raised = count(MOST_WHEN_VERIFIED);
        Notice::new(format!(
            "{words} Meta raises it to {raised} once it has verified your business."
        ))
        .button(Help::Verify.button(&self.frame))
    }

    /// Reads the list again, for which the server asks Meta again.
    fn try_again(&mut self, cx: &mut Context<Self>) {
        self.read(false, cx);
        self.trying = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TRYING).await;
            this.update(cx, |this, cx| {
                this.trying = None;
                this.read(false, cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}
