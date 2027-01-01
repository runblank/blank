//! How a flow stands at Meta, and what Meta tells about it by itself.

use serde_json::Value;

use crate::account::moment;

/// The kind of change that is about a flow.
pub const FLOW_FIELD: &str = "flows";

/// How a flow stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowStands {
    Draft,
    Published,
    /// It goes out only a few times an hour.
    SlowedDown,
    Stopped,
    Deprecated,
}

impl FlowStands {
    const ALL: [(FlowStands, &str, &str); 5] = [
        (FlowStands::Draft, "draft", "DRAFT"),
        (FlowStands::Published, "published", "PUBLISHED"),
        (FlowStands::SlowedDown, "slowed down", "THROTTLED"),
        (FlowStands::Stopped, "stopped", "BLOCKED"),
        (FlowStands::Deprecated, "deprecated", "DEPRECATED"),
    ];

    /// The state as it is kept.
    pub fn name(self) -> &'static str {
        let found = Self::ALL.iter().find(|(stands, ..)| *stands == self);
        found.map_or("draft", |(_, name, _)| name)
    }

    /// The state with this name.
    pub fn of(name: &str) -> FlowStands {
        let found = Self::ALL.iter().find(|(_, known, _)| *known == name);
        found.map_or(FlowStands::Draft, |(stands, ..)| *stands)
    }

    /// Reads Meta's word for it.
    pub fn read(status: &str) -> Option<FlowStands> {
        let found = Self::ALL.iter().find(|(.., word)| *word == status);
        found.map(|(stands, ..)| *stands)
    }
}

/// One flow in Meta's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowAtMeta {
    pub id: String,
    pub name: String,
    pub stands: FlowStands,
}

impl FlowAtMeta {
    /// What Meta has to be asked for.
    pub const FIELDS: &'static str = "id,name,status";

    pub fn read(said: &Value) -> Option<FlowAtMeta> {
        Some(FlowAtMeta {
            id: said["id"].as_str()?.to_string(),
            name: said["name"].as_str()?.to_string(),
            stands: FlowStands::read(said["status"].as_str()?)?,
        })
    }
}

/// One thing Meta told about a flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowNews {
    /// Meta's id of the account and of the flow.
    pub account: String,
    pub id: String,
    /// When Meta told it, in seconds since 1970 (UTC).
    pub at: i64,
    pub said: FlowSaid,
    /// Meta's own words.
    pub words: Option<String>,
}

/// What Meta told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowSaid {
    Stands(FlowStands),
    /// People can't use it well. Meta may slow it down or stop it.
    Warns,
    /// That is over.
    FineAgain,
}

impl FlowNews {
    /// Reads one change out of an event. Nothing when it can't be read.
    pub fn read(entry: &Value, change: &Value) -> Option<FlowNews> {
        let value = &change["value"];
        let said = match value["event"].as_str()? {
            "FLOW_STATUS_CHANGE" => {
                FlowSaid::Stands(FlowStands::read(value["new_status"].as_str()?)?)
            }
            _ if value["alert_state"] == "DEACTIVATED" => FlowSaid::FineAgain,
            _ => FlowSaid::Warns,
        };
        Some(FlowNews {
            account: entry["id"].as_str()?.to_string(),
            id: value["flow_id"].as_str()?.to_string(),
            at: moment(&entry["time"])?,
            said,
            words: value["message"].as_str().map(str::to_string),
        })
    }
}
