//! Groups as Meta tells of them: that one is made, changed, closed or deleted, and who joins
//! and leaves.

use serde_json::Value;

use super::{Trouble, Who, text, written};
use crate::account::moment;

/// What Meta's news about groups is called.
pub const GROUP_FIELDS: [&str; 4] = [
    "group_lifecycle_update",
    "group_participants_update",
    "group_settings_update",
    "group_status_update",
];

/// One thing that happened to a group. It has no `Debug`, like everything here.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupCame {
    /// Meta's id of the group.
    pub group: String,
    /// Meta's id of what it was asked, when this is the answer.
    pub request: Option<String>,
    /// In seconds since 1970 (UTC).
    pub at: i64,
    pub said: GroupSaid,
}

/// What happened.
#[derive(Clone, PartialEq, Eq)]
pub enum GroupSaid {
    Made {
        name: String,
        about: String,
        /// The address that lets somebody join.
        link: Option<String>,
        /// Each person has to be let in.
        approved: bool,
    },
    NotMade {
        name: String,
        trouble: Trouble,
    },
    Deleted,
    NotDeleted(Trouble),
    /// What is different now, and why the rest isn't.
    Changed {
        name: Option<String>,
        about: Option<String>,
        photo: bool,
        trouble: Option<Trouble>,
    },
    /// WhatsApp closed it, or opened it again.
    Closed,
    OpenAgain,
    Joined(Vec<Who>),
    /// Somebody wants to join, with Meta's id of that, or no longer wants to.
    Asked(Who, String),
    TookItBack(Who, String),
    /// They left, or the business removed them. `stay` are the ones Meta didn't remove.
    Went {
        who: Vec<Who>,
        removed: bool,
        stay: Vec<(Who, Option<Trouble>)>,
    },
}

impl GroupCame {
    /// Reads one of the groups in a change. Gives nothing when it can't be read.
    pub fn read(said: &Value) -> Option<GroupCame> {
        let trouble = Trouble::read(&said["errors"]);
        let wish = || Some((named(said)?, text(&said["join_request_id"])?.to_string()));
        Some(GroupCame {
            group: text(&said["group_id"])?.to_string(),
            request: text(&said["request_id"]).map(str::to_string),
            at: moment(&said["timestamp"])?,
            said: match said["type"].as_str()? {
                "group_create" => {
                    let name = written(&said["subject"]);
                    match trouble {
                        Some(trouble) => GroupSaid::NotMade { name, trouble },
                        None => GroupSaid::Made {
                            name,
                            about: written(&said["description"]),
                            link: text(&said["invite_link"]).map(str::to_string),
                            approved: said["join_approval_mode"] == "approval_required",
                        },
                    }
                }
                "group_delete" => trouble.map_or(GroupSaid::Deleted, GroupSaid::NotDeleted),
                "group_settings_update" => changed(said, trouble),
                "group_suspend" => GroupSaid::Closed,
                "group_suspend_cleared" => GroupSaid::OpenAgain,
                "group_participants_add" => GroupSaid::Joined(people(&said["added_participants"])),
                "group_join_request_created" => {
                    let (who, wish) = wish()?;
                    GroupSaid::Asked(who, wish)
                }
                "group_join_request_revoked" => {
                    let (who, wish) = wish()?;
                    GroupSaid::TookItBack(who, wish)
                }
                "group_participants_remove" => GroupSaid::Went {
                    who: people(&said["removed_participants"]),
                    removed: said["initiated_by"] != "participant",
                    stay: stay(said, trouble.as_ref()),
                },
                _ => return None,
            },
        })
    }
}

fn changed(said: &Value, trouble: Option<Trouble>) -> GroupSaid {
    let parts = ["profile_picture", "group_subject", "group_description"];
    let [photo, name, about] = parts.map(|part| &said[part]);
    let done = |part: &Value| part["update_successful"] == true;
    let new = |part: &Value| done(part).then(|| written(&part["text"]));
    let mut all = [photo, name, about].into_iter();
    GroupSaid::Changed {
        name: new(name),
        about: new(about),
        photo: done(photo),
        // What is wrong with one part says more than what is said about all of them.
        trouble: all
            .find_map(|part| Trouble::read(&part["errors"]))
            .or(trouble),
    }
}

/// The ones Meta didn't remove. It names them as it was given them: by phone number or by id.
fn stay(said: &Value, trouble: Option<&Trouble>) -> Vec<(Who, Option<Trouble>)> {
    let all = said["failed_participants"].as_array().into_iter().flatten();
    let one = |one: &Value| {
        let given = text(&one["input"]);
        let is_phone =
            given.is_some_and(|given| given.starts_with(|c: char| c.is_ascii_digit() || c == '+'));
        let (none, input) = (&Value::Null, &one["input"]);
        let who = match is_phone {
            true => Who::named(input, &one["user_id"]),
            false => Who::named(none, &one["user_id"]).or_else(|| Who::named(none, input)),
        };
        let why = Trouble::read(&one["errors"]).or_else(|| trouble.cloned());
        Some((who?, why))
    };
    all.filter_map(one).collect()
}

pub(super) fn people(all: &Value) -> Vec<Who> {
    let all = all.as_array().into_iter().flatten();
    all.filter_map(named).collect()
}

/// Somebody in a group. Meta tells no names of them, only a username when they have one.
pub(super) fn named(one: &Value) -> Option<Who> {
    let who = Who::named(&one["wa_id"], &one["user_id"])?;
    Some(Who {
        username: text(&one["username"]).map(str::to_string),
        ..who
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn said(kind: &str, more: Value) -> Option<GroupSaid> {
        let mut said = json!({ "timestamp": "1750000000", "group_id": "g", "type": kind });
        said.as_object_mut()?.extend(more.as_object()?.clone());
        GroupCame::read(&said).map(|came| came.said)
    }

    #[test]
    fn what_went_wrong_stands_with_each_part() {
        let error = |code: i64| json!([{ "code": code, "title": "No" }]);
        let number = |trouble: Option<Trouble>| trouble.map(|trouble| trouble.number);
        let made = said(
            "group_create",
            json!({ "subject": "A", "errors": error(7) }),
        );
        assert!(matches!(made, Some(GroupSaid::NotMade { trouble, .. }) if trouble.number == 7));

        let more = json!({
            "group_subject": { "text": "B", "update_successful": true },
            "group_description": { "text": "C", "update_successful": false, "errors": error(8) },
            "errors": error(9),
        });
        let Some(GroupSaid::Changed {
            name,
            about,
            photo,
            trouble,
        }) = said("group_settings_update", more)
        else {
            panic!("a change");
        };
        assert_eq!((name.as_deref(), about, photo), (Some("B"), None, false));
        assert_eq!(number(trouble), Some(8));

        let more = json!({
            "initiated_by": "business",
            "removed_participants": [{ "input": "15550001", "wa_id": "15550001", "user_id": "US.1" }],
            "failed_participants": [
                { "input": "US.2" },
                { "input": "+15550003", "user_id": "US.3", "errors": error(5) },
            ],
            "errors": error(6),
        });
        let Some(GroupSaid::Went {
            who,
            removed: true,
            stay,
        }) = said("group_participants_remove", more)
        else {
            panic!("somebody went");
        };
        assert_eq!((who.len(), who[0].phone.as_deref()), (1, Some("+15550001")));
        let stay = stay.into_iter();
        let stay: Vec<_> = stay
            .map(|(who, why)| (who.id, who.phone, number(why)))
            .collect();
        let (two, three) = ("US.2".to_string(), "US.3".to_string());
        let phone = "+15550003".to_string();
        assert_eq!(
            stay,
            [
                (Some(two), None, Some(6)),
                (Some(three), Some(phone), Some(5))
            ]
        );
    }
}
