//! The functions of WhatsApp. A button and an agent run the same one, and Postgres decides
//! for both whether the person may.

use std::{pin::Pin, sync::Arc};

use blank_db::Database;
use blank_whatsapp::{Function, Refusal, Right, stops};
use serde_json::Value;

use super::library::files;
use crate::{person::Person, shared::Shared};

/// Work for one person, whether they pressed a button or an agent does it for them.
#[allow(dead_code)]
pub(super) struct Work {
    pub(super) shared: Arc<Shared>,
    pub(super) person: Arc<Person>,
    /// Works as the person.
    pub(super) db: Database,
    pub(super) by: By,
}

impl Work {
    /// The name that goes beside what this person does, as far as it is known.
    pub(super) async fn name(&self) -> Option<String> {
        let people = self.db.people().await.unwrap_or_default();
        let login = self.person.login();
        let me = people.into_iter().find(|person| person.login == login)?;
        me.name.or(me.email)
    }
}

/// Who does the work.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    Hand,
    Agent { turn: i64 },
}

/// How far to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Check everything and say what would happen.
    Check,
    Do,
}

/// What came of a function.
pub(super) enum Came<T> {
    /// What would happen.
    Would(Value),
    /// What it gives, now that it is done.
    Done(T),
}

/// What came of a function, with what a person should know all the same.
pub(super) struct Outcome {
    pub(super) done: Option<Value>,
    pub(super) would: Option<Value>,
    pub(super) warned: Vec<Refusal>,
}

/// What a function answers: what came of it with its warnings, or everything that stands in
/// its way.
pub(super) type Answer<F> = Result<(Came<<F as Function>::Gives>, Vec<Refusal>), Vec<Refusal>>;

/// A function that runs.
type Running<'a> = Pin<Box<dyn Future<Output = Result<Outcome, Vec<Refusal>>> + Send + 'a>>;

/// Every function with the code that runs it. That code checks everything first, and with
/// [`Step::Check`] it stops there.
macro_rules! functions {
    ($($function:ty => $run:path,)*) => {
        /// The functions that run, by name. An agent is told of these and no others.
        pub(super) const RUNS: &[&str] = &[$(<$function as Function>::NAME,)*];

        /// Runs one function for a person: looks whether they may, checks it, and does it. An
        /// agent can name only files it may use.
        pub(super) async fn run(
            work: &Work,
            name: &str,
            with: Value,
            step: Step,
        ) -> Result<Outcome, Vec<Refusal>> {
            files::may_use(work, &with).await?;
            match name {
                $(<$function as Function>::NAME => {
                    // Each is made apart, or all of them together would fill the stack.
                    let run = || -> Running {
                        Box::pin(async move {
                            may::<$function>(work).await?;
                            let with = read::<$function>(with)?;
                            finish::<$function>($run(work, with, step).await)
                        })
                    };
                    run().await
                })*
                _ => Err(refused(format!("There is no function named {name}."))),
            }
        }
    };
}

functions! {
    blank_whatsapp::AskForPayment => super::send::ask_for_payment,
    blank_whatsapp::AskToCall => super::send::ask_to_call,
    blank_whatsapp::AskBlueTick => super::account::blue_tick::ask_blue_tick,
    blank_whatsapp::AskPerson => super::ask_person::ask_person,
    blank_whatsapp::AskProductReview => super::catalog::ask_product_review,
    blank_whatsapp::ChangeCampaign => super::campaigns::change_campaign,
    blank_whatsapp::ChangeMembers => super::groups::change_members,
    blank_whatsapp::ChangeOrder => super::send::change_order,
    blank_whatsapp::ChangePerson => super::send::change_person,
    blank_whatsapp::ChangeTemplate => super::templates::change::change_template,
    blank_whatsapp::CompareTemplates => super::templates::compare::compare_templates,
    blank_whatsapp::DeleteGroup => super::groups::delete_group,
    blank_whatsapp::DeleteTemplate => super::templates::delete::delete_template,
    blank_whatsapp::DeleteTemplateGroup => super::templates::groups::delete_template_group,
    blank_whatsapp::EndCampaign => super::campaigns::end_campaign,
    blank_whatsapp::FindReadyTemplate => super::templates::library::find_ready_template,
    blank_whatsapp::MarkMessage => super::mark::mark_message,
    blank_whatsapp::PublishFlow => super::flows::publish::publish_flow,
    blank_whatsapp::Refund => super::payments::refund,
    blank_whatsapp::RemoveFlow => super::flows::remove::remove_flow,
    blank_whatsapp::RemoveLink => super::links::remove_link,
    blank_whatsapp::RemovePaymentAccount => super::payments::remove_payment_account,
    blank_whatsapp::SaveAdGreeting => super::links::save_ad_greeting,
    blank_whatsapp::SaveCampaign => super::campaigns::save_campaign,
    blank_whatsapp::SaveFlow => super::flows::save::save_flow,
    blank_whatsapp::SaveGroup => super::groups::save_group,
    blank_whatsapp::SaveLink => super::links::save_link,
    blank_whatsapp::SaveNumber => super::save_number::save_number,
    blank_whatsapp::SaveSignupLink => super::links::save_signup_link,
    blank_whatsapp::SaveTemplate => super::templates::save::save_template,
    blank_whatsapp::SaveTemplateGroup => super::templates::groups::save_template_group,
    blank_whatsapp::SendAgain => super::send::send_again,
    blank_whatsapp::SendGroupLink => super::send::send_group_link,
    blank_whatsapp::SendMessage => super::send::send_message,
    blank_whatsapp::SendRest => super::campaigns::send_rest,
    blank_whatsapp::SendTemplate => super::send::send_template,
    blank_whatsapp::SetBusinessDetails => super::catalog::set_business_details,
    blank_whatsapp::SetCalls => super::calls::set_calls,
    blank_whatsapp::SetCatalog => super::catalog::set_catalog,
    blank_whatsapp::SetNewChat => super::links::set_new_chat,
    blank_whatsapp::SetOffers => super::offers::set_offers,
    blank_whatsapp::SetPhoneSystem => super::calls::set_phone_system,
    blank_whatsapp::SetStorage => super::account::storage::set_storage,
    blank_whatsapp::SetUsername => super::account::username::set_username,
    blank_whatsapp::StartCampaign => super::campaigns::start_campaign,
    blank_whatsapp::SubmitTemplate => super::templates::submit::submit_template,
}

fn refused(why: String) -> Vec<Refusal> {
    vec![Refusal::new(why)]
}

/// The refusal for somebody without the right, in the words of every other change.
pub(super) fn not_allowed() -> Vec<Refusal> {
    vec![Refusal::new(blank_db::NOT_ALLOWED)]
}

/// Asks Postgres whether the person has the right the function needs.
async fn may<F: Function>(work: &Work) -> Result<(), Vec<Refusal>> {
    let (table, right) = F::NEEDS;
    let right = match right {
        Right::See => "SELECT",
        Right::Add => "INSERT",
        Right::Change => "UPDATE",
        Right::Delete => "DELETE",
    };
    match work.db.whatsapp_allows(table, right).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(not_allowed()),
        Err(error) => Err(broke(error)),
    }
}

fn read<F: Function>(with: Value) -> Result<F::With, Vec<Refusal>> {
    serde_json::from_value(with).map_err(|error| refused(format!("{}: {error}", F::NAME)))
}

fn finish<F: Function>(answer: Answer<F>) -> Result<Outcome, Vec<Refusal>> {
    let (came, warned) = answer?;
    let (done, would) = match came {
        Came::Done(gives) => {
            let gives = serde_json::to_value(gives).map_err(|error| refused(error.to_string()))?;
            (Some(gives), None)
        }
        Came::Would(would) => (None, Some(would)),
    };
    Ok(Outcome {
        done,
        would,
        warned,
    })
}

/// Goes on when nothing of what was found stops the function, and keeps what only warns.
pub(super) fn nothing_stops(found: Vec<Refusal>) -> Result<Vec<Refusal>, Vec<Refusal>> {
    match stops(&found) {
        true => Err(found),
        false => Ok(found),
    }
}

/// The refusal when the database failed.
pub(super) fn broke(error: anyhow::Error) -> Vec<Refusal> {
    if error
        .downcast_ref::<blank_db::WhatsAppNotAllowed>()
        .is_some()
    {
        return not_allowed();
    }
    tracing::warn!(reason = %format!("{error:#}"), "a function of WhatsApp failed");
    vec![Refusal::new(blank_db::NOT_SAVED)]
}
