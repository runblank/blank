//! What can be wrong with a number's profile, its username, its PIN and its calls.

use crate::{
    Refusal, SetCalls, SetPhoneSystem, SetProfile, SetRecording, Times,
    rules::{
        address::{FULL_ADDRESS, NOT_AN_EMAIL, is_email, is_full_address},
        text::{length, too_long},
    },
};

pub const LONGEST_ABOUT: usize = 139;
pub const LONGEST_DESCRIPTION: usize = 512;
pub const LONGEST_ADDRESS: usize = 256;
pub const LONGEST_EMAIL: usize = 128;
pub const LONGEST_WEBSITE: usize = 256;
pub const MOST_WEBSITES: usize = 2;
pub const SHORTEST_USERNAME: usize = 3;
pub const LONGEST_USERNAME: usize = 35;
pub const MOST_SPECIAL_DAYS: usize = 20;
pub const LONGEST_RECORDING_REASON: usize = 250;
/// A greeting has to be shorter than this, in seconds.
pub const GREETING_UNDER: u32 = 60;
/// How long it can ring before the voicemail starts, in seconds.
pub const RINGS_FOR: [u32; 6] = [5, 10, 15, 20, 25, 30];

/// Checks a profile as it will stand, with every field it has.
pub fn check_profile(profile: &SetProfile) -> Vec<Refusal> {
    let text = |field: &Option<String>| field.clone().unwrap_or_default();
    let (email, websites) = (
        text(&profile.email),
        profile.websites.clone().unwrap_or_default(),
    );
    let mut wrong = Vec::new();
    if text(&profile.name).trim().is_empty() {
        wrong.push(Refusal::empty("profile.name", "Enter the name."));
    }
    if !email.trim().is_empty() && !is_email(&email) {
        wrong.push(Refusal::at("profile.email", NOT_AN_EMAIL));
    }
    if email.trim().is_empty() && websites.iter().all(|website| website.trim().is_empty()) {
        let why = "Add an email address or a website. Meta wants at least one way to reach you.";
        wrong.push(Refusal::at("profile.email", why).next("one of them"));
    }
    for (place, website) in websites.iter().enumerate() {
        let at = format!("profile.websites.{place}");
        if !website.trim().is_empty() && !is_full_address(website) {
            wrong.push(Refusal::at(&at, FULL_ADDRESS));
        }
        wrong.extend(too_long(&at, website, LONGEST_WEBSITE));
    }
    for (field, value, most) in [
        ("about", text(&profile.about), LONGEST_ABOUT),
        (
            "description",
            text(&profile.description),
            LONGEST_DESCRIPTION,
        ),
        ("address", text(&profile.address), LONGEST_ADDRESS),
        ("email", email, LONGEST_EMAIL),
    ] {
        wrong.extend(too_long(&format!("profile.{field}"), &value, most));
    }
    wrong
}

/// Everything wrong with a username, without the @ before it.
pub fn check_username(name: &str) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    let mut no = |why: &str| wrong.push(Refusal::at("username", why));
    let fits = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_');
    if !name.chars().all(fits) {
        no("Use only the letters a to z, numbers, periods and underscores.");
    }
    if !(SHORTEST_USERNAME..=LONGEST_USERNAME).contains(&length(name)) {
        no(&format!(
            "Use {SHORTEST_USERNAME} to {LONGEST_USERNAME} characters."
        ));
    } else if !name.contains(|letter: char| letter.is_ascii_alphabetic()) {
        no("Use at least one letter.");
    }
    if name.starts_with('.') || name.ends_with('.') || name.contains("..") {
        no("It can't start or end with a period, or have two in a row.");
    }
    let small = name.to_ascii_lowercase();
    if small.starts_with("www.") {
        no("It can't start with www.");
    }
    let endings = [
        "com", "org", "net", "int", "edu", "gov", "mil", "arpa", "htm", "html", "txt", "xml",
    ];
    if small
        .rsplit_once('.')
        .is_some_and(|(_, ending)| endings.contains(&ending))
    {
        no("It can't end like a web address, such as .com.");
    }
    wrong
}

/// What is wrong with a new PIN, which is entered twice. Nothing is said while it is unfinished.
pub fn wrong_pin(pin: &str, again: &str) -> Option<&'static str> {
    if !(pin.to_string() + again)
        .bytes()
        .all(|byte| byte.is_ascii_digit())
    {
        Some("Use only numbers.")
    } else if again.len() == 6 && pin != again {
        Some("The PINs don't match.")
    } else {
        None
    }
}

/// What is wrong with the times of one day, each as `HH:MM`.
pub fn wrong_times(times: &[Times]) -> Option<&'static str> {
    let order = "The opening time has to come before the closing time.";
    let mut closed: Option<u32> = None;
    for (from, to) in times {
        let (Some(from), Some(to)) = (minutes(from), minutes(to)) else {
            return Some(order);
        };
        if from >= to {
            return Some(order);
        }
        if closed.is_some_and(|closed| from < closed) {
            return Some("The two times overlap.");
        }
        closed = Some(to);
    }
    None
}

/// Minutes since midnight. A day can end at `24:00`.
pub fn minutes(time: &str) -> Option<u32> {
    let (hours, minutes) = time.split_once(':')?;
    let (hours, minutes): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    let all = hours * 60 + minutes;
    (minutes < 60 && all <= 24 * 60).then_some(all)
}

/// Everything wrong with how a number takes calls. Two times on one day are the most Meta has.
pub fn check_calls(calls: &SetCalls) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    for (day, times) in calls.hours.iter().flatten() {
        let day = format!("hours.{}", day.name().to_ascii_lowercase());
        wrong.extend(wrong_times(times).map(|why| Refusal::at(&day, why)));
        if times.len() > 2 {
            wrong.push(Refusal::at(&day, "Up to two times a day"));
        }
    }
    let special = calls.special_days.as_deref().unwrap_or_default();
    for (place, day) in special.iter().enumerate() {
        let why = wrong_times(&day.hours);
        wrong.extend(why.map(|why| Refusal::at(format!("special_days.{place}"), why)));
    }
    if special.len() > MOST_SPECIAL_DAYS {
        let why = format!("Meta allows up to {MOST_SPECIAL_DAYS} days.");
        wrong.push(Refusal::at("special_days", why));
    }
    wrong.extend(calls.record.as_ref().and_then(wrong_recording));
    wrong
}

/// Meta records only when callers hear why.
fn wrong_recording(record: &SetRecording) -> Option<Refusal> {
    let reason = record.reason.as_deref().unwrap_or_default();
    if record.on == Some(true) && reason.trim().is_empty() {
        let why = "Enter a reason. Meta won't record without one.";
        return Some(Refusal::at("record.reason", why).next("a reason"));
    }
    too_long("record.reason", reason, LONGEST_RECORDING_REASON)
}

/// What is wrong with a recorded greeting of this length.
pub fn wrong_greeting(seconds: u32) -> Option<Refusal> {
    (seconds >= GREETING_UNDER).then(|| {
        let long = format!("{}:{:02}", seconds / 60, seconds % 60);
        let why = format!(
            "This recording is {long} long. A greeting has to be under {GREETING_UNDER} seconds."
        );
        Refusal::at("voicemail.greeting", why)
    })
}

/// Whether a server and its port can be tried. A form waits with its button until then.
pub fn is_phone_system(system: &SetPhoneSystem) -> bool {
    let server = system.server.as_deref().unwrap_or_default().trim();
    let is_part = |part: &str| {
        let fits = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
        !part.is_empty() && part.bytes().all(fits)
    };
    let port = system.port.unwrap_or(5061);
    server.contains('.')
        && !server.starts_with('-')
        && server.split('.').all(is_part)
        && (1..=65_535).contains(&port)
}
