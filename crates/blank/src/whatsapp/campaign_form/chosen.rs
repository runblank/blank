//! Who gets a campaign: one of the owner's lists, what narrows it, and people ticked by hand.

use std::{collections::BTreeMap, rc::Rc};

use blank_core::Json;
use blank_protocol::whatsapp::{AudienceOf, TemplateOf};
use blank_whatsapp::{Between, CampaignAudience, Keeps};
use gpui::SharedString;

use super::columns::Columns;
use crate::whatsapp::parts::{Picked, filter_asked};

/// Which rows of a list are ticked: all but some, or only some.
#[derive(Clone, Default, PartialEq)]
pub struct Ticks {
    only: bool,
    /// The keys of those rows, by how they are written.
    rows: BTreeMap<String, Json>,
}

impl Ticks {
    /// No row is ticked.
    pub fn nobody() -> Self {
        Self {
            only: true,
            rows: BTreeMap::new(),
        }
    }

    /// Only these rows, or all but the others.
    pub fn of(only: Vec<Json>, leave_out: Vec<Json>) -> Self {
        let has_only = !only.is_empty();
        let rows = if has_only { only } else { leave_out };
        let rows = rows.into_iter().map(|row| (row.to_string(), row));
        Self {
            only: has_only,
            rows: rows.collect(),
        }
    }

    pub fn has(&self, row: &Json) -> bool {
        self.rows.contains_key(&row.to_string()) == self.only
    }

    /// Ticks a row, or takes its tick away.
    pub fn set(&mut self, row: &Json, ticked: bool) {
        if ticked == self.only {
            self.rows.insert(row.to_string(), row.clone());
        } else {
            self.rows.remove(&row.to_string());
        }
    }

    pub fn is_nobody(&self) -> bool {
        self.only && self.rows.is_empty()
    }

    /// Whether somebody ticked people or took ticks away.
    pub fn by_hand(&self) -> bool {
        self.only || !self.rows.is_empty()
    }

    /// The keys of the only rows to take, and of those to leave out.
    fn written(&self) -> (Vec<Json>, Vec<Json>) {
        let rows = self.rows.values().cloned().collect();
        match self.only {
            true => (rows, Vec::new()),
            false => (Vec::new(), rows),
        }
    }
}

/// What one column of the list is narrowed to.
#[derive(Clone, PartialEq)]
pub struct Narrowed {
    pub column: SharedString,
    /// What stands above the column.
    pub title: SharedString,
    pub picked: Picked,
}

/// The audience of a campaign.
#[derive(Clone, PartialEq)]
pub struct Chosen {
    /// The list's id and its name.
    pub list: String,
    pub name: SharedString,
    pub columns: Rc<Columns>,
    pub narrowed: Vec<Narrowed>,
    pub ticks: Ticks,
    /// Where people come from who weren't ticked here, such as `Held back in Winter sale`.
    pub from: Option<SharedString>,
}

impl Chosen {
    /// Asks who gets it from `number`, and for `count` of these people after the first `from`.
    pub fn asked(
        &self,
        number: &str,
        template: Option<TemplateOf>,
        (from, count): (u64, u64),
    ) -> AudienceOf {
        let (only, leave_out) = self.ticks.written();
        let narrowed = self.narrowed.iter();
        AudienceOf {
            list: self.list.clone(),
            filters: narrowed
                .map(|one| filter_asked(&one.column, &one.picked))
                .collect(),
            only,
            leave_out,
            leave_out_campaign: None,
            number: number.to_string(),
            template,
            values: BTreeMap::new(),
            highest_price: None,
            search: None,
            everybody: false,
            all_keys: false,
            from,
            count,
        }
    }

    /// The same for the function that saves a campaign.
    pub fn saved(&self) -> CampaignAudience {
        let (only, leave_out) = self.ticks.written();
        let narrowed = self.narrowed.iter().map(|one| {
            let filter = filter_asked(&one.column, &one.picked);
            let keeps = match filter.keep.is_empty() {
                true => Keeps::Between(Between {
                    from: filter.from.map(Json::String),
                    to: filter.to.map(Json::String),
                }),
                false => Keeps::Values(filter.keep.into_iter().map(Json::String).collect()),
            };
            (filter.column, keeps)
        });
        CampaignAudience {
            list: self.name.to_string(),
            filters: narrowed.collect(),
            only,
            leave_out,
        }
    }

    /// What is said beside the name of the list: `Last order: before Oct 1, 2026`.
    pub fn words(&self) -> String {
        let narrowed = self.narrowed.iter().map(|one| {
            let picked = match &one.picked {
                Picked::Values(values) => {
                    let values: Vec<&str> = values.iter().map(|it| it.words.as_ref()).collect();
                    values.join(", ")
                }
                days => days.words().to_string(),
            };
            format!("{}: {picked}", one.title)
        });
        let by_hand = self.ticks.by_hand().then(|| "picked by hand".to_string());
        let by_hand = self.from.as_ref().map(ToString::to_string).or(by_hand);
        narrowed.chain(by_hand).collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_count_from_everybody_or_from_nobody() {
        let (one, other) = (Json::from(1), Json::from(2));
        let mut ticks = Ticks::default();
        ticks.set(&one, false);
        assert!(!ticks.has(&one) && ticks.has(&other) && ticks.by_hand());
        ticks.set(&one, true);
        assert!(ticks == Ticks::default());
        let mut ticks = Ticks::nobody();
        assert!(!ticks.has(&one) && ticks.is_nobody());
        ticks.set(&other, true);
        assert!(ticks.has(&other) && ticks.written() == (vec![other], Vec::new()));
    }
}
