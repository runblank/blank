//! What Meta has stopped of the calls of a number, in words.

use blank_protocol::whatsapp::{Problem, Standing};
use blank_whatsapp::{Clock, refusals::chats::calls_stopped};

use crate::whatsapp::parts::When;

/// Why nobody can call from `number` now.
pub fn stopped_from(standing: &Standing, number: &str) -> Option<String> {
    let (from, to) = stopped_until(standing, number);
    let from = from?;
    Some(match to {
        Some(to) => {
            // From the earlier day on, only one of the two is still stopped.
            let until = When::at(from.min(to)).full_date();
            format!("Meta has stopped all calls to and from {number} until {until}.")
        }
        None => calls_stopped(number, from, &Clock::of(None)).why,
    })
}

/// What Meta has stopped of the calls from and to `number`.
pub fn stopped(standing: &Standing, number: &str) -> Option<String> {
    stopped_from(standing, number).or_else(|| {
        let until = When::at(stopped_until(standing, number).1?).full_date();
        Some(format!(
            "Meta has stopped calls to {number} until {until}. You can still call people."
        ))
    })
}

/// Until when calls from the number are stopped, and those to it.
fn stopped_until(standing: &Standing, number: &str) -> (Option<i64>, Option<i64>) {
    let mut both = (None, None);
    for problem in &standing.problems {
        match problem {
            Problem::CallsStopped { number: of, until } if of == number => both.0 = Some(*until),
            Problem::CallsInStopped { number: of, until } if of == number => both.1 = Some(*until),
            _ => {}
        }
    }
    both
}
