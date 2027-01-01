//! What can be done with the template of a panel: its buttons.

use blank_protocol::whatsapp::{TemplateFound, TemplateState};
use gpui::{App, Context};

use super::TemplatePanel;
use crate::whatsapp::{
    CampaignStart, Place, TemplateKey, TemplateStart,
    parts::{SidePanel, Trouble},
};

/// The name and the language of a template.
pub(super) fn key_of(found: &TemplateFound) -> TemplateKey {
    TemplateKey {
        name: found.template.name.clone(),
        language: found.template.language.clone(),
    }
}

impl TemplatePanel {
    /// Adds the buttons to the panel.
    pub(super) fn actions(
        &self,
        found: &TemplateFound,
        mut panel: SidePanel,
        cx: &mut Context<Self>,
    ) -> SidePanel {
        let key = key_of(found);
        let opens = |id, words, place| self.frame.opens(id, words, place).plain();
        if found.state == TemplateState::Active {
            let start = CampaignStart::Template(key.clone());
            let campaign = opens(
                "template-campaign",
                "New campaign",
                Place::CampaignForm { start },
            );
            panel = panel.action(campaign.disabled(self.is_stopped(cx)));
        }
        match found.state {
            TemplateState::InReview | TemplateState::Disabled | TemplateState::Archived => {}
            _ => {
                let start = TemplateStart::Edit(key.clone());
                let edit = opens("template-edit", "Edit", Place::TemplateForm { start });
                panel = panel.action(edit.disabled(found.edit_lock.is_some()));
            }
        }
        let start = TemplateStart::Copy(key);
        let copy = opens("template-copy", "Duplicate", Place::TemplateForm { start });
        panel.action(copy.disabled(self.is_full))
    }

    /// Whether Meta lets no campaign go out now.
    fn is_stopped(&self, cx: &App) -> bool {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        standing.and_then(Trouble::of_account).is_some()
    }
}
