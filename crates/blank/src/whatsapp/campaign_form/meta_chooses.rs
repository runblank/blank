//! Who of the audience gets it: everyone, or those that Meta chooses within a budget.

use gpui::{Context, Div};

use super::CampaignForm;

impl CampaignForm {
    /// The section "Who gets it", for an offer when Meta can choose. What is chosen stands in
    /// `written.meta_chooses`.
    pub(super) fn who_gets_it(&self, _cx: &mut Context<Self>) -> Option<Div> {
        None
    }
}
