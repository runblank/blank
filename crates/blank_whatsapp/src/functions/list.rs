//! All functions of the library in one list.

use crate::{Function, Reach, Right, Shape};

use super::*;

/// One function as the list knows it.
#[derive(Clone, Copy, Debug)]
pub struct Listed {
    pub name: &'static str,
    pub reach: Reach,
    pub needs: (&'static str, Right),
    /// What it takes, without the fields that are named.
    pub takes: fn(&[&str]) -> Shape,
}

const fn listed<F: Function>() -> Listed {
    Listed {
        name: F::NAME,
        reach: F::REACH,
        needs: F::NEEDS,
        takes: Shape::of::<F::With>,
    }
}

/// Every function, in the order of the library.
pub const FUNCTIONS: [Listed; 46] = [
    listed::<SendMessage>(),
    listed::<SendTemplate>(),
    listed::<SendAgain>(),
    listed::<MarkMessage>(),
    listed::<ChangePerson>(),
    listed::<FindReadyTemplate>(),
    listed::<SaveTemplate>(),
    listed::<SubmitTemplate>(),
    listed::<ChangeTemplate>(),
    listed::<DeleteTemplate>(),
    listed::<CompareTemplates>(),
    listed::<SaveTemplateGroup>(),
    listed::<DeleteTemplateGroup>(),
    listed::<SaveCampaign>(),
    listed::<StartCampaign>(),
    listed::<ChangeCampaign>(),
    listed::<EndCampaign>(),
    listed::<SendRest>(),
    listed::<SetOffers>(),
    listed::<AskToCall>(),
    listed::<SetCalls>(),
    listed::<SetPhoneSystem>(),
    listed::<SaveFlow>(),
    listed::<PublishFlow>(),
    listed::<RemoveFlow>(),
    listed::<SaveGroup>(),
    listed::<SendGroupLink>(),
    listed::<ChangeMembers>(),
    listed::<DeleteGroup>(),
    listed::<SetCatalog>(),
    listed::<AskForPayment>(),
    listed::<ChangeOrder>(),
    listed::<Refund>(),
    listed::<AskProductReview>(),
    listed::<RemovePaymentAccount>(),
    listed::<SetBusinessDetails>(),
    listed::<SaveLink>(),
    listed::<SetNewChat>(),
    listed::<SaveAdGreeting>(),
    listed::<SaveSignupLink>(),
    listed::<RemoveLink>(),
    listed::<SaveNumber>(),
    listed::<SetUsername>(),
    listed::<AskBlueTick>(),
    listed::<SetStorage>(),
    listed::<AskPerson>(),
];

/// The function with this name.
pub fn function(name: &str) -> Option<&'static Listed> {
    FUNCTIONS.iter().find(|listed| listed.name == name)
}
