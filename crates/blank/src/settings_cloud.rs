//! Settings for a business on Cloud: its plan, its backups and export, and its people.

use std::{
    collections::HashMap,
    fmt,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use blank_client::{People, Plan, Role};
use blank_core::AiState;
use blank_protocol::{BackupsState, Nothing, call};
use gpui::{
    AppContext, Context, Div, Entity, FocusHandle, Focusable, Subscription, Window, div,
    prelude::*, px,
};

use blank_theme::ActiveTheme;
use blank_ui::{
    Button, Mark, MarkKind, PickChoice, PickList, PickListEvent, RowMenu, RowMenuEvent,
    RowMenuItem, Segmented, SegmentedEvent, TextInput, TextInputEvent, TextStyles, WorkingRing,
    WorkingRingSize, icons,
};

use crate::actions::{FormActivate, MoveDown, MoveUp};

use crate::cloud_time::{clock_text, date_text, day_number, hour_text, local_time, parse_time};
use crate::plan::{MAX_SEATS, money};
use crate::store::Store;

/// `count` seats written with `seat` or `seats`.
pub fn seats_text(count: u64) -> String {
    if count == 1 {
        "1 seat".to_string()
    } else {
        format!("{count} seats")
    }
}

/// The line under `Cloud` in the Plan part.
pub fn plan_line(plan: &Plan, time_zone: Option<&str>, now: i64) -> String {
    let today = local_time(now, time_zone).day;
    let money = |cents: u64| money(u32::try_from(cents).unwrap_or(u32::MAX));
    let seats = seats_text(plan.seats);
    let next = plan
        .next_payment
        .as_deref()
        .and_then(parse_time)
        .map(|unix| date_text(local_time(unix, time_zone).day, today.year));
    if plan.ends {
        return match next {
            Some(date) => format!("{seats}. Your plan ends on {date}."),
            None => format!("{seats}. Your plan ends."),
        };
    }
    let Some(date) = next else {
        return format!("{seats}.");
    };
    if let Some(next_seats) = plan.next_seats.filter(|next| *next < plan.seats) {
        return format!(
            "{seats} until {date}, then {next_seats} for {} a month.",
            money(plan.month)
        );
    }
    format!(
        "{seats}, {} a month. Next payment on {date}.",
        money(plan.month)
    )
}

/// The first sentence of the Backups row: how often copies are made and how long they are kept.
pub fn backup_schedule_line(backups: Option<&BackupsState>) -> String {
    let hour = backups.and_then(|state| state.hour).unwrap_or(2);
    format!("Every day at {}, kept for 30 days.", hour_text(hour))
}

/// The sentence that says when the last backup was made, when that is known.
pub fn backup_last_line(last: &str, time_zone: Option<&str>, now: i64) -> Option<String> {
    let unix = parse_time(last)?;
    let local = local_time(unix, time_zone);
    let today = local_time(now, time_zone).day;
    let at = clock_text(local.hour, local.minute);
    let day = day_number(local.day);
    let today_number = day_number(today);
    if day == today_number {
        Some(format!("Last backup today at {at}."))
    } else if day == today_number - 1 {
        Some(format!("Last backup yesterday at {at}."))
    } else {
        Some(format!(
            "Last backup on {} at {at}.",
            date_text(local.day, today.year)
        ))
    }
}

/// The whole second line of the Backups row.
pub fn backups_line(backups: Option<&BackupsState>, time_zone: Option<&str>, now: i64) -> String {
    let schedule = backup_schedule_line(backups);
    match backups
        .and_then(|state| state.last.as_deref())
        .and_then(|last| backup_last_line(last, time_zone, now))
    {
        Some(last) => format!("{schedule} {last}"),
        None => schedule,
    }
}

/// The hint beside the invite form's buttons. `price` is one seat a month in cents.
pub fn invite_hint(free: u64, seats: u64, price: u32) -> String {
    if free > 0 {
        return "They see nothing until you tell your AI what to show them.".to_string();
    }
    let prefix = match seats {
        1 => "Your seat is in use.".to_string(),
        2 => "Both seats are in use.".to_string(),
        _ => format!("All {seats} seats are in use."),
    };
    format!(
        "{prefix} This adds one for {} a month, starting today.",
        money(price)
    )
}

/// How many seats are used, written beside the People heading.
pub fn seats_used_text(used: u64, seats: u64) -> String {
    format!("{used} of {seats} seats used")
}

/// The name a copy made at `made_at` gets in Downloads, with a number after it from the
/// second copy of a day on. `exists` says whether a name is taken.
pub fn export_file_name(
    made_at: &str,
    time_zone: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> String {
    let base = parse_time(made_at)
        .map(|unix| {
            let day = local_time(unix, time_zone).day;
            format!("Blank {:04}-{:02}-{:02}", day.year, day.month, day.day)
        })
        .unwrap_or_else(|| "Blank".to_string());
    let first = format!("{base}.blank");
    if !exists(&first) {
        return first;
    }
    let mut number = 2u32;
    loop {
        let name = format!("{base} {number}.blank");
        if !exists(&name) {
            return name;
        }
        number = number.saturating_add(1);
    }
}

/// Where making a copy for export stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ExportState {
    /// No export is under way.
    #[default]
    Idle,
    /// The machine is making the copy.
    Making,
    /// The copy is being fetched into Downloads.
    Downloading {
        /// Bytes fetched so far.
        done: u64,
        /// Bytes in all.
        total: u64,
    },
    /// The export stopped for a reason the row says in words.
    Failed(ExportProblem),
}

/// Why an export did not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportProblem {
    /// The line to the machine broke.
    Connection,
    /// This computer has no room for the file.
    ComputerFull,
    /// The machine has no room to make a copy.
    ServerFull,
}

/// What a Cloud action told the settings view it did, for its forms and toasts.
#[derive(Clone, PartialEq, Eq)]
pub enum CloudOutcomeKind {
    /// An invitation was sent.
    InviteSent,
    /// The email address was not one Blank can invite.
    InviteInvalidEmail,
    /// The address is already on the list.
    InviteDuplicate,
    /// The card was refused while buying a seat to invite someone.
    InviteCard,
    /// The invite could not be sent.
    InviteFailed,
    /// The plan's seats were saved.
    SeatsSaved,
    /// The card was refused while changing seats.
    SeatsCard,
    /// Fewer seats were asked for than are in use.
    SeatsInUse,
    /// The seats could not be saved.
    SeatsFailed,
    /// The backup hour was saved.
    BackupSaved,
    /// The backup hour could not be saved.
    BackupFailed,
    /// A person was taken off; carries the words the toast uses for them.
    PersonRemoved(String),
    /// A pending invitation was cancelled.
    InviteCancelled,
    /// A person or invitation could not be taken off.
    PersonRemoveFailed,
    /// The billing page could not be opened.
    BillingFailed,
    /// The billing page is ready to open; carries its address.
    BillingReady(String),
    /// The export was saved in Downloads.
    ExportSaved,
}

impl fmt::Debug for CloudOutcomeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            CloudOutcomeKind::InviteSent => "InviteSent",
            CloudOutcomeKind::InviteInvalidEmail => "InviteInvalidEmail",
            CloudOutcomeKind::InviteDuplicate => "InviteDuplicate",
            CloudOutcomeKind::InviteCard => "InviteCard",
            CloudOutcomeKind::InviteFailed => "InviteFailed",
            CloudOutcomeKind::SeatsSaved => "SeatsSaved",
            CloudOutcomeKind::SeatsCard => "SeatsCard",
            CloudOutcomeKind::SeatsInUse => "SeatsInUse",
            CloudOutcomeKind::SeatsFailed => "SeatsFailed",
            CloudOutcomeKind::BackupSaved => "BackupSaved",
            CloudOutcomeKind::BackupFailed => "BackupFailed",
            CloudOutcomeKind::PersonRemoved(_) => "PersonRemoved",
            CloudOutcomeKind::InviteCancelled => "InviteCancelled",
            CloudOutcomeKind::PersonRemoveFailed => "PersonRemoveFailed",
            CloudOutcomeKind::BillingFailed => "BillingFailed",
            CloudOutcomeKind::BillingReady(_) => "BillingReady(<hidden>)",
            CloudOutcomeKind::ExportSaved => "ExportSaved",
        };
        f.write_str(name)
    }
}

/// One finished Cloud action, numbered so a view acts on it once.
#[derive(Clone, PartialEq, Eq)]
pub struct CloudOutcome {
    /// The order in which it finished.
    pub seq: u64,
    /// What happened.
    pub kind: CloudOutcomeKind,
}

impl fmt::Debug for CloudOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CloudOutcome({}, {:?})", self.seq, self.kind)
    }
}

/// What is known about a business on Cloud, passed to the Settings view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloudSettingsView {
    /// Whether the business is on Cloud.
    pub on_cloud: bool,
    /// Whether this person is the owner.
    pub is_owner: bool,
    /// The plan, when it is known.
    pub plan: Option<Plan>,
    /// Whether the last read of the plan failed while nothing was known.
    pub plan_failed: bool,
    /// The people with a seat, when they are known.
    pub people: Option<People>,
    /// The service's prices, for seat changes and invites.
    pub prices: Option<crate::plan::Prices>,
    /// The machine's backup setting and newest copy, when known.
    pub backups: Option<BackupsState>,
    /// The machine's time zone, when known.
    pub time_zone: Option<String>,
    /// Where export stands.
    pub export: ExportState,
    /// The last finished action.
    pub outcome: Option<CloudOutcome>,
    /// Whether an invitation is on its way now.
    pub invite_busy: bool,
}

/// What a control in the Cloud part of Settings asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloudAction {
    /// Read the plan and people again.
    TryAgainPlan,
    /// Open the billing page.
    Billing,
    /// Save the plan with this many seats.
    ChangeSeats(u32),
    /// Save the backup hour, or `None` for automatic.
    SaveBackupHour(Option<u8>),
    /// Make a fresh copy and save it in Downloads.
    StartExport,
    /// Stop the export under way.
    CancelExport,
    /// Invite this email address.
    Invite(String),
    /// Take a person or invitation off.
    RemovePerson {
        /// The person's id with the service.
        id: String,
        /// Whether they were still only invited.
        invited: bool,
    },
}

/// What the store holds for the Settings view on Cloud.
#[derive(Default)]
pub struct CloudStore {
    pub(crate) plan: Option<Plan>,
    pub(crate) plan_failed: bool,
    pub(crate) people: Option<People>,
    pub(crate) prices: Option<crate::plan::Prices>,
    pub(crate) backups: Option<BackupsState>,
    pub(crate) time_zone: Option<String>,
    pub(crate) export: ExportState,
    pub(crate) outcome: Option<CloudOutcome>,
    pub(crate) outcome_seq: u64,
    pub(crate) export_stop: Option<blank_client::web::Stop>,
    pub(crate) export_epoch: u64,
    pub(crate) refresh_epoch: u64,
    pub(crate) team_pending: bool,
    pub(crate) team_in_flight: bool,
    pub(crate) team_after_epoch: u64,
    pub(crate) team_next: Option<Vec<String>>,
    pub(crate) invite_busy: bool,
}

impl Store {
    /// Whether this business is on Cloud and this person owns it.
    pub(crate) fn cloud_owner(&self) -> bool {
        self.cloud_workspace()
            .is_some_and(|workspace| workspace.role == Role::Admin)
    }

    /// What the Settings view knows about the business on Cloud.
    pub fn cloud_snapshot(&self) -> CloudSettingsView {
        let workspace = self.cloud_workspace();
        let cloud = &self.cloud_settings;
        CloudSettingsView {
            on_cloud: workspace.is_some(),
            is_owner: self.cloud_owner(),
            plan: cloud.plan.clone(),
            plan_failed: cloud.plan_failed,
            people: cloud.people.clone(),
            prices: cloud.prices,
            backups: cloud.backups.clone(),
            time_zone: cloud.time_zone.clone(),
            export: cloud.export.clone(),
            outcome: cloud.outcome.clone(),
            invite_busy: cloud.invite_busy,
        }
    }

    /// Reads the plan, the people and the prices from the service for an owner. What was
    /// known stays until a fresh answer comes.
    pub fn cloud_refresh(&mut self, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        let (Some(_), Some(kept)) = (self.cloud_workspace(), self.kept_account()) else {
            return;
        };
        let cloud = self.cloud_service();
        let config = self.sign_in_service();
        let service = blank_client::Service::new(config.issuer, config.client);
        self.cloud_settings.refresh_epoch += 1;
        let epoch = self.cloud_settings.refresh_epoch;
        let asked = cx.background_spawn(async move {
            blank_client::block_on(async move {
                let plan = cloud.plan_kept(&kept, &service).await;
                let people = cloud.people_kept(&kept, &service).await;
                let prices = cloud.prices().await;
                (plan, people, prices)
            })
        });
        cx.spawn(async move |this, cx| {
            let (plan, people, prices) = asked.await;
            this.update(cx, |store, cx| {
                store.cloud_refresh_done(epoch, plan, people, prices, cx);
            })
            .ok();
        })
        .detach();
        self.cloud_refresh_machine(cx);
    }

    /// Reads the machine's backup setting and time zone, when the line is open. What was
    /// known stays when it cannot be asked.
    fn cloud_refresh_machine(&mut self, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        let Some(link) = self.cloud_line() else {
            return;
        };
        let epoch = self.cloud_settings.refresh_epoch;
        let backups = link.call::<call::Backups>(Nothing {});
        let holds = link.call::<call::Holds>(Nothing {});
        cx.spawn(async move |this, cx| {
            let backups = backups.await;
            let holds = holds.await;
            this.update(cx, |store, cx| {
                if epoch != store.cloud_settings.refresh_epoch || !store.cloud_owner() {
                    return;
                }
                let mut changed = false;
                if let Ok(backups) = backups
                    && store.cloud_settings.backups.as_ref() != Some(&backups)
                {
                    store.cloud_settings.backups = Some(backups);
                    changed = true;
                }
                if let Ok(holds) = holds
                    && store.cloud_settings.time_zone.as_deref() != Some(&holds.time_zone)
                {
                    store.cloud_settings.time_zone = Some(holds.time_zone);
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes the service's answer to [`Store::cloud_refresh`], ignoring an older one.
    fn cloud_refresh_done(
        &mut self,
        epoch: u64,
        plan: Result<Plan, blank_client::CallError>,
        people: Result<People, blank_client::CallError>,
        prices: Result<blank_client::Prices, blank_client::CloudError>,
        cx: &mut Context<Self>,
    ) {
        if epoch != self.cloud_settings.refresh_epoch || !self.cloud_owner() {
            return;
        }
        let mut changed = false;
        match plan {
            Ok(plan) => {
                if self.cloud_settings.plan.as_ref() != Some(&plan) {
                    self.cloud_settings.plan = Some(plan);
                    changed = true;
                }
                if self.cloud_settings.plan_failed {
                    self.cloud_settings.plan_failed = false;
                    changed = true;
                }
            }
            Err(_) if self.cloud_settings.plan.is_none() && !self.cloud_settings.plan_failed => {
                self.cloud_settings.plan_failed = true;
                changed = true;
            }
            Err(_) => {}
        }
        if let Ok(people) = people {
            if self.cloud_settings.people.as_ref() != Some(&people) {
                self.cloud_settings.people = Some(people.clone());
                changed = true;
            }
            if self.cloud_settings.team_pending && epoch > self.cloud_settings.team_after_epoch {
                self.cloud_settings.team_pending = false;
                self.cloud_settings.team_next = Some(team_emails_of(&people));
            }
        }
        if let Ok(prices) = prices {
            let to_u32 = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
            let prices = crate::plan::Prices {
                open: prices.open,
                base: to_u32(prices.base),
                seat: to_u32(prices.seat),
                included: to_u32(prices.included),
            };
            if self.cloud_settings.prices != Some(prices) {
                self.cloud_settings.prices = Some(prices);
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
        self.cloud_sync_team(cx);
    }

    /// Asks for a fresh list of people and then tells the machine who works here. Only an
    /// answer to this request is sent, never a list kept from an earlier answer.
    fn cloud_team_ask(&mut self, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        self.cloud_settings.team_pending = true;
        self.cloud_settings.team_next = None;
        self.cloud_settings.team_after_epoch = self.cloud_settings.refresh_epoch;
        self.cloud_refresh(cx);
    }

    /// The owner's line to the machine opened: read the team afresh and tell the machine.
    pub(crate) fn cloud_line_opened(&mut self, cx: &mut Context<Self>) {
        self.cloud_team_ask(cx);
    }

    /// The workspace is open now: tell the machine a team list that waited for it and read
    /// the machine's backup settings.
    pub(crate) fn cloud_items_ready(&mut self, cx: &mut Context<Self>) {
        self.cloud_sync_team(cx);
        self.cloud_refresh_machine(cx);
    }

    /// Tells the machine the newest fresh list of people besides the owner. A newer list
    /// that comes while a call is on its way is sent right after it.
    fn cloud_sync_team(&mut self, cx: &mut Context<Self>) {
        if !self.cloud_owner() || self.cloud_settings.team_in_flight {
            return;
        }
        let Some(link) = self.cloud_line() else {
            return;
        };
        let Some(emails) = self.cloud_settings.team_next.take() else {
            return;
        };
        self.cloud_settings.team_in_flight = true;
        let asked = link.call::<call::Team>(blank_protocol::TeamAsk { emails });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                store.cloud_settings.team_in_flight = false;
                let _ = result;
                store.cloud_sync_team(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The pieces needed to call the service for this owner.
    fn cloud_parts(
        &self,
    ) -> Option<(
        blank_client::Cloud,
        blank_client::KeptAccount,
        blank_client::Service,
    )> {
        self.cloud_workspace()?;
        let kept = self.kept_account()?;
        let config = self.sign_in_service();
        Some((
            self.cloud_service(),
            kept,
            blank_client::Service::new(config.issuer, config.client),
        ))
    }

    /// Notes an action that finished, so the Settings view can act on it once.
    fn cloud_record(&mut self, kind: CloudOutcomeKind) {
        self.cloud_settings.outcome_seq += 1;
        self.cloud_settings.outcome = Some(CloudOutcome {
            seq: self.cloud_settings.outcome_seq,
            kind,
        });
    }

    /// Asks the service for the page with the card, the bills and the cancel button.
    pub fn cloud_billing(&mut self, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        let Some((cloud, kept, service)) = self.cloud_parts() else {
            self.cloud_record(CloudOutcomeKind::BillingFailed);
            cx.notify();
            return;
        };
        let asked = cx.background_spawn(async move {
            blank_client::block_on(async move { cloud.billing_kept(&kept, &service).await })
        });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                if !store.cloud_owner() {
                    return;
                }
                let kind = match result {
                    Ok(billing) => CloudOutcomeKind::BillingReady(billing.url),
                    Err(_) => CloudOutcomeKind::BillingFailed,
                };
                store.cloud_record(kind);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Saves the backup hour on the machine, or automatic when it is `None`.
    pub fn cloud_set_backup_hour(&mut self, hour: Option<u8>, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        let Some(link) = self.cloud_line() else {
            self.cloud_record(CloudOutcomeKind::BackupFailed);
            cx.notify();
            return;
        };
        let asked = link.call::<call::SetBackupHour>(blank_protocol::BackupHour { hour });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                let kind = match result {
                    Ok(state) => {
                        store.cloud_settings.backups = Some(state);
                        CloudOutcomeKind::BackupSaved
                    }
                    Err(_) => CloudOutcomeKind::BackupFailed,
                };
                store.cloud_record(kind);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Saves the plan with `seats` seats and reads the plan and people again.
    pub fn cloud_set_seats(&mut self, seats: u32, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        let Some((cloud, kept, service)) = self.cloud_parts() else {
            self.cloud_record(CloudOutcomeKind::SeatsFailed);
            cx.notify();
            return;
        };
        let asked = cx.background_spawn(async move {
            blank_client::block_on(async move {
                cloud.seats_kept(&kept, &service, u64::from(seats)).await
            })
        });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                if !store.cloud_owner() {
                    return;
                }
                match result {
                    Ok(plan) => {
                        let plan_seats = plan.seats;
                        store.cloud_settings.plan = Some(plan);
                        store.cloud_settings.plan_failed = false;
                        if let Some(people) = &mut store.cloud_settings.people {
                            people.seats = plan_seats;
                        }
                        store.cloud_record(CloudOutcomeKind::SeatsSaved);
                        store.cloud_refresh(cx);
                    }
                    Err(blank_client::CallError::Card) => {
                        store.cloud_record(CloudOutcomeKind::SeatsCard);
                    }
                    Err(blank_client::CallError::SeatsInUse) => {
                        store.cloud_record(CloudOutcomeKind::SeatsInUse);
                    }
                    Err(_) => store.cloud_record(CloudOutcomeKind::SeatsFailed),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Invites `email`, buying one more seat first when every seat is taken.
    pub fn cloud_invite(&mut self, email: String, cx: &mut Context<Self>) {
        if !self.cloud_owner() || self.cloud_settings.invite_busy {
            return;
        }
        let trimmed = email.trim().to_string();
        if !plausible_email(&trimmed) {
            self.cloud_record(CloudOutcomeKind::InviteInvalidEmail);
            cx.notify();
            return;
        }
        let Some((cloud, kept, service)) = self.cloud_parts() else {
            self.cloud_record(CloudOutcomeKind::InviteFailed);
            cx.notify();
            return;
        };
        self.cloud_settings.invite_busy = true;
        let asked = cx.background_spawn(async move {
            blank_client::block_on(async move {
                let fresh = match cloud.people_kept(&kept, &service).await {
                    Ok(people) => people,
                    Err(_) => return (None, None, CloudOutcomeKind::InviteFailed),
                };
                if fresh
                    .people
                    .iter()
                    .any(|person| person.email.trim().eq_ignore_ascii_case(&trimmed))
                {
                    return (None, None, CloudOutcomeKind::InviteDuplicate);
                }
                let mut plan = None;
                if fresh.people.len() as u64 >= fresh.seats {
                    match cloud.seats_kept(&kept, &service, fresh.seats + 1).await {
                        Ok(bought) => plan = Some(bought),
                        Err(blank_client::CallError::Card) => {
                            return (None, None, CloudOutcomeKind::InviteCard);
                        }
                        Err(_) => return (None, None, CloudOutcomeKind::InviteFailed),
                    }
                }
                match cloud.add_person_kept(&kept, &service, &trimmed).await {
                    Ok(added) => (plan, Some(added.person), CloudOutcomeKind::InviteSent),
                    Err(blank_client::CallError::BadEmail) => {
                        (plan, None, CloudOutcomeKind::InviteInvalidEmail)
                    }
                    Err(blank_client::CallError::Card) => {
                        (plan, None, CloudOutcomeKind::InviteCard)
                    }
                    Err(_) => (plan, None, CloudOutcomeKind::InviteFailed),
                }
            })
        });
        cx.spawn(async move |this, cx| {
            let (bought, added, kind) = asked.await;
            this.update(cx, |store, cx| {
                store.cloud_settings.invite_busy = false;
                if !store.cloud_owner() {
                    return;
                }
                let bought_seat = bought.is_some();
                if let Some(plan) = bought {
                    let plan_seats = plan.seats;
                    store.cloud_settings.plan = Some(plan);
                    store.cloud_settings.plan_failed = false;
                    if let Some(people) = &mut store.cloud_settings.people {
                        people.seats = plan_seats;
                    }
                }
                let sent = matches!(kind, CloudOutcomeKind::InviteSent);
                if sent && let Some(person) = added {
                    if let Some(people) = &mut store.cloud_settings.people
                        && !people.people.iter().any(|known| known.id == person.id)
                    {
                        people.people.push(person);
                    }
                    if let Some(plan) = &mut store.cloud_settings.plan {
                        plan.used = plan.used.saturating_add(1);
                    }
                }
                store.cloud_record(kind);
                if sent {
                    store.cloud_team_ask(cx);
                } else if bought_seat {
                    store.cloud_refresh(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes the person `id` off, or cancels their pending invitation when `invited`.
    pub fn cloud_remove_person(&mut self, id: String, invited: bool, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        let label = self
            .cloud_settings
            .people
            .as_ref()
            .and_then(|people| people.people.iter().find(|person| person.id == id))
            .map(
                |person| match person.name.as_deref().filter(|name| !name.is_empty()) {
                    Some(name) => name.to_string(),
                    None => person.email.clone(),
                },
            )
            .unwrap_or_default();
        let Some((cloud, kept, service)) = self.cloud_parts() else {
            self.cloud_record(CloudOutcomeKind::PersonRemoveFailed);
            cx.notify();
            return;
        };
        let removed_id = id.clone();
        let asked = cx.background_spawn(async move {
            blank_client::block_on(
                async move { cloud.remove_person_kept(&kept, &service, &id).await },
            )
        });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                if !store.cloud_owner() {
                    return;
                }
                match result {
                    Ok(()) => {
                        if let Some(people) = &mut store.cloud_settings.people {
                            people.people.retain(|person| person.id != removed_id);
                        }
                        if invited {
                            store.cloud_record(CloudOutcomeKind::InviteCancelled);
                        } else {
                            store.cloud_record(CloudOutcomeKind::PersonRemoved(label));
                        }
                        store.cloud_team_ask(cx);
                    }
                    Err(_) => store.cloud_record(CloudOutcomeKind::PersonRemoveFailed),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Makes a fresh copy of the business on the machine and saves it in Downloads.
    pub fn cloud_start_export(&mut self, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        if let ExportState::Making | ExportState::Downloading { .. } = self.cloud_settings.export {
            return;
        }
        self.cloud_settings.export_epoch += 1;
        let epoch = self.cloud_settings.export_epoch;
        self.cloud_settings.export_stop = None;
        self.cloud_settings.export = ExportState::Making;
        cx.notify();
        let Some(link) = self.cloud_line() else {
            self.cloud_export_failed(epoch, ExportProblem::Connection, cx);
            return;
        };
        let asked = link.call::<call::Export>(Nothing {});
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                if epoch != store.cloud_settings.export_epoch {
                    return;
                }
                match result {
                    Ok(ready) => store.cloud_start_fetch(epoch, ready, cx),
                    Err(error) => {
                        let no_room = error.downcast_ref::<blank_protocol::Failure>().is_some_and(
                            |failure| {
                                failure.message
                                    == "There is not enough room on the server for a copy."
                            },
                        );
                        let problem = if no_room {
                            ExportProblem::ServerFull
                        } else {
                            ExportProblem::Connection
                        };
                        store.cloud_export_failed(epoch, problem, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Stops the export under way.
    pub fn cloud_cancel_export(&mut self, cx: &mut Context<Self>) {
        if !self.cloud_owner() {
            return;
        }
        self.cloud_settings.export_epoch += 1;
        if let Some(stop) = self.cloud_settings.export_stop.take() {
            stop.stop();
        }
        self.cloud_settings.export = ExportState::Idle;
        cx.notify();
    }

    /// Starts fetching the copy `ready` names into Downloads.
    fn cloud_start_fetch(
        &mut self,
        epoch: u64,
        ready: blank_protocol::ExportReady,
        cx: &mut Context<Self>,
    ) {
        let Some(to) = export_path(&ready.made_at, self.cloud_settings.time_zone.as_deref()) else {
            self.cloud_export_failed(epoch, ExportProblem::Connection, cx);
            return;
        };
        let (Some(workspace), Some((cloud, kept, service))) =
            (self.cloud_workspace().cloned(), self.cloud_parts())
        else {
            self.cloud_export_failed(epoch, ExportProblem::Connection, cx);
            return;
        };
        let passes = blank_client::CloudPasses::new(workspace.id, kept, service, cloud);
        let machine = blank_client::web::Machine::new(passes);
        let stop = blank_client::web::Stop::new();
        self.cloud_settings.export_stop = Some(stop.clone());
        self.cloud_settings.export = ExportState::Downloading {
            done: 0,
            total: ready.bytes,
        };
        cx.notify();
        let id = ready.export;
        let done = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(ready.bytes));
        let poll = (done.clone(), total.clone());
        let written = (done, total);
        let fetch = blank_client::web::Fetch::new(to, Duration::from_secs(60))
            .path("/export")
            .query("protocol", &blank_protocol::PROTOCOL_VERSION.to_string())
            .query("id", &id)
            .stop(stop)
            .progress(move |done_now, total_now| {
                written.0.store(done_now, Ordering::SeqCst);
                written.1.store(total_now, Ordering::SeqCst);
            });
        let work = cx.background_spawn(async move {
            blank_client::block_on(async move { machine.fetch(fetch).await })
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |store, cx| {
                store.cloud_export_fetched(epoch, result, cx)
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let done_now = poll.0.load(Ordering::SeqCst);
                let total_now = poll.1.load(Ordering::SeqCst);
                let keep = this
                    .update(cx, |store, cx| {
                        if epoch != store.cloud_settings.export_epoch {
                            return false;
                        }
                        match &mut store.cloud_settings.export {
                            ExportState::Downloading { done, total } => {
                                if *done != done_now || *total != total_now {
                                    *done = done_now;
                                    *total = total_now;
                                    cx.notify();
                                }
                                true
                            }
                            _ => false,
                        }
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// Takes the finished fetch of an export.
    fn cloud_export_fetched(
        &mut self,
        epoch: u64,
        result: Result<blank_client::web::Fetched, blank_client::web::WebError>,
        cx: &mut Context<Self>,
    ) {
        if epoch != self.cloud_settings.export_epoch {
            return;
        }
        self.cloud_settings.export_stop = None;
        match result {
            Ok(blank_client::web::Fetched::Saved { .. })
            | Ok(blank_client::web::Fetched::Unchanged { .. }) => {
                self.cloud_settings.export = ExportState::Idle;
                self.cloud_record(CloudOutcomeKind::ExportSaved);
            }
            Err(blank_client::web::WebError::Stopped) => {
                self.cloud_settings.export = ExportState::Idle;
            }
            Err(blank_client::web::WebError::Full) => {
                self.cloud_settings.export = ExportState::Failed(ExportProblem::ComputerFull);
            }
            Err(_) => {
                self.cloud_settings.export = ExportState::Failed(ExportProblem::Connection);
            }
        }
        cx.notify();
    }

    /// Notes that the export failed for `problem`, when it is still the same export.
    fn cloud_export_failed(&mut self, epoch: u64, problem: ExportProblem, cx: &mut Context<Self>) {
        if epoch != self.cloud_settings.export_epoch {
            return;
        }
        self.cloud_settings.export_stop = None;
        self.cloud_settings.export = ExportState::Failed(problem);
        cx.notify();
    }
    /// Carries out a Cloud control's action.
    pub fn cloud_action(&mut self, action: CloudAction, cx: &mut Context<Self>) {
        match action {
            CloudAction::TryAgainPlan => {
                self.cloud_settings.plan_failed = false;
                self.cloud_refresh(cx);
            }
            CloudAction::Billing => self.cloud_billing(cx),
            CloudAction::ChangeSeats(seats) => self.cloud_set_seats(seats, cx),
            CloudAction::SaveBackupHour(hour) => self.cloud_set_backup_hour(hour, cx),
            CloudAction::StartExport => self.cloud_start_export(cx),
            CloudAction::CancelExport => self.cloud_cancel_export(cx),
            CloudAction::Invite(email) => self.cloud_invite(email, cx),
            CloudAction::RemovePerson { id, invited } => {
                self.cloud_remove_person(id, invited, cx);
            }
        }
    }

    /// Lets go of what Settings knew about a Cloud business that is no longer open.
    pub(crate) fn reset_cloud_state(&mut self) {
        if let Some(stop) = self.cloud_settings.export_stop.take() {
            stop.stop();
        }
        self.cloud_settings = CloudStore::default();
    }
}

/// Whether `email` has the shape of an email address, before buying a seat for it.
fn plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && !email.chars().any(char::is_whitespace)
}

/// Where a copy made at `made_at` goes in Downloads, numbered when the name is taken.
fn export_path(made_at: &str, time_zone: Option<&str>) -> Option<PathBuf> {
    let folder = crate::cloud_file::downloads_folder()?;
    std::fs::create_dir_all(&folder).ok()?;
    let name = export_file_name(made_at, time_zone, |name| folder.join(name).exists());
    Some(folder.join(name))
}

/// The email addresses of everybody with a seat except the owner.
fn team_emails_of(people: &People) -> Vec<String> {
    people
        .people
        .iter()
        .filter(|person| person.state != blank_client::PersonState::Owner)
        .map(|person| person.email.clone())
        .collect()
}

/// Why changing the seats did not get through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SeatProblem {
    Card,
    InUse,
    Failed,
}

/// The open form for changing the plan's seats.
struct SeatsForm {
    seats: u32,
    saving: bool,
}

/// What a person on Cloud is told to try when setting the AI up keeps failing.
pub fn support_help() -> &'static str {
    "Try again. If it keeps happening, write to support@runblank.com."
}

/// The line under the AI's name for an owner on Cloud, or the same as on this computer.
pub fn owner_ai_line(on_cloud: bool, name: &str, state: AiState) -> String {
    if !on_cloud {
        return crate::settings::state_line(name, state);
    }
    match state {
        AiState::Ready => crate::settings::state_line(name, state),
        AiState::NotSignedIn => "Not signed in.".to_string(),
        AiState::NotInstalled => "Not installed on your server.".to_string(),
        AiState::Unknown => format!("Blank could not tell whether {name} is ready."),
    }
}

/// Whether the backup hour is automatic or a time the owner picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupChoice {
    Automatic,
    Own,
}

/// The open form for picking when the machine backs up.
pub struct BackupForm {
    choice: BackupChoice,
    hour: u8,
    saving: bool,
}

/// Why an invitation did not get through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InviteProblem {
    BadEmail,
    Duplicate,
    Card,
    Failed,
}

/// The open form for inviting a person.
struct InviteForm {
    saving: bool,
}

/// The `…` menu on one person's row, with whether they were only invited.
struct PersonMenu {
    invited: bool,
    menu: Entity<RowMenu>,
    _events: Subscription,
}

/// The Settings view's state for the parts about a business on Cloud.
pub struct CloudUi {
    snapshot: CloudSettingsView,
    seen_outcome: Option<u64>,
    preview_now: Option<i64>,
    billing_error: bool,
    pending_toast: Option<String>,
    plan_change: FocusHandle,
    plan_billing: FocusHandle,
    plan_try_again: FocusHandle,
    seats_form: Option<SeatsForm>,
    seat_error: Option<SeatProblem>,
    seat_less: FocusHandle,
    seat_more: FocusHandle,
    seat_save: FocusHandle,
    seat_cancel: FocusHandle,
    backup_change: FocusHandle,
    backups_form: Option<BackupForm>,
    backup_error: bool,
    backup_mode: Entity<Segmented>,
    _backup_mode_events: Subscription,
    backup_hour_pick: Option<Entity<PickList>>,
    _backup_hour_events: Option<Subscription>,
    backup_save: FocusHandle,
    backup_cancel: FocusHandle,
    export_action: FocusHandle,
    people_menus: HashMap<String, PersonMenu>,
    remove_confirm: Option<String>,
    people_error: bool,
    invite_button: FocusHandle,
    invite_form: Option<InviteForm>,
    invite_error: Option<InviteProblem>,
    invite_email: Option<Entity<TextInput>>,
    _invite_email_events: Option<Subscription>,
    invite_send: FocusHandle,
    invite_cancel: FocusHandle,
    remove_yes: FocusHandle,
    remove_no: FocusHandle,
    removing: bool,
    focus_remove: bool,
}

impl CloudUi {
    /// An empty Cloud part, ready to be given what the store knows.
    pub fn new(cx: &mut Context<crate::settings::SettingsView>) -> Self {
        let backup_mode = cx.new(|cx| {
            Segmented::new(cx)
                .with_choices(vec![
                    blank_ui::PickChoice::new("automatic", "Automatic"),
                    blank_ui::PickChoice::new("own", "Pick a time"),
                ])
                .with_chosen("automatic")
        });
        let backup_mode_events = cx.subscribe(
            &backup_mode,
            |this: &mut crate::settings::SettingsView, _, event: &SegmentedEvent, cx| {
                if let SegmentedEvent::Picked(key) = event
                    && let Some(form) = &mut this.cloud.backups_form
                {
                    form.choice = if key.as_ref() == "own" {
                        BackupChoice::Own
                    } else {
                        BackupChoice::Automatic
                    };
                    this.cloud.backup_error = false;
                    cx.notify();
                }
            },
        );
        Self {
            snapshot: CloudSettingsView::default(),
            seen_outcome: None,
            preview_now: None,
            billing_error: false,
            pending_toast: None,
            plan_change: cx.focus_handle().tab_stop(true),
            plan_billing: cx.focus_handle().tab_stop(true),
            plan_try_again: cx.focus_handle().tab_stop(true),
            seats_form: None,
            seat_error: None,
            seat_less: cx.focus_handle().tab_stop(true),
            seat_more: cx.focus_handle().tab_stop(true),
            seat_save: cx.focus_handle().tab_stop(true),
            seat_cancel: cx.focus_handle().tab_stop(true),
            backup_change: cx.focus_handle().tab_stop(true),
            backups_form: None,
            backup_error: false,
            backup_mode,
            _backup_mode_events: backup_mode_events,
            backup_hour_pick: None,
            _backup_hour_events: None,
            backup_save: cx.focus_handle().tab_stop(true),
            backup_cancel: cx.focus_handle().tab_stop(true),
            export_action: cx.focus_handle().tab_stop(true),
            people_menus: HashMap::new(),
            remove_confirm: None,
            people_error: false,
            invite_button: cx.focus_handle().tab_stop(true),
            invite_form: None,
            invite_error: None,
            invite_email: None,
            _invite_email_events: None,
            invite_send: cx.focus_handle().tab_stop(true),
            invite_cancel: cx.focus_handle().tab_stop(true),
            remove_yes: cx.focus_handle().tab_stop(true),
            remove_no: cx.focus_handle().tab_stop(true),
            removing: false,
            focus_remove: false,
        }
    }

    /// Takes the toast a finished action asks for, when there is one.
    pub fn take_toast(&mut self) -> Option<String> {
        self.pending_toast.take()
    }

    /// Whether the last try to take a person off did not get through.
    pub fn people_failed(&self) -> bool {
        self.people_error
    }

    /// Makes the email field the first time the invite form opens.
    fn ensure_email_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Entity<TextInput> {
        if let Some(input) = &self.invite_email {
            return input.clone();
        }
        let input = cx.new(|cx| TextInput::new(window, cx));
        let events = cx.subscribe_in(
            &input,
            window,
            |this: &mut crate::settings::SettingsView, _, event: &TextInputEvent, _window, cx| {
                match event {
                    TextInputEvent::Changed => cx.notify(),
                    TextInputEvent::Submitted(_) => this.cloud.submit_invite(cx),
                }
            },
        );
        input.read(cx).focus_handle(cx).tab_stop(true);
        self.invite_email = Some(input.clone());
        self._invite_email_events = Some(events);
        input
    }

    /// Opens the invite form with an empty email field.
    pub fn open_invite(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.invite_form = Some(InviteForm { saving: false });
        self.invite_error = None;
        let input = self.ensure_email_input(window, cx);
        input.update(cx, |input, cx| input.clear(cx));
        let handle = input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Closes the invite form without sending it.
    pub fn close_invite(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.invite_form = None;
        self.invite_error = None;
        let handle = self.invite_button.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Sends the invitation for the address in the email field.
    pub fn submit_invite(&mut self, cx: &mut Context<crate::settings::SettingsView>) {
        let Some(form) = &self.invite_form else {
            return;
        };
        if form.saving {
            return;
        }
        let text = self
            .invite_email
            .as_ref()
            .map(|input| input.read(cx).text().to_string())
            .unwrap_or_default();
        if let Some(form) = &mut self.invite_form {
            form.saving = true;
        }
        cx.emit(crate::settings::SettingsEvent::Cloud(CloudAction::Invite(
            text,
        )));
        cx.notify();
    }

    /// Shows a problem with the invite and lets the person try again.
    fn invite_failed(&mut self, problem: InviteProblem) {
        if let Some(form) = &mut self.invite_form {
            form.saving = false;
            self.invite_error = Some(problem);
        }
    }

    /// Names the person whose removal waits for a yes on screen.
    pub fn remove_confirm(&self) -> Option<&str> {
        self.remove_confirm.as_deref()
    }

    /// The `…` menu for the person `id`, when they have one.
    pub fn people_menu(&self, id: &str) -> Option<&Entity<RowMenu>> {
        self.people_menus.get(id).map(|menu| &menu.menu)
    }

    /// Keeps one `…` menu for each person besides the owner, in the state they are now.
    fn sync_people_menus(&mut self, cx: &mut Context<crate::settings::SettingsView>) {
        let wanted: Vec<(String, bool)> = self
            .snapshot
            .people
            .as_ref()
            .map(|people| {
                people
                    .people
                    .iter()
                    .filter(|person| person.state != blank_client::PersonState::Owner)
                    .map(|person| {
                        (
                            person.id.clone(),
                            person.state == blank_client::PersonState::Invited,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.people_menus.retain(|id, menu| {
            wanted
                .iter()
                .any(|(known, invited)| known == id && *invited == menu.invited)
        });
        for (id, invited) in wanted {
            if self.people_menus.contains_key(&id) {
                continue;
            }
            let items = if invited {
                vec![RowMenuItem::new("Cancel invite")]
            } else {
                vec![RowMenuItem::new("Remove").dangerous()]
            };
            let menu = cx.new(|cx| RowMenu::new(items, cx));
            let person_id = id.clone();
            let events = cx.subscribe(
                &menu,
                move |this: &mut crate::settings::SettingsView, _, event: &RowMenuEvent, cx| {
                    if !matches!(event, RowMenuEvent::Taken(0)) {
                        return;
                    }
                    if invited {
                        cx.emit(crate::settings::SettingsEvent::Cloud(
                            CloudAction::RemovePerson {
                                id: person_id.clone(),
                                invited: true,
                            },
                        ));
                    } else {
                        this.cloud.remove_confirm = Some(person_id.clone());
                        this.cloud.people_error = false;
                        this.cloud.removing = false;
                        this.cloud.focus_remove = true;
                        cx.notify();
                    }
                },
            );
            self.people_menus.insert(
                id,
                PersonMenu {
                    invited,
                    menu,
                    _events: events,
                },
            );
        }
    }

    /// The fewest seats the plan may have now.
    fn seats_min(&self) -> u32 {
        let used = self
            .snapshot
            .plan
            .as_ref()
            .map_or(0, |plan| u32::try_from(plan.used).unwrap_or(u32::MAX));
        let fewest = self
            .snapshot
            .prices
            .map_or(1, |prices| prices.fewest_seats());
        used.max(fewest).max(1)
    }

    /// Opens the seats form at the plan's present number.
    pub fn open_seats(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        let Some(plan) = &self.snapshot.plan else {
            return;
        };
        let fewest = self.seats_min();
        let seats = u32::try_from(plan.seats)
            .unwrap_or(fewest)
            .clamp(fewest, MAX_SEATS);
        self.seats_form = Some(SeatsForm {
            seats,
            saving: false,
        });
        self.seat_error = None;
        let target = if seats > fewest {
            self.seat_less.clone()
        } else if seats < MAX_SEATS {
            self.seat_more.clone()
        } else {
            self.seat_save.clone()
        };
        window.focus(&target, cx);
    }

    /// Changes the seats chosen in the open form by `delta`.
    pub fn step_seats(&mut self, delta: i32, cx: &mut Context<crate::settings::SettingsView>) {
        let fewest = self.seats_min();
        let Some(form) = &mut self.seats_form else {
            return;
        };
        if form.saving {
            return;
        }
        let next = (form.seats as i32 + delta).clamp(fewest as i32, MAX_SEATS as i32) as u32;
        if next != form.seats {
            form.seats = next;
            self.seat_error = None;
            cx.notify();
        }
    }

    /// Closes the seats form without saving.
    pub fn close_seats(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.seats_form = None;
        self.seat_error = None;
        let handle = self.plan_change.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Opens the backup time form at the backup setting the machine last gave.
    pub fn open_backup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        let picked = self.snapshot.backups.as_ref().and_then(|state| state.hour);
        let choice = if picked.is_some() {
            BackupChoice::Own
        } else {
            BackupChoice::Automatic
        };
        self.backups_form = Some(BackupForm {
            choice,
            hour: picked.unwrap_or(2),
            saving: false,
        });
        self.backup_error = false;
        let key = match choice {
            BackupChoice::Automatic => "automatic",
            BackupChoice::Own => "own",
        };
        self.backup_mode.update(cx, |mode, cx| {
            mode.set_chosen(Some(key.into()), cx);
        });
        let handle = self.backup_mode.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Closes the backup time form without saving.
    pub fn close_backup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.backups_form = None;
        self.backup_error = false;
        let handle = self.backup_change.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Saves the backup time chosen in the open form.
    pub fn save_backup(&mut self, cx: &mut Context<crate::settings::SettingsView>) {
        let Some(form) = &self.backups_form else {
            return;
        };
        if form.saving {
            return;
        }
        let hour = match form.choice {
            BackupChoice::Automatic => None,
            BackupChoice::Own => Some(form.hour),
        };
        if let Some(form) = &mut self.backups_form {
            form.saving = true;
        }
        cx.emit(crate::settings::SettingsEvent::Cloud(
            CloudAction::SaveBackupHour(hour),
        ));
        cx.notify();
    }

    /// Whether the last try to save the backup time did not get through.
    pub fn backup_failed(&self) -> bool {
        self.backup_error
    }

    /// Shows a problem with saving the seats and lets the person try again.
    fn seat_failed(&mut self, problem: SeatProblem) {
        if let Some(form) = &mut self.seats_form {
            form.saving = false;
            self.seat_error = Some(problem);
        }
    }

    /// Whether the business is on Cloud.
    pub fn on_cloud(&self) -> bool {
        self.snapshot.on_cloud
    }

    /// Whether this person owns the business.
    pub fn is_owner(&self) -> bool {
        self.snapshot.is_owner
    }

    /// Whether the People part has anything to show.
    pub fn shows_people(&self) -> bool {
        self.snapshot.people.is_some() || self.snapshot.plan.is_some()
    }

    /// How many seats are used, when that is known.
    pub fn people_info(&self) -> Option<String> {
        self.people_counts()
            .map(|(used, seats)| seats_used_text(used, seats))
    }

    /// The plan line now, when it follows the clock.
    pub(crate) fn plan_time_key(&self) -> Option<String> {
        if self.preview_now.is_some() {
            return None;
        }
        let plan = self.snapshot.plan.as_ref()?;
        Some(plan_line(
            plan,
            self.snapshot.time_zone.as_deref(),
            self.now(),
        ))
    }

    /// The backups line now, when it follows the clock.
    pub(crate) fn data_time_key(&self) -> Option<String> {
        if self.preview_now.is_some() {
            return None;
        }
        Some(backups_line(
            self.snapshot.backups.as_ref(),
            self.snapshot.time_zone.as_deref(),
            self.now(),
        ))
    }

    /// Whether the last try to open the billing page did not get through.
    pub fn billing_failed(&self) -> bool {
        self.billing_error
    }

    /// Takes what the store knows about the Cloud business and notes any finished action.
    pub fn show_cloud(
        &mut self,
        snapshot: CloudSettingsView,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.snapshot = snapshot;
        self.sync_people_menus(cx);
        if let Some(outcome) = &self.snapshot.outcome {
            let kind = outcome.kind.clone();
            match self.seen_outcome {
                None => self.seen_outcome = Some(outcome.seq),
                Some(seen) if seen != outcome.seq => {
                    self.seen_outcome = Some(outcome.seq);
                    self.apply_outcome(kind, cx);
                }
                _ => {}
            }
        } else if self.seen_outcome.is_none() {
            self.seen_outcome = Some(0);
        }
        cx.notify();
    }

    /// Seconds since 1970 as the Cloud parts read them, fixed for a picture when asked.
    fn now(&self) -> i64 {
        self.preview_now.unwrap_or_else(now_unix)
    }

    /// Shows a Cloud state directly for a picture, without a store.
    pub fn show_preview(
        &mut self,
        snapshot: CloudSettingsView,
        now: i64,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.preview_now = Some(now);
        self.snapshot = snapshot;
        self.seen_outcome = Some(u64::MAX);
        self.sync_people_menus(cx);
        cx.notify();
    }

    /// Opens the seats form in a state for a picture.
    pub fn preview_seats(
        &mut self,
        seats: u32,
        problem: Option<&str>,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.seats_form = Some(SeatsForm {
            seats,
            saving: false,
        });
        self.seat_error = match problem {
            Some("card") => Some(SeatProblem::Card),
            Some("inuse") => Some(SeatProblem::InUse),
            Some("failed") => Some(SeatProblem::Failed),
            _ => None,
        };
        cx.notify();
    }

    /// Opens the invite form in a state for a picture.
    pub fn preview_invite(
        &mut self,
        email: &str,
        problem: Option<&str>,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.invite_form = Some(InviteForm { saving: false });
        self.invite_error = match problem {
            Some("bad") => Some(InviteProblem::BadEmail),
            Some("duplicate") => Some(InviteProblem::Duplicate),
            Some("card") => Some(InviteProblem::Card),
            Some("failed") => Some(InviteProblem::Failed),
            _ => None,
        };
        let input = self.ensure_email_input(window, cx);
        input.update(cx, |input, cx| input.set_text(email, cx));
        cx.notify();
    }

    /// Opens the backup form in a state for a picture.
    pub fn preview_backup(
        &mut self,
        hour: Option<u8>,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        let choice = if hour.is_some() {
            BackupChoice::Own
        } else {
            BackupChoice::Automatic
        };
        self.backups_form = Some(BackupForm {
            choice,
            hour: hour.unwrap_or(2),
            saving: false,
        });
        self.backup_error = false;
        let key = match choice {
            BackupChoice::Automatic => "automatic",
            BackupChoice::Own => "own",
        };
        self.backup_mode.update(cx, |mode, cx| {
            mode.set_chosen(Some(key.into()), cx);
        });
        cx.notify();
    }

    /// Shows the remove question for `id`, with a problem when `failed` is true.
    pub fn preview_remove(
        &mut self,
        id: &str,
        failed: bool,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.remove_confirm = Some(id.to_string());
        self.people_error = failed;
        cx.notify();
    }

    /// Shows the billing page problem and a people problem for pictures.
    pub fn preview_errors(
        &mut self,
        billing: bool,
        people: bool,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        self.billing_error = billing;
        self.people_error = people;
        cx.notify();
    }

    /// Acts on an action that finished, such as opening the billing page.
    fn apply_outcome(
        &mut self,
        kind: CloudOutcomeKind,
        cx: &mut Context<crate::settings::SettingsView>,
    ) {
        match kind {
            CloudOutcomeKind::BillingFailed => self.billing_error = true,
            CloudOutcomeKind::BillingReady(url) => {
                self.billing_error = false;
                if url.starts_with("https://") {
                    cx.open_url(&url);
                }
            }
            CloudOutcomeKind::SeatsSaved => {
                self.seats_form = None;
                self.seat_error = None;
                self.pending_toast = Some("Seats saved.".to_string());
            }
            CloudOutcomeKind::SeatsCard => self.seat_failed(SeatProblem::Card),
            CloudOutcomeKind::SeatsInUse => self.seat_failed(SeatProblem::InUse),
            CloudOutcomeKind::SeatsFailed => self.seat_failed(SeatProblem::Failed),
            CloudOutcomeKind::BackupSaved => {
                self.backups_form = None;
                self.backup_error = false;
                self.pending_toast = Some("Backup time saved.".to_string());
            }
            CloudOutcomeKind::BackupFailed => {
                if let Some(form) = &mut self.backups_form {
                    form.saving = false;
                }
                self.backup_error = true;
            }
            CloudOutcomeKind::ExportSaved => {
                self.pending_toast = Some("Export saved in Downloads.".to_string());
            }
            CloudOutcomeKind::InviteSent => {
                self.invite_form = None;
                self.invite_error = None;
                self.pending_toast = Some("Invite sent.".to_string());
            }
            CloudOutcomeKind::InviteInvalidEmail => self.invite_failed(InviteProblem::BadEmail),
            CloudOutcomeKind::InviteDuplicate => self.invite_failed(InviteProblem::Duplicate),
            CloudOutcomeKind::InviteCard => self.invite_failed(InviteProblem::Card),
            CloudOutcomeKind::InviteFailed => self.invite_failed(InviteProblem::Failed),
            CloudOutcomeKind::InviteCancelled => {
                self.remove_confirm = None;
                self.removing = false;
                self.people_error = false;
                self.pending_toast = Some("Invite cancelled.".to_string());
            }
            CloudOutcomeKind::PersonRemoved(name) => {
                self.remove_confirm = None;
                self.removing = false;
                self.people_error = false;
                self.pending_toast = Some(format!("{name} was removed."));
            }
            CloudOutcomeKind::PersonRemoveFailed => {
                self.people_error = true;
                self.removing = false;
            }
        }
    }

    /// Whether `seats` differs from the plan as it stands, or takes a planned reduction back.
    fn seats_changed(&self, seats: u32) -> bool {
        let Some(plan) = &self.snapshot.plan else {
            return false;
        };
        let current = u32::try_from(plan.seats).unwrap_or(u32::MAX);
        seats != current || plan.next_seats.is_some_and(|next| next != plan.seats)
    }

    /// The words beside the seats form's buttons that follow the number chosen.
    pub fn seats_hint(&self, seats: u32) -> Option<String> {
        let plan = self.snapshot.plan.as_ref()?;
        let current = u32::try_from(plan.seats).ok()?;
        let used = u32::try_from(plan.used).unwrap_or(u32::MAX);
        let prices = self.snapshot.prices;
        let zone = self.snapshot.time_zone.as_deref();
        let now = self.now();
        let date = plan
            .next_payment
            .as_deref()
            .and_then(parse_time)
            .map(|unix| date_text(local_time(unix, zone).day, local_time(now, zone).day.year));
        if seats == current {
            if !plan.next_seats.is_some_and(|next| next != plan.seats) {
                return None;
            }
            let price = prices?.total(seats);
            return Some(format!(
                "You keep {} for {} a month.",
                seats_text(u64::from(seats)),
                money(price)
            ));
        }
        if seats > current {
            let price = prices?.total(seats);
            let subject = if seats - current == 1 {
                "The new seat is charged"
            } else {
                "The new seats are charged"
            };
            return Some(format!(
                "{} a month from {}. {subject} now for the days left until then.",
                money(price),
                date?
            ));
        }
        if seats <= used {
            let verb = if seats == 1 { "is" } else { "are" };
            return Some(format!(
                "{} {verb} in use. Remove a person to go lower.",
                seats_text(u64::from(seats))
            ));
        }
        let price = prices?.total(seats);
        Some(format!(
            "{} a month from {}. You keep {} until then.",
            money(price),
            date?,
            seats_text(u64::from(current))
        ))
    }

    /// Saves the seats chosen in the open form.
    pub fn save_seats(&mut self, cx: &mut Context<crate::settings::SettingsView>) {
        let Some(form) = &self.seats_form else {
            return;
        };
        if form.saving || !self.seats_changed(form.seats) {
            return;
        }
        let seats = form.seats;
        if let Some(form) = &mut self.seats_form {
            form.saving = true;
        }
        cx.emit(crate::settings::SettingsEvent::Cloud(
            CloudAction::ChangeSeats(seats),
        ));
        cx.notify();
    }

    /// Makes the hour list the first time the backup form asks for one.
    pub fn ensure_hour_pick(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Option<Entity<PickList>> {
        let hour = self.backups_form.as_ref()?.hour;
        if self.backup_hour_pick.is_none() {
            let pick = cx.new(|cx| {
                PickList::new(window, cx)
                    .with_no_none()
                    .with_choices(hour_choices())
                    .with_chosen(hour_key(hour))
            });
            let events = cx.subscribe_in(
                &pick,
                window,
                |this: &mut crate::settings::SettingsView,
                 _,
                 event: &PickListEvent,
                 _window,
                 cx| {
                    if let PickListEvent::Picked(Some(key)) = event
                        && let Ok(hour) = key.parse::<u8>()
                        && let Some(form) = &mut this.cloud.backups_form
                    {
                        form.hour = hour;
                        this.cloud.backup_error = false;
                        cx.notify();
                    }
                },
            );
            self.backup_hour_pick = Some(pick);
            self._backup_hour_events = Some(events);
        } else if let Some(pick) = &self.backup_hour_pick {
            let key = hour_key(hour);
            pick.update(cx, |pick, cx| pick.set_chosen(Some(key.into()), cx));
        }
        self.backup_hour_pick.clone()
    }

    /// The form that picks the backup time, in a band under the Backups row.
    pub fn backups_band(
        &mut self,
        form: &BackupForm,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Div {
        let colors = cx.theme().colors;
        let choice = form.choice;
        let saving = form.saving;
        let mut first = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(self.backup_mode.clone());
        match choice {
            BackupChoice::Automatic => {
                first = first.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_body()
                        .text_color(colors.soft)
                        .child("Blank backs up every night at 2:00 am."),
                );
            }
            BackupChoice::Own => {
                if let Some(pick) = self.ensure_hour_pick(window, cx) {
                    first = first
                        .child(div().flex_none().w(px(108.0)).child(pick))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_body()
                                .text_color(colors.soft)
                                .child("Blank backs up every day at this time."),
                        );
                }
            }
        }
        let save = focus_button(
            Button::new("cloud-backup-save", "Save")
                .disabled(saving)
                .working(saving),
            "cloud-backup-save",
            &self.backup_save,
            !saving,
            window,
            cx,
            |this, _, cx| this.cloud.save_backup(cx),
        );
        let cancel = focus_button(
            Button::new("cloud-backup-cancel", "Cancel")
                .quiet()
                .disabled(saving),
            "cloud-backup-cancel",
            &self.backup_cancel,
            !saving,
            window,
            cx,
            |this, window, cx| this.cloud.close_backup(window, cx),
        );
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.0))
            .gap_y(px(8.0))
            .child(save)
            .child(cancel);
        if self.backup_error {
            buttons = buttons.child(
                div()
                    .text_body()
                    .text_color(colors.bad)
                    .child("Blank could not save that. Try again."),
            );
        }
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .py(px(14.0))
            .px(px(16.0))
            .bg(colors.band)
            .border_t_1()
            .border_color(colors.line)
            .child(first)
            .child(buttons)
    }

    /// The Export row: making a copy, fetching it, or what went wrong.
    fn export_row(
        &self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Div {
        let colors = cx.theme().colors;
        let working = matches!(
            self.snapshot.export,
            ExportState::Making | ExportState::Downloading { .. }
        );
        let words = match &self.snapshot.export {
            ExportState::Idle => (
                "Everything in one file. It opens in the free version.".to_string(),
                colors.soft,
            ),
            ExportState::Making => ("Making the copy.".to_string(), colors.soft),
            ExportState::Downloading { done, total } => (
                format!(
                    "Downloading: {} of {} MB.",
                    done / 1_048_576,
                    total / 1_048_576
                ),
                colors.soft,
            ),
            ExportState::Failed(ExportProblem::Connection) => (
                "The export stopped. Check your internet connection, then try again.".to_string(),
                colors.bad,
            ),
            ExportState::Failed(ExportProblem::ComputerFull) => (
                "There isn't enough room on this computer.".to_string(),
                colors.bad,
            ),
            ExportState::Failed(ExportProblem::ServerFull) => (
                "There isn't enough room on your server for a copy.".to_string(),
                colors.bad,
            ),
        };
        let line = if working {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(WorkingRing::new(WorkingRingSize::Small))
                .child(div().text_body().text_color(words.1).child(words.0))
        } else {
            div().text_body().text_color(words.1).child(words.0)
        };
        let words_box = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(div().text_strong().text_color(colors.ink).child("Export"))
            .child(line);
        let action = if working {
            CloudAction::CancelExport
        } else {
            CloudAction::StartExport
        };
        let label = if working { "Cancel" } else { "Export" };
        let button = if working {
            Button::new("cloud-export-action", label).quiet()
        } else {
            Button::new("cloud-export-action", label).plain()
        };
        let button = focus_button(
            button,
            "cloud-export-action",
            &self.export_action,
            true,
            window,
            cx,
            move |_, _, cx| {
                cx.emit(crate::settings::SettingsEvent::Cloud(action.clone()));
            },
        );
        row_base(cx).child(words_box).child(button)
    }

    /// The `Your data` part for an owner on Cloud: Backups and its open form.
    pub fn your_data_section(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Div {
        let colors = cx.theme().colors;
        let now = self.now();
        let zone = self.snapshot.time_zone.as_deref();
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(div().text_strong().text_color(colors.ink).child("Backups"))
            .child(
                div()
                    .text_body()
                    .text_color(colors.soft)
                    .child(backups_line(self.snapshot.backups.as_ref(), zone, now)),
            );
        let mut buttons = div().flex().flex_none().items_center();
        if self.backups_form.is_none() {
            buttons = buttons.child(focus_button(
                Button::new("cloud-backup-change", "Change time").plain(),
                "cloud-backup-change",
                &self.backup_change,
                true,
                window,
                cx,
                |this, window, cx| this.cloud.open_backup(window, cx),
            ));
        }
        let mut section = div()
            .flex()
            .flex_col()
            .child(row_base(cx).child(words).child(buttons));
        if let Some(form) = &self.backups_form {
            let form = BackupForm {
                choice: form.choice,
                hour: form.hour,
                saving: form.saving,
            };
            section = section.child(self.backups_band(&form, window, cx));
        }
        let export = self.export_row(window, cx);
        section.child(export)
    }

    /// How many seats are used and how many the plan has, when that is known.
    fn people_counts(&self) -> Option<(u64, u64)> {
        if let Some(people) = &self.snapshot.people {
            return Some((people.people.len() as u64, people.seats));
        }
        self.snapshot
            .plan
            .as_ref()
            .map(|plan| (plan.used, plan.seats))
    }

    /// The `People` part for an owner on Cloud.
    pub fn people_section(
        &mut self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Div {
        let people_known = self.snapshot.people.is_some();
        if !people_known && self.snapshot.plan.is_none() {
            return div();
        }
        let colors = cx.theme().colors;
        let mut section = div().flex().flex_col();
        if let Some(form) = &self.invite_form {
            let saving = form.saving;
            let input = self.ensure_email_input(window, cx);
            let band = self.invite_band(&input, saving, window, cx);
            section = section.child(band);
        } else {
            let alone = self
                .snapshot
                .people
                .as_ref()
                .is_some_and(|people| people.people.len() == 1);
            let hint = if alone {
                "Nobody else is here yet."
            } else {
                "New people see nothing until you tell your AI what to show them."
            };
            let invite = focus_button(
                Button::new("cloud-people-invite", "Invite"),
                "cloud-people-invite",
                &self.invite_button,
                true,
                window,
                cx,
                |this, window, cx| this.cloud.open_invite(window, cx),
            );
            section = section.child(
                row_base(cx)
                    .min_h(px(0.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_body()
                            .text_color(colors.soft)
                            .child(hint),
                    )
                    .child(invite),
            );
        }
        let people = self
            .snapshot
            .people
            .as_ref()
            .map(|people| people.people.clone())
            .unwrap_or_default();
        for person in people {
            let colors = cx.theme().colors;
            if self.remove_confirm.as_deref() == Some(person.id.as_str()) {
                if self.focus_remove {
                    self.focus_remove = false;
                    let handle = self.remove_yes.clone();
                    window.focus(&handle, cx);
                }
                let who = person
                    .name
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&person.email)
                    .to_string();
                let person_id = person.id.clone();
                let remove = focus_button(
                    Button::new("cloud-person-remove-yes", "Remove")
                        .danger()
                        .disabled(self.removing),
                    "cloud-person-remove-yes",
                    &self.remove_yes,
                    !self.removing,
                    window,
                    cx,
                    move |this, _, cx| {
                        this.cloud.removing = true;
                        let id = person_id.clone();
                        cx.emit(crate::settings::SettingsEvent::Cloud(
                            CloudAction::RemovePerson { id, invited: false },
                        ));
                        cx.notify();
                    },
                );
                let cancel = focus_button(
                    Button::new("cloud-person-remove-no", "Cancel")
                        .quiet()
                        .disabled(self.removing),
                    "cloud-person-remove-no",
                    &self.remove_no,
                    !self.removing,
                    window,
                    cx,
                    |this, _, cx| {
                        this.cloud.remove_confirm = None;
                        this.cloud.people_error = false;
                        this.cloud.removing = false;
                        cx.notify();
                    },
                );
                let mut band = div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .py(px(14.0))
                    .px(px(16.0))
                    .bg(colors.band)
                    .border_t_1()
                    .border_color(colors.line)
                    .child(div().text_body().text_color(colors.ink).child(format!(
                        "Remove {who}? They lose access right away. Their work stays."
                    )));
                if self.people_error {
                    band = band.child(
                        div()
                            .text_body()
                            .text_color(colors.bad)
                            .child("Blank could not remove them. Check your internet connection and try again."),
                    );
                }
                section = section.child(
                    band.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_x(px(10.0))
                            .child(remove)
                            .child(cancel),
                    ),
                );
                continue;
            }
            let mut line = div().flex().items_center().gap(px(8.0)).flex_wrap();
            let name = person.name.as_deref().filter(|name| !name.is_empty());
            match name {
                Some(name) => {
                    line = line
                        .child(
                            div()
                                .text_strong()
                                .text_color(colors.ink)
                                .child(name.to_string()),
                        )
                        .child(
                            div()
                                .text_body()
                                .text_color(colors.soft)
                                .child(person.email.clone()),
                        );
                }
                None => {
                    line = line.child(
                        div()
                            .text_strong()
                            .text_color(colors.ink)
                            .child(person.email.clone()),
                    );
                }
            }
            match person.state {
                blank_client::PersonState::Owner => {
                    line = line.child(person_badge("Admin", colors));
                }
                blank_client::PersonState::Invited => {
                    line = line.child(person_badge("Invited", colors));
                }
                blank_client::PersonState::Here => {}
            }
            let mut row = row_base(cx).child(div().flex().flex_1().min_w_0().child(line));
            if person.state != blank_client::PersonState::Owner
                && let Some(menu) = self.people_menus.get(&person.id)
            {
                row = row.child(div().flex_none().child(menu.menu.clone()));
            }
            section = section.child(row);
        }
        if self.people_error && self.remove_confirm.is_none() {
            let colors = cx.theme().colors;
            section = section.child(row_base(cx).child(
                div().min_w_0().text_body().text_color(colors.bad).child(
                    "Blank could not remove them. Check your internet connection and try again.",
                ),
            ));
        }
        section
    }

    /// The invite form band with the email field, its problem and its buttons.
    pub fn invite_band(
        &self,
        input: &Entity<TextInput>,
        saving: bool,
        window: &Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Div {
        let colors = cx.theme().colors;
        let focused = input.read(cx).focus_handle(cx).is_focused(window);
        let field = div()
            .flex()
            .w(px(200.0))
            .h(px(28.0))
            .px(px(9.0))
            .items_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(if focused { colors.focus } else { colors.edge })
            .bg(colors.field)
            .child(input.clone());
        let mut first = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(200.0))
            .child(div().text_meta().text_color(colors.soft).child("Email"))
            .child(div().mt(px(4.0)).child(field));
        let _ = &mut first;
        let problem = self.invite_error.map(|problem| match problem {
            InviteProblem::BadEmail => "That doesn't look like an email address.",
            InviteProblem::Duplicate => "They are already on the list.",
            InviteProblem::Card => {
                "Your card was declined. Check it under Billing, then try again."
            }
            InviteProblem::Failed => {
                "Blank could not send the invite. Check your internet connection and try again."
            }
        });
        let (used, seats) = self.people_counts().unwrap_or((0, 0));
        let free = seats.saturating_sub(used);
        let full = seats > 0 && free == 0;
        let enabled = !saving && !self.snapshot.invite_busy;
        let label = if full {
            "Add seat and invite"
        } else {
            "Send invite"
        };
        let send = focus_button(
            Button::new("cloud-invite-send", label)
                .disabled(!enabled)
                .working(saving),
            "cloud-invite-send",
            &self.invite_send,
            enabled,
            window,
            cx,
            |this, _, cx| this.cloud.submit_invite(cx),
        );
        let cancel = focus_button(
            Button::new("cloud-invite-cancel", "Cancel")
                .quiet()
                .disabled(saving),
            "cloud-invite-cancel",
            &self.invite_cancel,
            !saving,
            window,
            cx,
            |this, window, cx| this.cloud.close_invite(window, cx),
        );
        let hint = self
            .snapshot
            .prices
            .map(|prices| invite_hint(free, seats, prices.seat));
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.0))
            .gap_y(px(8.0))
            .child(send)
            .child(cancel);
        if let Some(hint) = hint {
            let hint = div().max_w_full().text_body().child(hint);
            buttons = buttons.child(hint.text_color(colors.soft));
        }
        let mut band = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .py(px(14.0))
            .px(px(16.0))
            .bg(colors.band)
            .border_t_1()
            .border_color(colors.line)
            .child(first);
        if let Some(words) = problem {
            band = band.child(div().text_body().text_color(colors.bad).child(words));
        }
        band.child(buttons)
    }

    /// The `Plan` heading and row for an owner on Cloud.
    pub fn plan_section(
        &self,
        window: &mut Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Div {
        let colors = cx.theme().colors;
        let now = self.now();
        let zone = self.snapshot.time_zone.as_deref();
        let mut words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(div().text_strong().text_color(colors.ink).child("Cloud"));
        let mut buttons = div().flex().flex_none().items_center().gap(px(12.0));
        if let Some(plan) = &self.snapshot.plan {
            words = words.child(
                div()
                    .text_body()
                    .text_color(colors.soft)
                    .child(plan_line(plan, zone, now)),
            );
            if self.billing_error {
                words = words.child(
                    div()
                        .mt(px(2.0))
                        .text_body()
                        .text_color(colors.bad)
                        .child("Blank could not open the billing page. Check your internet connection and try again."),
                );
            }
            if self.seats_form.is_none() && plan.next_payment.is_some() {
                if !plan.ends {
                    buttons = buttons.child(self.change_seats_button(window, cx));
                }
                buttons = buttons.child(self.plan_button(
                    "cloud-plan-billing",
                    "Billing",
                    &self.plan_billing,
                    window,
                    CloudAction::Billing,
                    cx,
                ));
            }
        } else if self.snapshot.plan_failed {
            words = words.child(div().text_body().text_color(colors.bad).child(
                "Blank could not load your plan. Check your internet connection and try again.",
            ));
            buttons = buttons.child(self.plan_button(
                "cloud-plan-try-again",
                "Try again",
                &self.plan_try_again,
                window,
                CloudAction::TryAgainPlan,
                cx,
            ));
        }
        let mut section = div()
            .flex()
            .flex_col()
            .child(row_base(cx).child(words).child(buttons));
        if let Some(form) = &self.seats_form {
            section = section.child(self.seats_form_band(form, window, cx));
        }
        section
    }

    /// One of the two buttons around the number of seats in the form.
    fn seat_step(
        &self,
        id: &'static str,
        icon: &'static [u8],
        handle: &FocusHandle,
        delta: Option<i32>,
        window: &Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> gpui::Stateful<Div> {
        let colors = cx.theme().colors;
        let enabled = delta.is_some();
        let handle = handle.clone().tab_stop(enabled);
        let focused = handle.is_focused(window) && enabled;
        let color = if enabled { colors.ink } else { colors.off };
        let button = div()
            .id(id)
            .track_focus(&handle)
            .key_context("CloudSeats")
            .on_action(cx.listener(
                move |this: &mut crate::settings::SettingsView, _: &FormActivate, _, cx| {
                    cx.stop_propagation();
                    if let Some(delta) = delta {
                        this.cloud.step_seats(delta, cx);
                    }
                },
            ))
            .on_action(cx.listener(
                move |this: &mut crate::settings::SettingsView, _: &MoveUp, _, cx| {
                    cx.stop_propagation();
                    if enabled {
                        this.cloud.step_seats(1, cx);
                    }
                },
            ))
            .on_action(cx.listener(
                move |this: &mut crate::settings::SettingsView, _: &MoveDown, _, cx| {
                    cx.stop_propagation();
                    if enabled {
                        this.cloud.step_seats(-1, cx);
                    }
                },
            ))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(28.0))
            .h(px(26.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(if focused {
                colors.focus
            } else {
                gpui::transparent_black()
            });
        let button = if enabled {
            button
                .cursor_pointer()
                .hover(move |style| style.bg(colors.btn_over))
                .on_click(
                    cx.listener(move |this: &mut crate::settings::SettingsView, _, _, cx| {
                        if let Some(delta) = delta {
                            this.cloud.step_seats(delta, cx);
                        }
                    }),
                )
        } else {
            button
        };
        button.child(
            gpui::svg()
                .data(icon)
                .flex_none()
                .size(px(14.0))
                .text_color(color),
        )
    }

    /// The form that changes the plan's seats, in a band under the Plan row.
    fn seats_form_band(
        &self,
        form: &SeatsForm,
        window: &Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> Div {
        let colors = cx.theme().colors;
        let fewest = self.seats_min();
        let less_on = !form.saving && form.seats > fewest;
        let more_on = !form.saving && form.seats < MAX_SEATS;
        let stepper = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(28.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.btn)
            .child(self.seat_step(
                "cloud-seats-less",
                icons::MINUS,
                &self.seat_less,
                less_on.then_some(-1),
                window,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .min_w(px(26.0))
                    .text_strong()
                    .text_color(colors.ink)
                    .child(form.seats.to_string()),
            )
            .child(self.seat_step(
                "cloud-seats-more",
                icons::PLUS,
                &self.seat_more,
                more_on.then_some(1),
                window,
                cx,
            ));
        let changed = self.seats_changed(form.seats);
        let save_on = changed && !form.saving;
        let save = focus_button(
            Button::new("cloud-seats-save", "Save")
                .disabled(!save_on)
                .working(form.saving),
            "cloud-seats-save",
            &self.seat_save,
            save_on,
            window,
            cx,
            |this, _, cx| this.cloud.save_seats(cx),
        );
        let cancel = focus_button(
            Button::new("cloud-seats-cancel", "Cancel")
                .quiet()
                .disabled(form.saving),
            "cloud-seats-cancel",
            &self.seat_cancel,
            !form.saving,
            window,
            cx,
            |this, window, cx| this.cloud.close_seats(window, cx),
        );
        let problem = match self.seat_error {
            Some(SeatProblem::Card) => {
                Some("Your card was declined. Check it under Billing, then try again.".to_string())
            }
            Some(SeatProblem::InUse) => {
                Some("These seats are in use. Remove a person first.".to_string())
            }
            Some(SeatProblem::Failed) => Some("Blank could not save that. Try again.".to_string()),
            None => None,
        };
        let note = match problem {
            Some(words) => div().text_body().text_color(colors.bad).child(words),
            None => div()
                .text_body()
                .text_color(colors.soft)
                .child(self.seats_hint(form.seats).unwrap_or_default()),
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .py(px(14.0))
            .px(px(16.0))
            .bg(colors.band)
            .border_t_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(200.0))
                    .child(div().text_meta().text_color(colors.soft).child("Seats"))
                    .child(div().mt(px(4.0)).child(stepper)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(10.0))
                    .gap_y(px(8.0))
                    .child(save)
                    .child(cancel)
                    .child(note.max_w_full()),
            )
    }

    /// A plain bordered button in the Plan row that keys and clicks can both press.
    fn plan_button(
        &self,
        id: &'static str,
        label: &str,
        handle: &FocusHandle,
        window: &Window,
        action: CloudAction,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> gpui::Stateful<Div> {
        let colors = cx.theme().colors;
        let handle = handle.clone().tab_stop(true);
        let focused = handle.is_focused(window);
        let on_click = action.clone();
        let button = Button::new(id, label)
            .plain()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(crate::settings::SettingsEvent::Cloud(on_click.clone()));
            }));
        div()
            .id(id)
            .track_focus(&handle)
            .key_context("CloudControl")
            .on_action(cx.listener(move |_, _: &FormActivate, _, cx| {
                cx.stop_propagation();
                cx.emit(crate::settings::SettingsEvent::Cloud(action.clone()));
            }))
            .m(px(-1.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(if focused {
                colors.focus
            } else {
                gpui::transparent_black()
            })
            .child(button)
    }

    /// The `Change seats` button that opens the seats form.
    fn change_seats_button(
        &self,
        window: &Window,
        cx: &mut Context<crate::settings::SettingsView>,
    ) -> gpui::Stateful<Div> {
        let colors = cx.theme().colors;
        let handle = self.plan_change.clone().tab_stop(true);
        let focused = handle.is_focused(window);
        div()
            .id("cloud-plan-change-seats")
            .track_focus(&handle)
            .key_context("CloudControl")
            .on_action(cx.listener(
                |this: &mut crate::settings::SettingsView, _: &FormActivate, window, cx| {
                    cx.stop_propagation();
                    this.cloud.open_seats(window, cx);
                },
            ))
            .m(px(-1.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(if focused {
                colors.focus
            } else {
                gpui::transparent_black()
            })
            .child(
                Button::new("cloud-plan-change-seats", "Change seats")
                    .plain()
                    .on_click(cx.listener(
                        |this: &mut crate::settings::SettingsView, _, window, cx| {
                            this.cloud.open_seats(window, cx);
                        },
                    )),
            )
    }
}

/// What a button in the Cloud parts of Settings does when pressed.
type CloudClick = dyn Fn(
    &mut crate::settings::SettingsView,
    &mut Window,
    &mut Context<crate::settings::SettingsView>,
);

/// Wraps a button so Tab reaches it and Enter or Space presses it.
fn focus_button(
    button: Button,
    id: &'static str,
    handle: &FocusHandle,
    enabled: bool,
    window: &Window,
    cx: &mut Context<crate::settings::SettingsView>,
    action: impl Fn(
        &mut crate::settings::SettingsView,
        &mut Window,
        &mut Context<crate::settings::SettingsView>,
    ) + 'static,
) -> gpui::Stateful<Div> {
    let colors = cx.theme().colors;
    let handle = handle.clone().tab_stop(enabled);
    let focused = handle.is_focused(window) && enabled;
    let action: Rc<CloudClick> = Rc::new(action);
    let click = action.clone();
    let button = button.on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)));
    div()
        .id(id)
        .track_focus(&handle)
        .key_context("CloudControl")
        .on_action(cx.listener(move |this, _: &FormActivate, window, cx| {
            if enabled {
                cx.stop_propagation();
                action(this, window, cx);
            }
        }))
        .m(px(-1.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(if focused {
            colors.focus
        } else {
            gpui::transparent_black()
        })
        .child(button)
}

/// A small bordered label such as `Admin` or `Invited` beside a person's name.
fn person_badge(text: &str, colors: blank_theme::ThemeColors) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(colors.edge)
        .text_meta()
        .text_color(colors.soft)
        .whitespace_nowrap()
        .child(text.to_string())
}

/// One choice for each hour of the day, written as a person reads the clock.
fn hour_choices() -> Vec<PickChoice> {
    (0u8..24)
        .map(|hour| PickChoice::new(hour_key(hour), hour_text(hour)))
        .collect()
}

/// The key of an hour in the hour list.
fn hour_key(hour: u8) -> String {
    hour.to_string()
}

/// A Settings row on Cloud with its words and its controls.
fn row_base(cx: &mut Context<crate::settings::SettingsView>) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(20.0))
        .min_h(px(32.0))
        .py(px(14.0))
        .border_t_1()
        .border_color(colors.line)
}

/// Seconds since 1970 now.
fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

impl crate::settings::SettingsView {
    /// The `Your AI` row a teammate on Cloud sees: the AI's name and one line, with no
    /// buttons and no choices.
    pub fn teammate_ai_row(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let base = || {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(20.0))
                .min_h(px(32.0))
                .py(px(14.0))
                .border_t_1()
                .border_color(colors.line)
        };
        if !self.values().connected {
            return base().child(
                div()
                    .text_body()
                    .text_color(colors.soft)
                    .child("Blank is not connected to its workspace, so it cannot check your AI."),
            );
        }
        let Some(ai) = self.values().ai.as_ref() else {
            return base()
                .child(WorkingRing::new(WorkingRingSize::Small))
                .child(
                    div()
                        .text_body()
                        .text_color(colors.soft)
                        .child("Checking your AI."),
                );
        };
        let ready = ai.state == AiState::Ready;
        let state = (!ready).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(Mark::new(MarkKind::Look))
                .child(
                    div()
                        .text_body()
                        .text_color(colors.ink)
                        .child("Not connected yet. The owner can connect it."),
                )
        });
        let mut line1 = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(ai.name.clone()),
            );
        if let Some(version) = ai.version.as_deref().filter(|version| !version.is_empty()) {
            line1 = line1.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(version.to_string()),
            );
        }
        base().child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .when(ready, |this| this.items_center())
                .when(!ready, |this| this.items_start())
                .gap(px(12.0))
                .child(crate::ai_logo::ai_logo(
                    self.in_use_adapter().unwrap_or_default(),
                    px(22.0),
                    colors,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(line1)
                        .children(state),
                ),
        )
    }
}

impl crate::settings::SettingsView {
    /// Shows a Cloud state directly for a picture, without a store.
    pub fn preview_cloud(&mut self, snapshot: CloudSettingsView, now: i64, cx: &mut Context<Self>) {
        self.cloud.show_preview(snapshot, now, cx);
    }

    /// Opens the seats form in a state for a picture.
    pub fn preview_seats_form(
        &mut self,
        seats: u32,
        problem: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.cloud.preview_seats(seats, problem, cx);
    }

    /// Opens the invite form in a state for a picture.
    pub fn preview_invite_form(
        &mut self,
        email: &str,
        problem: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cloud.preview_invite(email, problem, window, cx);
    }

    /// Opens the backup form in a state for a picture.
    pub fn preview_backup_form(&mut self, hour: Option<u8>, cx: &mut Context<Self>) {
        self.cloud.preview_backup(hour, cx);
    }

    /// Shows the remove question in a state for a picture.
    pub fn preview_remove_person(&mut self, id: &str, failed: bool, cx: &mut Context<Self>) {
        self.cloud.preview_remove(id, failed, cx);
    }

    /// Shows a billing problem or a people problem for a picture.
    pub fn preview_cloud_errors(&mut self, billing: bool, people: bool, cx: &mut Context<Self>) {
        self.cloud.preview_errors(billing, people, cx);
    }
}
