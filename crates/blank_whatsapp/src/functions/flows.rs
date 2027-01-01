//! What can be done with flows.

use serde::{Deserialize, Serialize};

use crate::{Flow, FlowScreen, Refusal};

use super::{Stands, library};

/// Saves a draft of a flow.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveFlow {
    pub name: String,
    /// The list the answers are saved in. Missing when they are only shown in the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers_go_to: Option<String>,
    pub screens: Vec<FlowScreen>,
    /// From a form: what the message says that opens it, and the words on its button.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// From a form: the name it had before, when that changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

impl SaveFlow {
    pub fn flow(self) -> Flow {
        Flow {
            name: self.name,
            answers_go_to: self.answers_go_to,
            text: self.text,
            label: self.label,
            screens: self.screens,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFlow {
    pub draft: Flow,
    /// Empty when it can be published.
    pub mistakes: Vec<Refusal>,
    /// The columns the list gets once the flow is published.
    pub new_columns: Vec<String>,
}

library!(SaveFlow, "save_flow", Inside, Add "flows", SavedFlow);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishFlow {
    pub name: String,
}

library!(PublishFlow, "publish_flow", Inside, Change "flows", Stands);

/// Deletes a draft. A published flow can only be taken out of use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveFlow {
    pub name: String,
}

/// What was done: `deleted` or `deprecated`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    pub done: String,
}

library!(RemoveFlow, "remove_flow", Final, Delete "flows", Removed);
