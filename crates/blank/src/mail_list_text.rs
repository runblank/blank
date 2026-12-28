//! The words and times a thread line shows.

use blank_protocol::{MailParty, MailThreadLine};

use crate::cloud_time::{clock_text, day_number, local_time};
use crate::days::MONTH_NAMES;

/// The words that name who a thread is with: the others, or the person themself when
/// they are alone on it.
pub fn people_line(line: &MailThreadLine, own_address: &str) -> String {
    let own = own_address.trim();
    let mut others: Vec<&MailParty> = line
        .people
        .iter()
        .filter(|party| own.is_empty() || !party.address.eq_ignore_ascii_case(own))
        .collect();
    if others.is_empty() {
        others = line.people.iter().collect();
    }
    others
        .iter()
        .map(|party| match party.name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => party.address.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The month's short name, as a thread's date shows it.
fn month_short(month: u8) -> &'static str {
    MONTH_NAMES
        .get(usize::from(month.saturating_sub(1)))
        .map(|name| &name[..3])
        .unwrap_or("")
}

/// The time of a thread as the list shows it, in the zone named `time_zone` or this
/// computer's own zone when it is not known.
pub fn thread_time_in(unix: i64, now: i64, time_zone: Option<&str>) -> String {
    let at = local_time(unix, time_zone);
    let today = local_time(now, time_zone);
    if at.day == today.day {
        return clock_text(at.hour, at.minute);
    }
    let day = day_number(at.day);
    if day == day_number(today.day) - 1 {
        return "Yesterday".to_string();
    }
    let month = month_short(at.day.month);
    if at.day.year == today.day.year {
        format!("{month} {}", at.day.day)
    } else {
        format!("{month} {}, {}", at.day.day, at.day.year)
    }
}

/// The time of a thread as the list shows it.
pub fn thread_time(unix: i64, now: i64) -> String {
    thread_time_in(unix, now, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_time::parse_time;

    #[test]
    fn thread_times_follow_the_design() {
        let now = parse_time("2026-12-28T15:00:00Z").unwrap();
        let at = |text: &str| parse_time(text).unwrap();
        assert_eq!(
            thread_time_in(at("2026-12-28T10:42:00Z"), now, Some("UTC")),
            "10:42 am"
        );
        assert_eq!(
            thread_time_in(at("2026-12-27T09:15:00Z"), now, Some("UTC")),
            "Yesterday"
        );
        assert_eq!(
            thread_time_in(at("2026-12-23T14:20:00Z"), now, Some("UTC")),
            "Dec 23"
        );
        assert_eq!(
            thread_time_in(at("2025-12-23T14:20:00Z"), now, Some("UTC")),
            "Dec 23, 2025"
        );
    }
}
