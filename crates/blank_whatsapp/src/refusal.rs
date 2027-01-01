//! Why something can't be done, in the words a person reads.

use serde::{Deserialize, Serialize};

/// Why a function says no, or what is wrong in a form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    /// The words on screen.
    pub why: String,
    /// For an agent: what to do instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// Which field of the form, when it belongs to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// The field is still empty. A form says so only once the person wants to go on.
    #[serde(default, skip_serializing_if = "is_false")]
    pub empty: bool,
    /// Shown, but it doesn't stop anything.
    #[serde(default, skip_serializing_if = "is_false")]
    pub warns: bool,
    /// What Blank can put right by itself when the person asks for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
}

/// A small mistake that Blank can put right by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    /// Number the variables in the order they stand in.
    Renumber,
    /// Put https:// before the address.
    AddHttps,
    /// Leave one empty line where there are more.
    RemoveEmptyLines,
}

impl Refusal {
    /// A no that belongs to no field.
    pub fn new(why: impl Into<String>) -> Refusal {
        Refusal {
            why: why.into(),
            ..Refusal::default()
        }
    }

    /// Something wrong in one field of a form.
    pub fn at(field: impl Into<String>, why: impl Into<String>) -> Refusal {
        Refusal {
            at: Some(field.into()),
            ..Refusal::new(why)
        }
    }

    /// A field that has to be filled in and is still empty.
    pub fn empty(field: impl Into<String>, why: impl Into<String>) -> Refusal {
        Refusal {
            empty: true,
            ..Refusal::at(field, why)
        }
    }

    /// The same, but it only warns.
    pub fn warning(self) -> Refusal {
        Refusal {
            warns: true,
            ..self
        }
    }

    /// The same, with what an agent can do instead.
    pub fn next(self, next: impl Into<String>) -> Refusal {
        Refusal {
            next: Some(next.into()),
            ..self
        }
    }

    /// The same, with what Blank can put right.
    pub fn fix(self, fix: Fix) -> Refusal {
        Refusal {
            fix: Some(fix),
            ..self
        }
    }
}

/// Whether any of these stops what was asked for.
pub fn stops(refusals: &[Refusal]) -> bool {
    refusals.iter().any(|refusal| !refusal.warns)
}

fn is_false(value: &bool) -> bool {
    !value
}
