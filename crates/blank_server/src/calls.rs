//! The calls the server answers.

use std::sync::Arc;

use blank_core::SheetRef;
use blank_db::{Database, DecisionOutcome, Outcome, WhatsAppDecision};
use blank_protocol::{
    Ask, BoardOf, CalendarOf, Decided, Decision, Failure, Halt, Lists, Method, Nothing, Notice,
    PictureAnswer, PreviewChange, RowsOf, SetupPreview, SheetFound, SignInCode, SignInRedirect,
    TimelineOf, TodayRows, call, code,
};
use serde_json::Value;

use blank_protocol::{
    ChangeRef, Changed, Choice, HandChange, Options, OptionsOf, RowOf, RowValues,
};

use crate::{
    pass::Role,
    shared::{Caller, Shared},
    turns,
    whatsapp::library::today,
};
use blank_protocol::{Act, Values, ValuesOf};
use blank_protocol::{PageFound, PageRef, Pages};

/// The calls only the owner of a workspace may make on a machine.
const OWNER_ONLY: [&str; 11] = [
    call::Backups::NAME,
    call::SetBackupHour::NAME,
    call::Export::NAME,
    call::Team::NAME,
    call::PickAi::NAME,
    call::SetUp::NAME,
    call::StopSetUp::NAME,
    call::SetAi::NAME,
    call::AiCameBack::NAME,
    call::AiCodeSubmit::NAME,
    call::Holds::NAME,
];

/// Whether only the owner may make this call.
fn owner_only(method: &str) -> bool {
    OWNER_ONLY.contains(&method)
}

/// Whether this call signs in to Blank itself, which only the app's own server knows.
fn signs_in(method: &str) -> bool {
    matches!(
        method,
        call::SignInBegin::NAME
            | call::SignInFinish::NAME
            | call::SignOut::NAME
            | call::AccountToken::NAME
            | call::AccountHandOver::NAME
    )
}

/// Answers one call.
pub(crate) async fn answer(
    shared: &Arc<Shared>,
    caller: Caller,
    method: &str,
    params: Value,
) -> Result<Value, Failure> {
    if shared.refuses(method) {
        return Err(Failure::new(
            code::NOT_SIGNED_IN,
            "Sign in to Blank first.".to_string(),
        ));
    }
    if shared.on_machine() {
        if signs_in(method) {
            return Err(Failure::new(
                code::UNKNOWN_METHOD,
                format!("There is no call named {method}."),
            ));
        }
        let owner = match &caller.person {
            Some(person) => person.is_owner(),
            None => caller
                .claims
                .as_ref()
                .is_some_and(|claims| claims.role == Role::Admin),
        };
        if owner_only(method) && !owner {
            return Err(Failure::new(
                code::NOT_YOURS,
                "Only the owner can do this.".to_string(),
            ));
        }
    }
    if shared.is_moving() && changes_business(method) {
        return Err(Failure::new(
            code::FAILED,
            "Your business is moving to Cloud. Try again in a moment.".to_string(),
        ));
    }
    if crate::mail::is_call(method) {
        return crate::mail::answer(shared, caller, method, params).await;
    }
    if crate::whatsapp::is_call(method) {
        return crate::whatsapp::answer(shared, caller, method, params).await;
    }
    if crate::scheduled::is_call(method) {
        return crate::scheduled::answer(shared, caller, method, params).await;
    }
    match method {
        name if name == call::Team::NAME => {
            reply::<call::Team, _, _>(params, |asked: blank_protocol::TeamAsk| async move {
                shared.set_team(&asked.emails).await?;
                Ok(Nothing {})
            })
            .await
        }
        name if name == call::Status::NAME => {
            reply::<call::Status, _, _>(params, |_: Nothing| async move {
                Ok(shared.status_for(caller.person.as_deref(), caller.claims.as_ref()))
            })
            .await
        }
        name if name == call::Ais::NAME => {
            reply::<call::Ais, _, _>(params, |_: Nothing| async move { Ok(shared.ais()) }).await
        }
        name if name == call::PickAi::NAME => {
            reply::<call::PickAi, _, _>(params, |asked: blank_protocol::AiPick| async move {
                let _ = shared.pick(&asked.adapter)?;
                Ok(shared.status_for(caller.person.as_deref(), caller.claims.as_ref()))
            })
            .await
        }
        name if name == call::Look::NAME => {
            reply::<call::Look, _, _>(params, |_: Nothing| async move {
                shared.look_again().await;
                Ok(shared.status_for(caller.person.as_deref(), caller.claims.as_ref()))
            })
            .await
        }
        name if name == call::Picture::NAME => {
            reply::<call::Picture, _, _>(params, |answer: PictureAnswer| async move {
                if let Some(person) = &caller.person {
                    person.picture_answer(answer);
                }
                Ok(Nothing {})
            })
            .await
        }
        name if name == call::SignInBegin::NAME => {
            reply::<call::SignInBegin, _, _>(params, |asked: SignInRedirect| async move {
                shared.sign_in_begin(asked.redirect).await
            })
            .await
        }
        name if name == call::SignInFinish::NAME => {
            reply::<call::SignInFinish, _, _>(params, |asked: SignInCode| async move {
                shared.sign_in_finish(asked).await
            })
            .await
        }
        name if name == call::SignOut::NAME => {
            reply::<call::SignOut, _, _>(
                params,
                |_: Nothing| async move { shared.sign_out().await },
            )
            .await
        }
        name if name == call::AccountToken::NAME => {
            reply::<call::AccountToken, _, _>(params, |_: Nothing| async move {
                shared.account_token().await
            })
            .await
        }
        name if name == call::AccountHandOver::NAME => {
            reply::<call::AccountHandOver, _, _>(params, |_: Nothing| async move {
                shared.account_hand_over()
            })
            .await
        }
        name if name == call::Today::NAME => {
            reply::<call::Today, _, _>(params, |_: Nothing| async move {
                let db = open(&caller)?;
                let items = db.today().await.map_err(failed)?;
                // The day is one line of the title: Today is shown without it.
                let (day, date) = match db.day_and_date().await {
                    Ok((day, date)) => {
                        shared.told_day(&day);
                        (Some(day), Some(date))
                    }
                    Err(error) => {
                        tracing::warn!(reason = %format!("{error:#}"), "the day could not be read");
                        (None, None)
                    }
                };
                Ok(TodayRows {
                    day,
                    date,
                    time_zone: Some(db.time_zone().to_string()),
                    items,
                    scheduled: db.scheduled_count().await.map_err(failed)?,
                })
            })
            .await
        }
        name if name == call::SetupPreview::NAME => {
            reply::<call::SetupPreview, _, _>(params, |_: Nothing| async move {
                let admin = match &caller.person {
                    Some(person) => person.admin(),
                    None => caller
                        .claims
                        .as_ref()
                        .is_some_and(|claims| claims.role == Role::Admin),
                };
                if !admin {
                    return Err(Failure::new(
                        code::NOT_YOURS,
                        "Only the workspace's admin can do this.".to_string(),
                    ));
                }
                let waiting = open(&caller)?.setup_waiting().await.map_err(failed)?;
                let rows = waiting.iter().map(|waiting| waiting.id).collect();
                let examples = waiting
                    .iter()
                    .rev()
                    .find_map(|waiting| waiting.examples.clone());
                let changes = waiting
                    .into_iter()
                    .map(|waiting| PreviewChange {
                        title: waiting.title,
                        up: waiting.up,
                        down: waiting.down,
                        rows: waiting.rows,
                    })
                    .collect();
                Ok(SetupPreview {
                    rows,
                    changes,
                    examples,
                })
            })
            .await
        }
        name if name == call::Lists::NAME => {
            reply::<call::Lists, _, _>(params, |_: Nothing| async move {
                let db = open(&caller)?;
                let (lists, may_arrange) = tokio::join!(db.lists(), db.may_arrange_sidebar());
                Ok(Lists {
                    lists: lists.map_err(failed)?,
                    may_arrange: may_arrange.map_err(failed)?,
                })
            })
            .await
        }
        name if name == call::Rows::NAME => {
            reply::<call::Rows, _, _>(params, |asked: RowsOf| async move {
                let db = open(&caller)?;
                if asked.sort.is_none() && asked.search.is_none() && asked.filters.is_empty() {
                    db.list_page(asked.list, asked.scope, asked.limit, asked.offset)
                        .await
                        .map_err(failed)
                } else {
                    db.find_list_page(blank_db::ListFind {
                        list: asked.list,
                        scope: asked.scope,
                        limit: asked.limit,
                        offset: asked.offset,
                        sort: asked.sort,
                        search: asked.search,
                        filters: asked.filters,
                    })
                    .await
                    .map_err(find_failed)
                }
            })
            .await
        }
        name if name == call::Board::NAME => {
            reply::<call::Board, _, _>(params, |asked: BoardOf| async move {
                open(&caller)?
                    .board(blank_db::BoardNarrow {
                        list: asked.list,
                        scope: asked.scope,
                        search: asked.search,
                        filters: asked.filters,
                        showing: asked
                            .showing
                            .into_iter()
                            .map(|column| blank_db::BoardColumnAsk {
                                column: column.column,
                                count: column.count,
                            })
                            .collect(),
                        include: asked.include,
                        more: asked.more.map(|more| blank_db::BoardColumnMore {
                            column: more.column,
                            offset: more.offset,
                            limit: more.limit,
                        }),
                    })
                    .await
                    .map_err(find_failed)
            })
            .await
        }
        name if name == call::Timeline::NAME => {
            reply::<call::Timeline, _, _>(params, |asked: TimelineOf| async move {
                open(&caller)?
                    .timeline(
                        blank_db::ListNarrow {
                            list: asked.list,
                            scope: asked.scope,
                            search: asked.search,
                            filters: asked.filters,
                        },
                        asked.first_day,
                        asked.last_day,
                        asked.offset,
                    )
                    .await
                    .map_err(find_failed)
            })
            .await
        }
        name if name == call::Calendar::NAME => {
            reply::<call::Calendar, _, _>(params, |asked: CalendarOf| async move {
                open(&caller)?
                    .calendar(
                        blank_db::CalendarNarrow {
                            list: asked.list,
                            scope: asked.scope,
                            search: asked.search,
                            filters: asked.filters,
                            showing: asked
                                .showing
                                .into_iter()
                                .map(|show| blank_db::CalendarDayAsk {
                                    day: show.day,
                                    count: show.count,
                                })
                                .collect(),
                            include: asked.include,
                            more: asked.more.map(|more| blank_db::CalendarDayMore {
                                day: more.day,
                                offset: more.offset,
                                limit: more.limit,
                            }),
                        },
                        asked.first_day,
                        asked.last_day,
                    )
                    .await
                    .map_err(find_failed)
            })
            .await
        }
        name if name == call::Sheet::NAME => {
            reply::<call::Sheet, _, _>(params, |at: SheetRef| async move {
                let sheet = open(&caller)?
                    .sheet(at.kind, at.key)
                    .await
                    .map_err(failed)?;
                let sheet = if shared.on_machine() {
                    sheet.map(|mut sheet| {
                        crate::files_web::mark_missing_on_machine(&mut sheet);
                        sheet
                    })
                } else {
                    sheet
                };
                Ok(SheetFound { sheet })
            })
            .await
        }
        name if name == call::Pages::NAME => {
            reply::<call::Pages, _, _>(params, |_: Nothing| async move {
                let pages = open(&caller)?.pages().await.map_err(failed)?;
                Ok(Pages { pages })
            })
            .await
        }
        name if name == call::Page::NAME => {
            reply::<call::Page, _, _>(params, |at: PageRef| async move {
                let page = open(&caller)?.page(at.page).await.map_err(failed)?;
                Ok(PageFound { page })
            })
            .await
        }
        name if name == call::Approve::NAME => {
            reply::<call::Approve, _, _>(params, |decision: Decision| async move {
                let id = decision.proposal;
                let db = open(&caller)?;
                let login = db.person().to_string();
                let timed = match crate::scheduled::approve(shared, &db, id).await {
                    Ok(None) => None,
                    Ok(Some((outcome, at))) => Some((Ok(outcome), at)),
                    Err(error) => Some((Err(error), None)),
                };
                if let Some((outcome, at)) = timed {
                    let answer = decided(shared, "approve", id, outcome).await?;
                    return Ok(Decided { at, ..answer });
                }
                let decision = WhatsAppDecision::Approve;
                let outcome = match today::decide(shared, &caller, &db, id, decision).await {
                    Ok(None) => db.approve_proposal(id, login).await,
                    Ok(Some(outcome)) => Ok(outcome),
                    Err(error) => Err(error),
                };
                decided(shared, "approve", id, outcome).await
            })
            .await
        }
        name if name == call::Undo::NAME => {
            reply::<call::Undo, _, _>(params, |decision: Decision| async move {
                let id = decision.proposal;
                let db = open(&caller)?;
                let login = db.person().to_string();
                let decision = WhatsAppDecision::Undo;
                let outcome =
                    match crate::scheduled::undo(shared, caller.person.as_ref(), &db, id).await {
                        Ok(None) => today::decide(shared, &caller, &db, id, decision).await,
                        taken => taken,
                    };
                let outcome = match outcome {
                    Ok(None) => db.undo_proposal(id, login).await,
                    Ok(Some(outcome)) => Ok(outcome),
                    Err(error) => Err(error),
                };
                let mut answer = decided(shared, "undo", id, outcome).await;
                if let Ok(answer) = &mut answer
                    && !answer.done
                    && let Some(why) = crate::scheduled::why_not_undone(&db, id).await
                {
                    answer.refusal = Some(why);
                }
                crate::scheduled::tell(shared, db.person(), Notice::Scheduled);
                answer
            })
            .await
        }
        name if name == call::Withdraw::NAME => {
            reply::<call::Withdraw, _, _>(params, |decision: Decision| async move {
                let id = decision.proposal;
                let db = open(&caller)?;
                let person = db.person().to_string();
                let outcome = db.withdraw_proposal(id, person).await;
                let answer = decided(shared, "withdraw", id, outcome).await;
                crate::scheduled::tell(shared, db.person(), Notice::Scheduled);
                answer
            })
            .await
        }
        name if name == call::Row::NAME => {
            reply::<call::Row, _, _>(params, |asked: RowOf| async move {
                let values = open(&caller)?
                    .row(asked.from, asked.row)
                    .await
                    .map_err(failed)?;
                Ok(RowValues { values })
            })
            .await
        }
        name if name == call::Options::NAME => {
            reply::<call::Options, _, _>(params, |asked: OptionsOf| async move {
                let offered = open(&caller)?
                    .options(
                        asked.from,
                        asked.table,
                        asked.column,
                        asked.search,
                        asked.limit,
                    )
                    .await
                    .map_err(failed)?;
                let options = offered
                    .options
                    .into_iter()
                    .map(|choice| Choice {
                        key: choice.key,
                        label: choice.label,
                    })
                    .collect();
                Ok(Options {
                    options,
                    more: offered.more,
                })
            })
            .await
        }
        name if name == call::Change::NAME => {
            reply::<call::Change, _, _>(params, |asked: HandChange| async move {
                let outcome = open(&caller)?.change(asked.from, asked.changes).await;
                let result = match outcome {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::error!(call = "change", "a hand change could not be carried out");
                        return Err(failed(error));
                    }
                };
                if result.done {
                    shared.recheck_people().await;
                    shared.tell(Notice::Changed);
                } else {
                    tracing::warn!(
                        call = "change",
                        kind = result.kind,
                        "the workspace refused a hand change"
                    );
                }
                Ok(Changed {
                    done: result.done,
                    refusal: result.refusal,
                    change: result.change,
                    said: None,
                })
            })
            .await
        }
        name if name == call::UndoChange::NAME => {
            reply::<call::UndoChange, _, _>(params, |asked: ChangeRef| async move {
                let id = asked.change;
                let outcome = open(&caller)?.undo_change(id).await;
                let result = match outcome {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::error!(
                            call = "undo_change",
                            id,
                            "a hand change could not be taken back"
                        );
                        return Err(failed(error));
                    }
                };
                if result.done {
                    shared.recheck_people().await;
                    shared.tell(Notice::Changed);
                } else {
                    tracing::warn!(
                        call = "undo_change",
                        id,
                        kind = result.kind,
                        "the workspace refused to take a hand change back"
                    );
                }
                Ok(Changed {
                    done: result.done,
                    refusal: result.refusal,
                    change: result.change,
                    said: None,
                })
            })
            .await
        }
        name if name == call::Act::NAME => {
            reply::<call::Act, _, _>(params, |asked: Act| async move {
                let outcome = open(&caller)?.act(asked.from, asked.act, asked.input).await;
                let result = match outcome {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::error!(call = "act", "an action could not be carried out");
                        return Err(failed(error));
                    }
                };
                if result.done {
                    shared.recheck_people().await;
                    shared.tell(Notice::Changed);
                } else {
                    tracing::warn!(
                        call = "act",
                        kind = result.kind,
                        "the workspace refused an action"
                    );
                }
                Ok(Changed {
                    done: result.done,
                    refusal: result.refusal,
                    change: result.change,
                    said: result.said,
                })
            })
            .await
        }
        name if name == call::Arrange::NAME => {
            reply::<call::Arrange, _, _>(params, |asked: blank_protocol::Arrange| async move {
                let list = asked.list;
                let outcome = open(&caller)?
                    .arrange(list.clone(), asked.look)
                    .await
                    .map_err(failed)?;
                if outcome.done {
                    shared.tell(Notice::Changed);
                } else {
                    tracing::warn!(
                        list = %list,
                        kind = outcome.kind,
                        "the workspace refused to arrange a list"
                    );
                }
                Ok(blank_protocol::Arranged {
                    done: outcome.done,
                    refusal: outcome.refusal,
                })
            })
            .await
        }
        name if name == call::MoveInSidebar::NAME => {
            reply::<call::MoveInSidebar, _, _>(params, |asked| async move {
                let moved = open(&caller)?
                    .move_in_sidebar(asked.what, asked.group, asked.before)
                    .await
                    .map_err(failed)?;
                if moved.changed {
                    shared.tell(Notice::Changed);
                }
                Ok(blank_protocol::Arranged {
                    done: moved.done,
                    refusal: moved.refusal,
                })
            })
            .await
        }
        name if name == call::Values::NAME => {
            reply::<call::Values, _, _>(params, |asked: ValuesOf| async move {
                let found = open(&caller)?
                    .column_values(asked.list, asked.column, asked.scope, asked.limit)
                    .await
                    .map_err(find_failed)?;
                Ok(Values {
                    values: found.values,
                    more: found.more,
                })
            })
            .await
        }
        name if name == call::History::NAME => {
            reply::<call::History, _, _>(params, |asked: blank_protocol::HistoryOf| async move {
                open(&caller)?
                    .history(asked.from, asked.row, asked.limit, asked.offset)
                    .await
                    .map_err(failed)
            })
            .await
        }
        name if name == call::Say::NAME => {
            reply::<call::Say, _, _>(params, |ask: Ask| async move {
                if caller
                    .person
                    .as_ref()
                    .is_some_and(|person| !person.ai_allowed())
                {
                    return Err(Failure::new(
                        code::INVALID_PARAMS,
                        "You can't ask the AI in this workspace.".to_string(),
                    ));
                }
                let db = open(&caller)?;
                let Some(person) = caller.person.as_ref() else {
                    return Err(Failure::new(
                        code::NOT_OPEN,
                        "The workspace is not open.".to_string(),
                    ));
                };
                turns::say(shared, person, &db, ask).await
            })
            .await
        }
        name if name == call::Stop::NAME => {
            reply::<call::Stop, _, _>(params, |halt: Halt| async move {
                let db = open(&caller)?;
                let Some(person) = caller.person.as_ref() else {
                    return Err(Failure::new(
                        code::NOT_OPEN,
                        "The workspace is not open.".to_string(),
                    ));
                };
                turns::stop(shared, person, &db, halt.turn).await
            })
            .await
        }
        name if name == call::AiCameBack::NAME => {
            reply::<call::AiCameBack, _, _>(params, |asked: blank_protocol::AiBack| async move {
                shared.ai_came_back(&asked.target)?;
                Ok(Nothing {})
            })
            .await
        }
        name if name == call::AiCodeSubmit::NAME => {
            reply::<call::AiCodeSubmit, _, _>(params, |asked: blank_protocol::AiCode| async move {
                shared.ai_code(&asked.code)?;
                Ok(Nothing {})
            })
            .await
        }
        name if name == call::SetUp::NAME => {
            reply::<call::SetUp, _, _>(params, |_: Nothing| async move {
                let _ = shared.set_up();
                Ok(shared.status_for(caller.person.as_deref(), caller.claims.as_ref()))
            })
            .await
        }
        name if name == call::StopSetUp::NAME => {
            let shared = Arc::clone(shared);
            reply::<call::StopSetUp, _, _>(params, |_: Nothing| async move {
                let stopping = shared.clone();
                tokio::task::spawn_blocking(move || stopping.stop_set_up())
                    .await
                    .map_err(|_| {
                        Failure::new(code::FAILED, "The set-up could not be stopped.".to_string())
                    })?;
                Ok(shared.status_for(caller.person.as_deref(), caller.claims.as_ref()))
            })
            .await
        }
        name if name == call::Settings::NAME => {
            reply::<call::Settings, _, _>(params, |_: Nothing| async move {
                let db = open(&caller)?;
                let agent = shared.agent();
                let choice = db.ai_choice(&agent).await.map_err(failed)?;
                let offered = ai_choices(agent).await?;
                Ok(settings_of(choice, offered))
            })
            .await
        }
        name if name == call::SetAi::NAME => {
            reply::<call::SetAi, _, _>(params, |choice: blank_core::AiChoice| async move {
                let agent = shared.agent();
                let offered = ai_choices(agent.clone()).await?;
                if let Some(model) = &choice.model
                    && !offered.models.iter().any(|known| &known.id == model)
                {
                    return Err(Failure::new(
                        code::INVALID_PARAMS,
                        "That model is not one this AI offers.".to_string(),
                    ));
                }
                if let Some(effort) = &choice.effort
                    && !offered.efforts.iter().any(|known| &known.id == effort)
                {
                    return Err(Failure::new(
                        code::INVALID_PARAMS,
                        "That effort is not one this AI offers.".to_string(),
                    ));
                }
                let db = open(&caller)?;
                let kept = db.set_ai_choice(&agent, choice).await.map_err(failed)?;
                tracing::info!(
                    model = kept.model.as_deref().unwrap_or("none"),
                    effort = kept.effort.as_deref().unwrap_or("none"),
                    "the AI choice is kept"
                );
                Ok(settings_of(kept, offered))
            })
            .await
        }
        name if name == call::Backups::NAME => {
            reply::<call::Backups, _, _>(params, |_: Nothing| async move {
                let backups = copy_job(shared, call::Backups::NAME)?;
                Ok(blank_protocol::BackupsState {
                    hour: open(&caller)?.backup_hour().await.map_err(failed)?,
                    last: backups.last_made_at(),
                })
            })
            .await
        }
        name if name == call::SetBackupHour::NAME => {
            reply::<call::SetBackupHour, _, _>(
                params,
                |asked: blank_protocol::BackupHour| async move {
                    let backups = copy_job(shared, call::SetBackupHour::NAME)?;
                    if asked.hour.is_some_and(|hour| hour > 23) {
                        return Err(Failure::new(
                            code::INVALID_PARAMS,
                            "The hour must be from 0 to 23.".to_string(),
                        ));
                    }
                    let hour = open(&caller)?
                        .set_backup_hour(asked.hour)
                        .await
                        .map_err(failed)?;
                    backups.wake_schedule();
                    Ok(blank_protocol::BackupsState {
                        hour,
                        last: backups.last_made_at(),
                    })
                },
            )
            .await
        }
        name if name == call::Export::NAME => {
            reply::<call::Export, _, _>(params, |_: Nothing| async move {
                copy_job(shared, call::Export::NAME)?
                    .request_export()
                    .await
                    .map_err(|why| Failure::new(code::FAILED, why))
            })
            .await
        }
        name if name == call::Holds::NAME => {
            reply::<call::Holds, _, _>(params, |_: Nothing| async move {
                let db = open(&caller)?;
                crate::packing::holds(shared, &db).await
            })
            .await
        }
        name if name == call::PackUp::NAME => {
            if shared.on_machine() {
                return Err(Failure::new(
                    code::UNKNOWN_METHOD,
                    format!("There is no call named {method}."),
                ));
            }
            reply::<call::PackUp, _, _>(params, |_: Nothing| async move {
                let db = open(&caller)?;
                crate::packing::pack_up(shared, &db).await
            })
            .await
        }
        name if name == call::CarryOn::NAME => {
            if shared.on_machine() {
                return Err(Failure::new(
                    code::UNKNOWN_METHOD,
                    format!("There is no call named {method}."),
                ));
            }
            reply::<call::CarryOn, _, _>(params, |_: Nothing| async move {
                crate::packing::carry_on(shared).await?;
                Ok(Nothing {})
            })
            .await
        }
        _ => Err(Failure::new(
            code::UNKNOWN_METHOD,
            format!("There is no call named {method}."),
        )),
    }
}

/// Whether `method` would change something in the business.
fn changes_business(method: &str) -> bool {
    [
        call::Approve::NAME,
        call::Undo::NAME,
        call::Withdraw::NAME,
        call::Change::NAME,
        call::UndoChange::NAME,
        call::Act::NAME,
        call::Arrange::NAME,
        call::MoveInSidebar::NAME,
        call::Say::NAME,
        call::Stop::NAME,
        call::SetAi::NAME,
        call::Team::NAME,
        call::SetBackupHour::NAME,
    ]
    .contains(&method)
        || crate::whatsapp::changes(method)
        || crate::scheduled::changes(method)
}

/// The copy job a machine runs. The app's own server has none and does not know these calls.
fn copy_job(shared: &Shared, method: &str) -> Result<Arc<crate::backup::Backups>, Failure> {
    if !shared.on_machine() {
        return Err(Failure::new(
            code::UNKNOWN_METHOD,
            format!("There is no call named {method}."),
        ));
    }
    shared.backups().ok_or_else(|| {
        Failure::new(
            code::FAILED,
            "There is no copy job on this machine.".to_string(),
        )
    })
}

/// The models and efforts the AI named `agent` offers. Asking an AI's own program can take
/// seconds, so it runs off the runtime's threads.
async fn ai_choices(agent: String) -> Result<blank_agent::Choices, Failure> {
    tokio::task::spawn_blocking(move || blank_agent::choices(&agent))
        .await
        .map_err(|_| {
            Failure::new(
                code::FAILED,
                "The AI's choices could not be read.".to_string(),
            )
        })
}

/// The answer to a settings call from the AI's stored choice and what its adapter offers.
fn settings_of(
    choice: blank_core::AiChoice,
    offered: blank_agent::Choices,
) -> blank_core::Settings {
    let model = choice
        .model
        .filter(|model| offered.models.iter().any(|known| &known.id == model));
    let effort = choice
        .effort
        .filter(|effort| offered.efforts.iter().any(|known| &known.id == effort));
    blank_core::Settings {
        ai: blank_core::AiSettings {
            model,
            effort,
            models: offered.models,
            efforts: offered.efforts,
            default_model: offered.default_model,
            default_effort: offered.default_effort,
        },
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// The database that works as the person who asked, or the failure that says the
/// workspace is not open.
pub(crate) fn open(caller: &Caller) -> Result<Database, Failure> {
    caller
        .person
        .as_ref()
        .and_then(|person| person.database())
        .ok_or_else(|| Failure::new(code::NOT_OPEN, "The workspace is not open."))
}

/// The failure that says the server could not do what was asked, and why.
pub(crate) fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}

/// The failure for a find or values call: a plain sentence with `INVALID_PARAMS` when the
/// caller named something the list does not have.
fn find_failed(error: anyhow::Error) -> Failure {
    if let Some(refusal) = error.downcast_ref::<blank_db::FindError>() {
        Failure::new(code::INVALID_PARAMS, refusal.sentence().to_string())
    } else {
        failed(error)
    }
}

/// Says how a decision went, and tells every window that the workspace changed.
pub(crate) async fn decided(
    shared: &Shared,
    what: &'static str,
    id: i64,
    outcome: anyhow::Result<DecisionOutcome>,
) -> Result<Decided, Failure> {
    let (done, refusal, tell) = match outcome {
        Ok(DecisionOutcome {
            outcome: Outcome::Done,
            tell,
        }) => (true, None, tell),
        // What the workspace says in refusing is carried to the person in the answer.
        Ok(DecisionOutcome {
            outcome: Outcome::Failed(reason),
            tell,
        }) => {
            tracing::warn!(what, id, "the workspace refused a decision");
            (false, Some(reason), tell)
        }
        Err(error) => {
            tracing::error!(what, id, reason = %format!("{error:#}"), "a decision could not be carried out");
            return Err(failed(error));
        }
    };
    shared.recheck_people().await;
    let live = shared.live_people();
    for login in &tell {
        if let Some(person) = live.iter().find(|person| person.login() == login) {
            person.tell(Notice::Changed);
        }
    }
    Ok(Decided {
        done,
        refusal,
        at: None,
    })
}

/// Reads what a call was asked with, runs it and writes down what it answers.
pub(crate) async fn reply<M, F, Fut>(params: Value, run: F) -> Result<Value, Failure>
where
    M: Method,
    F: FnOnce(M::Params) -> Fut,
    Fut: Future<Output = Result<M::Answer, Failure>>,
{
    let params = serde_json::from_value(params)
        .map_err(|error| Failure::new(code::INVALID_PARAMS, format!("{}: {error}", M::NAME)))?;
    let answer = run(params).await?;
    serde_json::to_value(answer).map_err(|error| Failure::new(code::FAILED, error.to_string()))
}
