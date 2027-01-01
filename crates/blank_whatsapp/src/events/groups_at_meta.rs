//! Groups as Meta has them when it is asked: what one is called, who is in it, and who wants to
//! be.

use serde_json::Value;

use super::{
    Who,
    groups::{named, people},
    text, written,
};
use crate::account::moment;

/// A group at Meta. It has no `Debug`, like everything here.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupAtMeta {
    pub name: String,
    pub about: String,
    /// Each person has to be let in.
    pub approved: bool,
    /// WhatsApp closed it.
    pub closed: bool,
    /// In seconds since 1970 (UTC).
    pub made_at: i64,
    pub people: Vec<Who>,
}

impl GroupAtMeta {
    /// What Meta is asked for.
    pub const FIELDS: &str = "subject,description,participants,total_participant_count,\
                              join_approval_mode,suspended,creation_timestamp";

    pub fn read(said: &Value) -> Option<GroupAtMeta> {
        let (people, count) = (
            people(&said["participants"]),
            &said["total_participant_count"],
        );
        let count = count.as_i64().or_else(|| count.as_str()?.parse().ok());
        // A list that is missing doesn't say that nobody is in the group.
        if people.is_empty() && count != Some(0) {
            return None;
        }
        Some(GroupAtMeta {
            name: text(&said["subject"])?.to_string(),
            about: written(&said["description"]),
            approved: said["join_approval_mode"]
                .as_str()
                .is_some_and(|mode| mode.eq_ignore_ascii_case("approval_required")),
            closed: said["suspended"] == true || said["suspended"] == "true",
            made_at: moment(&said["creation_timestamp"])?,
            people,
        })
    }
}

/// Somebody who wants to join a group, as Meta lists them: Meta's id of that, and since when.
pub fn wish_at_meta(said: &Value) -> Option<(Who, String, i64)> {
    let wish = text(&said["join_request_id"])?.to_string();
    Some((named(said)?, wish, moment(&said["creation_timestamp"])?))
}
