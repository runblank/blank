//! Calls as Meta tells of them: that one begins, how far it got and what was kept of it.

use serde_json::Value;

use super::{Who, text};
use crate::account::moment;

/// One thing that happened to a call. It has no `Debug`, like everything here.
#[derive(Clone, PartialEq, Eq)]
pub struct CallCame {
    /// Meta's id of the call.
    pub id: String,
    /// In seconds since 1970 (UTC).
    pub at: i64,
    /// The customer, when Meta says who it is.
    pub who: Option<Who>,
    /// Whether the customer called. Missing when Meta doesn't say.
    pub from_customer: Option<bool>,
    pub said: CallSaid,
}

/// What happened.
#[derive(Clone, PartialEq, Eq)]
pub enum CallSaid {
    /// It begins. `sound` is Meta's offer for a customer's call and its answer for one of the
    /// business. It is missing when the phone system of the business takes the call.
    Begun { sound: Option<String> },
    /// It rings at the customer.
    Rings,
    /// The customer took it.
    Taken,
    /// The customer declined it.
    Declined,
    /// It is over.
    Ended {
        /// From when and for how many seconds they talked. Missing when nobody took it.
        talked: Option<(i64, u32)>,
    },
    /// Its recording can be fetched, by Meta's id of the file.
    Recorded { file: String },
    /// The same for what was said in it.
    Written { file: String },
}

impl CallCame {
    /// Reads one of the calls in a change. Gives nothing when it can't be read.
    pub fn read(value: &Value, call: &Value) -> Option<CallCame> {
        let from_customer = match call["direction"].as_str() {
            Some("USER_INITIATED") => Some(true),
            Some("BUSINESS_INITIATED") => Some(false),
            _ => None,
        };
        let who = match from_customer {
            Some(true) => Who::named(&call["from"], &call["from_user_id"]),
            Some(false) => Who::named(&call["to"], &call["to_user_id"]),
            None => None,
        };
        let file = |file: &Value| text(&file["id"]).map(str::to_string);
        let at = moment(&call["timestamp"])?;
        Some(CallCame {
            id: text(&call["id"])?.to_string(),
            at,
            who: who.map(|who| who.with_contact(value, true)),
            from_customer,
            said: match call["event"].as_str()? {
                "connect" | "call_created" => CallSaid::Begun {
                    sound: text(&call["session"]["sdp"]).map(str::to_string),
                },
                "terminate" => CallSaid::Ended {
                    talked: talked(call, at),
                },
                "call_recording_available" => CallSaid::Recorded {
                    file: file(&call["call_recording"]["audio"])?,
                },
                "call_transcription_available" => CallSaid::Written {
                    file: file(&call["call_transcript"]["document"])?,
                },
                _ => return None,
            },
        })
    }

    /// Reads how far a call of the business got.
    pub fn of_status(value: &Value, status: &Value) -> Option<CallCame> {
        let who = Who::named(&status["recipient_id"], &status["recipient_user_id"]);
        Some(CallCame {
            id: text(&status["id"])?.to_string(),
            at: moment(&status["timestamp"])?,
            who: who.map(|who| who.with_contact(value, true)),
            from_customer: Some(false),
            said: match status["status"].as_str()? {
                "RINGING" => CallSaid::Rings,
                "ACCEPTED" => CallSaid::Taken,
                "REJECTED" => CallSaid::Declined,
                _ => return None,
            },
        })
    }
}

/// How long they talked. Meta only says it of a call that was taken.
fn talked(call: &Value, ended: i64) -> Option<(i64, u32)> {
    let seconds = call["duration"].as_u64()?.try_into().ok()?;
    let from = moment(&call["start_time"]).unwrap_or(ended - i64::from(seconds));
    Some((from, seconds))
}

/// One thing said in a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spoken {
    pub by_customer: bool,
    pub text: String,
}

/// What was said in a call, in its order, out of the file Meta makes of it. Meta hears each
/// side apart, the business first. Gives nothing when it is no such file.
pub fn spoken(file: &Value) -> Option<Vec<Spoken>> {
    let all = file["transcript"]["segments"].as_array()?;
    let one = |said: &Value| {
        let by_customer = match said["channel"].as_u64() {
            Some(side) => side == 1,
            None => said["speaker"] == "Customer",
        };
        let text = text(&said["text"])?.trim().to_string();
        Some(Spoken { by_customer, text })
    };
    Some(all.iter().filter_map(one).collect())
}
