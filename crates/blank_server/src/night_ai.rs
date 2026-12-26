//! Keeping the AI's own programs current on a machine at night.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use tokio::time::sleep;

use crate::{
    machine::is_quiet,
    night_ai_run::{place, update},
    shared::Shared,
};

const LOOK_EVERY: Duration = Duration::from_secs(5);
const OPENING_WAIT: Duration = Duration::from_millis(200);
const WEEK_FILE: &str = ".blank-ai-update";
const PROGRAMS: [&str; 2] = ["claude", "codex"];

fn week_key(now: &blank_db::Now) -> String {
    let y = i64::from(now.year) - i64::from(now.month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(now.month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(now.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    format!("{}", days.div_euclid(7))
}

fn read_week(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

fn write_week(path: &Path, week: &str) {
    let temp = path.with_extension("tmp");
    if fs::write(&temp, week).is_ok() {
        let _ = fs::rename(&temp, path);
    }
}

/// Once a week, in the night and while quiet, lets each AI program update itself.
pub(crate) async fn work(shared: Arc<Shared>, state_dir: PathBuf, ai_user: Option<String>) {
    let week_file = state_dir.join(WEEK_FILE);
    let mut remembered = read_week(&week_file);
    loop {
        let Some(db) = shared.database() else {
            sleep(OPENING_WAIT).await;
            continue;
        };
        let Ok(now) = db.now().await else {
            sleep(LOOK_EVERY).await;
            continue;
        };
        let week = week_key(&now);
        if !(1..5).contains(&now.hour)
            || shared.up_phase() != "open"
            || remembered.as_deref() == Some(week.as_str())
            || !is_quiet(&shared).await
        {
            sleep(LOOK_EVERY).await;
            continue;
        }
        if let Some(place) = place(ai_user.as_deref()) {
            for program in PROGRAMS {
                let shared = shared.clone();
                let place = place.clone();
                let user = ai_user.clone();
                let name = program.to_string();
                let ok = tokio::task::spawn_blocking(move || {
                    update(&shared, &place, user.as_deref(), &name)
                })
                .await
                .unwrap_or(false);
                if ok {
                    tracing::info!(program, "an AI program updated itself");
                } else {
                    tracing::warn!(program, "an AI program did not update itself");
                }
            }
        }
        remembered = Some(week.clone());
        write_week(&week_file, &week);
        sleep(LOOK_EVERY).await;
    }
}
