//! What keeps a campaign from going on, and the buttons for it.

use blank_protocol::whatsapp::{Campaign, CampaignState, TemplateFound, TemplateState};
use blank_ui::Button;
use blank_whatsapp::SendRest;
use gpui::Context;

use super::{CampaignPanel, Shown};
use crate::whatsapp::{
    CampaignStart, Place, TemplateKey, TemplateStart,
    parts::{Notice, NoticeSign, SidePanel, Trouble, When, amount::count},
    write::send::run,
};

/// What Meta answers when it has paused the template of a message.
const TEMPLATE_PAUSED: &str = "132015";

impl CampaignPanel {
    /// Adds what has to be known about the campaign, and its buttons.
    pub(super) fn stands(
        &self,
        shown: &Shown,
        panel: SidePanel,
        cx: &mut Context<Self>,
    ) -> SidePanel {
        let Shown { campaign, template } = shown;
        match campaign.line.state {
            CampaignState::Held => {
                let notice = Notice::new(held(campaign)).sign(NoticeSign::Clock);
                panel.notice(notice).action(self.duplicate(campaign))
            }
            CampaignState::Stopped => self.stopped(campaign, template.as_ref(), panel, cx),
            CampaignState::Paused => {
                let rest = self.send_rest(true, cx);
                panel.action(rest).action(self.duplicate(campaign))
            }
            _ => panel.action(self.duplicate(campaign)),
        }
    }

    fn stopped(
        &self,
        campaign: &Campaign,
        template: Option<&TemplateFound>,
        panel: SidePanel,
        cx: &mut Context<Self>,
    ) -> SidePanel {
        let paused = template.filter(|found| found.state == TemplateState::Paused);
        let was_paused = campaign.why.as_deref() == Some(TEMPLATE_PAUSED);
        if let Some(found) = template.filter(|_| paused.is_some() || was_paused) {
            let active = found.state == TemplateState::Active;
            let at = paused.map_or(campaign.state_at, |found| found.state_at);
            return panel
                .notice(Notice::new(template_paused(campaign, at, active)))
                .action(self.edit_template(found))
                .action(self.send_rest(active, cx));
        }
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let number = &campaign.line.number;
        let trouble = standing.and_then(|standing| Trouble::of_chat(standing, number, false));
        let rest = self.send_rest(trouble.is_none(), cx);
        match trouble {
            Some(Trouble { words, help }) => panel
                .notice(Notice::new(words))
                .first_action(help.button(&self.frame))
                .action(rest),
            None => panel.action(rest).action(self.duplicate(campaign)),
        }
    }

    fn duplicate(&self, campaign: &Campaign) -> Button {
        let start = CampaignStart::Copy(campaign.line.name.clone());
        let form = Place::CampaignForm { start };
        let button = self.frame.opens("campaign-copy", "Duplicate", form);
        button.plain()
    }

    pub(super) fn edit_template(&self, found: &TemplateFound) -> Button {
        let start = TemplateStart::Edit(TemplateKey {
            name: found.template.name.clone(),
            language: found.template.language.clone(),
        });
        let form = Place::TemplateForm { start };
        let button = self.frame.opens("campaign-template", "Edit template", form);
        button.plain()
    }

    /// The button that sends it to everybody who is still waiting for it.
    fn send_rest(&self, can: bool, cx: &mut Context<Self>) -> Button {
        Button::new("campaign-rest", "Send the rest")
            .plain()
            .disabled(!can)
            .working(self.sending.is_some())
            .on_click(cx.listener(|this, _, _, cx| {
                let Some(store) = this.frame.store() else {
                    return;
                };
                let rest = SendRest {
                    campaign: this.campaign.clone(),
                };
                let sent = run::<SendRest>(store, &rest, cx);
                this.refused = None;
                this.sending = Some(cx.spawn(async move |this, cx| {
                    let refused = sent.await.into_iter().next();
                    this.update(cx, |this, cx| {
                        this.sending = None;
                        this.refused = refused.map(|refusal| refusal.why.into());
                        cx.notify();
                    })
                    .ok();
                }));
                cx.notify();
            }))
    }
}

/// How many people still wait for the message.
fn left(campaign: &Campaign) -> u64 {
    campaign.line.people.saturating_sub(campaign.line.sent)
}

fn held(campaign: &Campaign) -> String {
    let messages = match left(campaign) {
        1 => "1 message".to_string(),
        left => format!("{} messages", count(left)),
    };
    let since = When::at(campaign.state_at).full_date_and_time();
    format!(
        "Meta has been holding {messages} since {since} while it sees how the first people \
         react. This usually takes under an hour."
    )
}

/// `active` says that Meta takes the template again.
fn template_paused(campaign: &Campaign, at: i64, active: bool) -> String {
    let at = When::at(at).full_date_and_time();
    let (not_sent, them) = match left(campaign) {
        1 => ("1 message wasn't sent.".to_string(), "it"),
        left => (format!("{} messages weren't sent.", count(left)), "them"),
    };
    let words = format!(
        "Meta paused the template on {at} because people reported it or didn't read it. \
         {not_sent}"
    );
    if active {
        return words;
    }
    format!("{words} You can send {them} once the template is active again.")
}
