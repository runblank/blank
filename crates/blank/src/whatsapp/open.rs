//! The view of each place.

use std::rc::Rc;

use gpui::{App, prelude::*};

use super::{
    Frame, Place, Say, account, call, calls, campaign_form, campaigns, catalog, chats, flows,
    groups, insights, links, offers, payments, settings, template_form, template_kinds, templates,
    write,
};
use super::{
    flows::flow_form::{FlowForm, FlowStart},
    frame::AnyPlace,
    links::greeting_form::{GreetingForm, GreetingStart},
};

/// Makes the view of a place.
pub(super) fn view_of(place: &Place, frame: Frame, cx: &mut App) -> Rc<dyn AnyPlace> {
    match place {
        Place::Chats { .. } | Place::ChatWith(_) => {
            Rc::new(cx.new(|cx| chats::ChatsView::new(place.clone(), frame, cx)))
        }
        Place::Missed { campaign, why } => Rc::new(
            cx.new(|cx| chats::missed::MissedView::new(campaign.clone(), why.clone(), frame, cx)),
        ),
        Place::NewChat => Rc::new(cx.new(|cx| chats::new_chat::NewChat::new(frame, cx))),
        Place::ChooseTemplate { chat } => Rc::new(
            cx.new(|cx| write::choose_template::ChooseTemplate::new(chat.clone(), frame, cx)),
        ),
        Place::Say { chat, what } => {
            Rc::new(cx.new(|cx| write::say::SayDialog::new(chat.clone(), *what, frame, cx)))
        }
        Place::Templates => Rc::new(cx.new(|cx| templates::TemplatesView::new(frame, cx))),
        Place::Template { template } => {
            Rc::new(cx.new(|cx| templates::panel::TemplatePanel::new(template.clone(), frame, cx)))
        }
        Place::TemplateForm { start } => {
            Rc::new(cx.new(|cx| template_form::TemplateForm::new(start.clone(), frame, cx)))
        }
        Place::TemplateLibrary => {
            Rc::new(cx.new(|cx| template_form::library::TemplateLibrary::new(frame, cx)))
        }
        Place::ReadyTemplate { name } => {
            Rc::new(cx.new(|cx| template_form::ready::ReadyTemplate::new(name.clone(), frame, cx)))
        }
        Place::UseReady { name } => {
            Rc::new(cx.new(|cx| template_form::use_ready::UseReady::new(name.clone(), frame, cx)))
        }
        Place::TemplateGroups => {
            Rc::new(cx.new(|cx| template_kinds::groups::TemplateGroups::new(frame, cx)))
        }
        Place::TemplateGroup { name } => {
            Rc::new(cx.new(|cx| template_kinds::group::TemplateGroup::new(name.clone(), frame, cx)))
        }
        Place::TemplateGroupForm { group, templates } => Rc::new(cx.new(|cx| {
            let (group, templates) = (group.clone(), templates.clone());
            template_kinds::group_form::TemplateGroupForm::new(group, templates, frame, cx)
        })),
        Place::CompareTemplates { first, second } => Rc::new(cx.new(|cx| {
            template_kinds::compare::CompareTemplates::new(first.clone(), second.clone(), frame, cx)
        })),
        Place::Campaigns | Place::CampaignsIn(_) => {
            Rc::new(cx.new(|cx| campaigns::CampaignsView::new(place, frame, cx)))
        }
        Place::Campaign { campaign } => {
            Rc::new(cx.new(|cx| campaigns::panel::CampaignPanel::new(campaign.clone(), frame, cx)))
        }
        Place::CampaignForm { start } => {
            Rc::new(cx.new(|cx| campaign_form::CampaignForm::new(start.clone(), frame, cx)))
        }
        Place::Audience => Rc::new(cx.new(|cx| campaign_form::audience::Audience::new(frame, cx))),
        Place::Offers => Rc::new(cx.new(|cx| offers::OffersView::new(frame, cx))),
        Place::TemplateResults { template } => {
            Rc::new(cx.new(|cx| offers::results::TemplateResults::new(template.clone(), frame, cx)))
        }
        Place::HighestPrice { template } => Rc::new(
            cx.new(|cx| offers::highest_price::HighestPrice::new(template.clone(), frame, cx)),
        ),
        Place::PriceAgreement => {
            Rc::new(cx.new(|cx| offers::agreement::PriceAgreement::new(frame, cx)))
        }
        Place::SignUpLink { name } => {
            Rc::new(cx.new(|cx| offers::sign_up::SignUpPanel::new(name.clone(), frame, cx)))
        }
        Place::SignUpForm { link } => {
            Rc::new(cx.new(|cx| offers::sign_up_form::SignUpForm::new(link.clone(), frame, cx)))
        }
        Place::Links { part } => Rc::new(cx.new(|cx| links::LinksView::new(*part, frame, cx))),
        Place::Link { name } => {
            Rc::new(cx.new(|cx| links::link::LinkPanel::new(name.clone(), frame, cx)))
        }
        Place::LinkForm { link } => {
            Rc::new(cx.new(|cx| links::link_form::LinkForm::new(link.clone(), frame, cx)))
        }
        Place::Greeting { name } => {
            Rc::new(cx.new(|cx| links::greeting::GreetingPanel::new(name.clone(), frame, cx)))
        }
        Place::GreetingForm { greeting } => {
            let start = greeting.clone();
            let start = start.map_or(GreetingStart::New, GreetingStart::Edit);
            Rc::new(cx.new(|cx| GreetingForm::new(start, frame, cx)))
        }
        Place::CopyGreeting { greeting } => {
            let start = GreetingStart::Copy(greeting.clone());
            Rc::new(cx.new(|cx| GreetingForm::new(start, frame, cx)))
        }
        Place::NewChats { number } => {
            Rc::new(cx.new(|cx| links::new_chats::NewChats::new(number.clone(), frame, cx)))
        }
        Place::Numbers => Rc::new(cx.new(|cx| settings::Numbers::new(frame, cx))),
        Place::Connect { again } => {
            Rc::new(cx.new(|cx| settings::connect::ConnectView::new(again.clone(), frame, cx)))
        }
        Place::MoveNumber { number } => {
            Rc::new(cx.new(|cx| settings::move_number::MoveNumber::new(number.clone(), frame, cx)))
        }
        Place::Profile { number } => {
            Rc::new(cx.new(|cx| settings::profile::ProfileView::new(number.clone(), frame, cx)))
        }
        Place::Blocked { number } => {
            Rc::new(cx.new(|cx| settings::blocked::BlockedView::new(number.clone(), frame, cx)))
        }
        Place::Calls => Rc::new(cx.new(|cx| calls::CallsView::new(frame, cx))),
        Place::CallSettings { number } => {
            Rc::new(cx.new(|cx| calls::call_settings::CallSettings::new(number.clone(), frame, cx)))
        }
        Place::PhoneSystem { number } => {
            Rc::new(cx.new(|cx| calls::phone_system::PhoneSystem::new(number.clone(), frame, cx)))
        }
        Place::AskToCall { chat } => {
            Rc::new(cx.new(|cx| call::ask_to_call::AskToCall::new(chat.clone(), frame, cx)))
        }
        Place::Flows => Rc::new(cx.new(|cx| flows::FlowsView::new(frame, cx))),
        Place::Flow { flow } => {
            Rc::new(cx.new(|cx| flows::panel::FlowPanel::new(flow.clone(), frame, cx)))
        }
        Place::FlowForm { flow } => {
            let start = flow.clone().map_or(FlowStart::New, FlowStart::Edit);
            Rc::new(cx.new(|cx| FlowForm::new(start, frame, cx)))
        }
        Place::CopyFlow { flow } => {
            let start = FlowStart::Copy(flow.clone());
            Rc::new(cx.new(|cx| FlowForm::new(start, frame, cx)))
        }
        Place::SendFlow { chat } => {
            Rc::new(cx.new(|cx| flows::send_flow::SendFlow::new(chat.clone(), frame, cx)))
        }
        Place::Catalog => Rc::new(cx.new(|cx| catalog::CatalogView::new(frame, cx))),
        Place::Product { code } => {
            Rc::new(cx.new(|cx| catalog::product::ProductPanel::new(code.clone(), frame, cx)))
        }
        Place::CatalogSetup => Rc::new(cx.new(|cx| catalog::setup::CatalogSetup::new(frame, cx))),
        Place::BusinessDetails => {
            Rc::new(cx.new(|cx| catalog::business::BusinessDetails::new(frame, cx)))
        }
        Place::Show { chat, what } => {
            let what = Say::Show(*what);
            Rc::new(cx.new(|cx| write::say::SayDialog::new(chat.clone(), what, frame, cx)))
        }
        Place::Payments => Rc::new(cx.new(|cx| payments::PaymentsView::new(frame, cx))),
        Place::AddPayments => Rc::new(cx.new(|cx| payments::add::AddPayments::new(frame, cx))),
        Place::AskForPayment { chat, order } => {
            Rc::new(cx.new(|cx| {
                payments::ask::AskForPayment::new(chat.clone(), order.clone(), frame, cx)
            }))
        }
        Place::UpdateOrder { order } => {
            Rc::new(cx.new(|cx| payments::update_order::UpdateOrder::new(order.clone(), frame, cx)))
        }
        Place::GroupInfo { group } => {
            Rc::new(cx.new(|cx| groups::info::GroupInfo::new(group.clone(), frame, cx)))
        }
        Place::GroupForm { group } => {
            Rc::new(cx.new(|cx| groups::group_form::GroupForm::new(group.clone(), frame, cx)))
        }
        Place::SendGroupLink { group } => {
            Rc::new(cx.new(|cx| groups::send_link::SendGroupLink::new(group.clone(), frame, cx)))
        }
        Place::AccountAtMeta => Rc::new(cx.new(|cx| account::AccountView::new(frame, cx))),
        Place::BlueTick { number } => {
            Rc::new(cx.new(|cx| account::blue_tick::BlueTick::new(number.clone(), frame, cx)))
        }
        Place::Username { number } => {
            Rc::new(cx.new(|cx| account::username::UsernameView::new(number.clone(), frame, cx)))
        }
        Place::PinAndStorage { number } => Rc::new(
            cx.new(|cx| account::pin_and_storage::PinAndStorage::new(number.clone(), frame, cx)),
        ),
        Place::Insights { part } => {
            Rc::new(cx.new(|cx| insights::InsightsView::new(*part, frame, cx)))
        }
    }
}
