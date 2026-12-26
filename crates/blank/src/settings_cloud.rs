//! Settings for a business on Cloud: its plan, its backups and export, and its people.

use blank_client::Plan;
use blank_protocol::BackupsState;

use crate::cloud_time::{clock_text, date_text, day_number, hour_text, local_time, parse_time};
use crate::plan::money;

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
