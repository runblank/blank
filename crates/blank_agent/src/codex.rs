//! The adapter for Codex, OpenAI's program: the models it offers, read from Codex itself.
//! The adapter itself, which runs a conversation with Codex, finds its home here in wave 2.

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use blank_core::Named;
use serde_json::{Value, json};

use crate::{
    Choices,
    codex_wire::{CodexWire, Listener},
    session::{Session, Start},
};

#[path = "codex_adapter.rs"]
mod adapter;

/// Opens a session with Codex. The session works on a task of its own.
pub(super) fn open(start: Start) -> Session {
    adapter::open(start)
}

/// How long Codex may take to answer the handshake.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);

/// How long Codex may take to answer one page of its model list.
const LIST_WAIT: Duration = Duration::from_secs(15);

/// How long the model list waits for Codex to write its catalog anew after a start.
const REFRESH_WAIT: Duration = Duration::from_secs(3);

/// How often the model list looks whether Codex has written its catalog anew.
const REFRESH_STEP: Duration = Duration::from_millis(100);

/// The models and efforts Codex offered the first time it answered, kept for as long as
/// this process lives.
static LEARNED: OnceLock<Catalog> = OnceLock::new();

/// What Codex said about its models: the choices it offers and which efforts each one takes.
struct Catalog {
    /// The models and efforts a person may choose.
    choices: Choices,
    /// Each model's own list of efforts.
    models: Vec<ModelChoice>,
}

/// One model Codex offers and the efforts it accepts.
struct ModelChoice {
    /// The id Codex knows the model by.
    id: String,
    /// The efforts the model accepts, as Codex names them.
    efforts: Vec<String>,
    /// The effort Codex uses for this model when none is chosen.
    default_effort: Option<String>,
    /// Whether Codex calls this its default model.
    default: bool,
}

impl Catalog {
    /// The model Codex offers by default, or the first one it lists.
    fn default_model(&self) -> Option<&str> {
        self.models
            .iter()
            .find(|choice| choice.default)
            .or_else(|| self.models.first())
            .map(|choice| choice.id.as_str())
    }
}

impl ModelChoice {
    /// The default effort of this model, or its first supported one when it names none.
    fn default_effort(&self) -> Option<String> {
        self.default_effort
            .clone()
            .or_else(|| self.efforts.first().cloned())
    }
}

/// The model and effort Blank asks Codex to use: the person's own choice in Blank when
/// given, otherwise Codex's defaults from its model list. `None` when the list could not be
/// read and either was not chosen, so the person's own Codex settings are never used.
pub(crate) fn run_choice(model: Option<&str>, effort: Option<&str>) -> Option<(String, String)> {
    let Some(catalog) = LEARNED.get().filter(|catalog| !catalog.models.is_empty()) else {
        return Some((model?.to_string(), effort?.to_string()));
    };
    let chosen_model = model
        .map(str::to_string)
        .or_else(|| catalog.default_model().map(str::to_string))?;
    let chosen = catalog
        .models
        .iter()
        .find(|choice| choice.id == chosen_model);
    let fallback = catalog
        .models
        .iter()
        .find(|choice| choice.default)
        .or_else(|| catalog.models.first());
    let accepted = effort.filter(|effort| {
        chosen
            .or(fallback)
            .is_some_and(|choice| choice.efforts.iter().any(|known| known == effort))
    });
    let effort = accepted
        .map(str::to_string)
        .or_else(|| chosen.and_then(ModelChoice::default_effort))
        .or_else(|| fallback.and_then(ModelChoice::default_effort))?;
    Some((chosen_model, effort))
}

/// The models and efforts Codex offers, read from Codex itself. Remembers what Codex said
/// for as long as this process lives; an empty answer is not remembered. Blocks, and may
/// take a few seconds the first time.
pub(crate) fn choices() -> Choices {
    if let Some(learned) = LEARNED.get() {
        return learned.choices.clone();
    }
    let fresh = ask_codex();
    if fresh.choices.models.is_empty() {
        return fresh.choices;
    }
    LEARNED.get_or_init(|| fresh).choices.clone()
}

/// A listener that has no use for what Codex says on its own and answers none of its
/// requests.
struct Quiet;

impl Listener for Quiet {
    fn notified(&mut self, _method: &str, _params: Value) {}

    fn asked(&mut self, _method: &str, _params: Value) -> Option<Value> {
        None
    }
}

/// Asks Codex itself which models and efforts it offers. Gives empty lists when Codex is
/// not found, cannot be started, does not answer in time, or offers nothing.
fn ask_codex() -> Catalog {
    let empty = Catalog {
        choices: Choices::default(),
        models: Vec::new(),
    };
    let Some(program) = find_program(None) else {
        return empty;
    };
    let spawned_at = now_millis();
    let Ok(wire) = CodexWire::start(&program, None, Box::new(Quiet)) else {
        return empty;
    };
    if wire.handshake(HANDSHAKE_WAIT).is_err() {
        return empty;
    }
    let Some(first) = list_all(&wire) else {
        return empty;
    };
    if first.choices.models.is_empty() {
        return first;
    }
    // Codex refreshes its shared model catalog in the background when it starts, so the
    // first list can still be the older catalog. Wait until Codex writes its catalog anew
    // since this start, and ask once more when it has.
    if wait_for_refresh(spawned_at, REFRESH_WAIT)
        && let Some(second) = list_all(&wire)
    {
        return second;
    }
    first
}

/// Finds the program to start: the given one, or Codex on this computer.
pub(super) fn find_program(given: Option<&Path>) -> Option<PathBuf> {
    crate::setup::codex_program(given)
}

/// Asks Codex for every page of its model list and turns its answer into models, the
/// efforts it offers, and which efforts each model takes. `None` when Codex gives no
/// usable answer.
fn list_all(wire: &CodexWire) -> Option<Catalog> {
    let mut models: Vec<Named> = Vec::new();
    let mut efforts: Vec<Named> = Vec::new();
    let mut choices: Vec<ModelChoice> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let params = match &cursor {
            Some(cursor) => json!({"cursor": cursor}),
            None => json!({}),
        };
        let answer = wire.request("model/list", params, LIST_WAIT).ok()?;
        for model in answer.get("data").and_then(Value::as_array)? {
            let Some(id) = model
                .get("model")
                .and_then(Value::as_str)
                .or_else(|| model.get("id").and_then(Value::as_str))
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            if models.iter().any(|known| known.id == id) {
                continue;
            }
            let name = model
                .get("displayName")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or(id);
            models.push(Named {
                id: id.to_string(),
                name: name.to_string(),
            });
            let mut taken = Vec::new();
            let supported = model
                .get("supportedReasoningEfforts")
                .and_then(Value::as_array);
            for option in supported.into_iter().flatten() {
                let Some(effort) = option.get("reasoningEffort").and_then(Value::as_str) else {
                    continue;
                };
                if effort.is_empty() {
                    continue;
                }
                taken.push(effort.to_string());
                if efforts.iter().any(|known| known.id == effort) {
                    continue;
                }
                efforts.push(Named {
                    id: effort.to_string(),
                    name: effort_name(effort),
                });
            }
            let default_effort = model
                .get("defaultReasoningEffort")
                .and_then(Value::as_str)
                .filter(|effort| !effort.is_empty())
                .map(str::to_string);
            choices.push(ModelChoice {
                id: id.to_string(),
                efforts: taken,
                default_effort,
                default: model
                    .get("isDefault")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        let next = answer
            .get("nextCursor")
            .and_then(Value::as_str)
            .filter(|next| !next.is_empty())
            .map(str::to_string);
        if next.is_none() || next == cursor {
            break;
        }
        cursor = next;
    }
    let mut catalog = Catalog {
        choices: Choices {
            models,
            efforts,
            ..Choices::default()
        },
        models: choices,
    };
    let default = catalog.default_model().map(str::to_string);
    catalog.choices.default_effort = catalog
        .models
        .iter()
        .find(|choice| Some(&choice.id) == default.as_ref())
        .and_then(ModelChoice::default_effort);
    catalog.choices.default_model = default;
    Some(catalog)
}

/// Whether Codex wrote its shared model catalog at or after `since_ms`, waiting up to
/// `wait` for it. Looks every `REFRESH_STEP`.
fn wait_for_refresh(since_ms: u128, wait: Duration) -> bool {
    let Some(path) = cache_path() else {
        return false;
    };
    let deadline = Instant::now() + wait;
    loop {
        if cache_stamp(&path).is_some_and(|written| written >= since_ms) {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        std::thread::sleep(REFRESH_STEP.min(deadline.saturating_duration_since(now)));
    }
}

/// The file Codex keeps its model catalog in, when its home can be told.
fn cache_path() -> Option<PathBuf> {
    codex_home().map(|home| home.join("models_cache.json"))
}

/// The folder Codex keeps its own state in, from `CODEX_HOME` or `~/.codex`.
fn codex_home() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("CODEX_HOME") {
        let path = PathBuf::from(home);
        if let Ok(rest) = path.strip_prefix("~") {
            #[cfg(windows)]
            return crate::windows::home_folder().map(|home| home.join(rest));
            #[cfg(not(windows))]
            return std::env::var_os("HOME").map(|home| PathBuf::from(home).join(rest));
        }
        return Some(path);
    }
    #[cfg(windows)]
    {
        crate::windows::home_folder().map(|home| home.join(".codex"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".codex"))
    }
}

/// When Codex last wrote its model catalog, in milliseconds since the Unix epoch.
fn cache_stamp(path: &Path) -> Option<u128> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    stamp_millis(value.get("fetched_at").and_then(Value::as_str)?)
}

/// Milliseconds since the Unix epoch for a UTC stamp such as
/// `2026-11-26T09:55:49.291707Z`, as Codex writes in its model catalog.
fn stamp_millis(stamp: &str) -> Option<u128> {
    let (date, rest) = stamp.trim().split_once('T')?;
    let clock = rest.strip_suffix('Z')?;
    let (clock, fraction) = match clock.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (clock, None),
    };
    let mut date = date.split('-');
    let year: i64 = date.next()?.parse().ok()?;
    let month: i64 = date.next()?.parse().ok()?;
    let day: i64 = date.next()?.parse().ok()?;
    if date.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut clock = clock.split(':');
    let hour: i64 = clock.next()?.parse().ok()?;
    let minute: i64 = clock.next()?.parse().ok()?;
    let second: i64 = clock.next()?.parse().ok()?;
    if clock.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let millis = match fraction {
        Some(fraction) => {
            if fraction.is_empty() || !fraction.chars().all(|digit| digit.is_ascii_digit()) {
                return None;
            }
            let mut digits: String = fraction.chars().take(3).collect();
            while digits.len() < 3 {
                digits.push('0');
            }
            digits.parse::<u128>().ok()?
        }
        None => 0,
    };
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    u128::try_from(seconds)
        .ok()?
        .checked_mul(1_000)?
        .checked_add(millis)
}

/// Days since 1970-01-01 for a date in the proleptic Gregorian calendar, as Howard
/// Hinnant's `days_from_civil` counts them.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Milliseconds since the Unix epoch now, or 0 when the clock is before it.
fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or(0)
}

/// The name a person reads for one of Codex's efforts. Codex gives no display name for an
/// effort, only its id, so it is written plainly: `low` is `Low`, `xhigh` is `Extra high`.
fn effort_name(effort: &str) -> String {
    match effort {
        "xhigh" => "Extra high".to_string(),
        _ => {
            let mut letters = effort.chars();
            match letters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + letters.as_str(),
                None => String::new(),
            }
        }
    }
}
