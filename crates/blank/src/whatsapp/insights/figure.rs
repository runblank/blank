//! The figures that Insights shows over time, and how each is written.

use blank_protocol::whatsapp::{Charged, Figures};
use blank_whatsapp::Money;

use crate::whatsapp::{
    InsightsPart,
    parts::{
        amount::{cost, count, each_cost},
        when::length,
    },
    templates::rows::percent,
};

/// One figure of a part. A click on it shows it over time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Figure {
    Sent,
    Delivered,
    Received,
    Total,
    Marketing,
    Utility,
    Authentication,
    Replies,
    Calls,
    Minutes,
    CallsCost,
}

impl Figure {
    /// The figures of a part, the one that is shown at first before the others.
    pub(super) fn of_part(part: InsightsPart) -> &'static [Self] {
        match part {
            InsightsPart::Messages => &[Self::Sent, Self::Delivered, Self::Received],
            InsightsPart::Cost => &[
                Self::Total,
                Self::Marketing,
                Self::Utility,
                Self::Authentication,
                Self::Replies,
            ],
            InsightsPart::Calls => &[Self::Calls, Self::Minutes, Self::CallsCost],
        }
    }

    pub(super) fn words(self) -> &'static str {
        match self {
            Self::Sent => "Sent",
            Self::Delivered => "Delivered",
            Self::Received => "Received",
            Self::Total => "Total",
            Self::Marketing => "Marketing",
            Self::Utility => "Utility",
            Self::Authentication => "Authentication",
            Self::Replies => "Replies",
            Self::Calls => "Calls",
            Self::Minutes => "Minutes",
            Self::CallsCost => "Cost",
        }
    }

    pub(super) fn is_cost(self) -> bool {
        !matches!(
            self,
            Self::Sent | Self::Delivered | Self::Received | Self::Calls | Self::Minutes
        )
    }

    /// The figure itself. A cost is in whole units of a currency that has `unit` small ones.
    pub(super) fn of(self, figures: &Figures, unit: f64) -> f64 {
        let cost = |smallest: i64| smallest as f64 / unit;
        match self {
            Self::Sent => (figures.templates + figures.sent_replies) as f64,
            Self::Delivered => figures.delivered as f64,
            Self::Received => figures.received as f64,
            Self::Total => cost(messages_cost(figures)),
            Self::Marketing => cost(figures.marketing.cost),
            Self::Utility => cost(figures.utility.cost),
            Self::Authentication => cost(figures.authentication.cost),
            Self::Replies => cost(figures.replies.cost),
            Self::Calls => (figures.calls_in + figures.calls_out) as f64,
            Self::Minutes => (figures.seconds_in + figures.seconds_out) as f64 / 60.0,
            Self::CallsCost => cost(figures.calls_cost),
        }
    }

    /// Writes a value that [`Figure::of`] gave.
    pub(super) fn written(self, value: f64, unit: f64, currency: &str) -> String {
        match self.is_cost() {
            true => cost((value * unit).round() as i64, currency),
            false => count(value.round() as u64),
        }
    }

    /// Writes the figure of the whole time. What is charged and still less than the smallest
    /// coin is not nothing.
    pub(super) fn whole(self, total: &Figures, currency: &str) -> String {
        let unit = unit_of(currency);
        let kind = match self {
            Self::Marketing => total.marketing,
            Self::Utility => total.utility,
            Self::Authentication => total.authentication,
            Self::Replies => total.replies,
            _ => Charged::default(),
        };
        match kind.charged > 0 && kind.cost == 0 {
            true => each_cost(0, kind.charged, currency),
            false => self.written(self.of(total, unit), unit, currency),
        }
    }

    /// What stands under the figure: which part of the first one it is, or how long a call was.
    pub(super) fn under(self, total: &Figures) -> Option<String> {
        let sent = total.templates + total.sent_replies;
        let calls = total.calls_in + total.calls_out;
        let seconds = total.seconds_in + total.seconds_out;
        let share = |part: u64, whole: u64| (whole > 0).then(|| percent(part, whole));
        let of_cost = |cost: i64| {
            let whole = messages_cost(total).max(0).unsigned_abs();
            share(cost.max(0).unsigned_abs(), whole)
        };
        match self {
            Self::Delivered => share(total.delivered, sent),
            Self::Marketing => of_cost(total.marketing.cost),
            Self::Utility => of_cost(total.utility.cost),
            Self::Authentication => of_cost(total.authentication.cost),
            Self::Replies => of_cost(total.replies.cost),
            Self::Minutes => {
                let each = (seconds + calls / 2).checked_div(calls)?;
                Some(format!("{} each", length(each)))
            }
            _ => None,
        }
    }
}

/// What all messages cost together.
fn messages_cost(figures: &Figures) -> i64 {
    let kinds = [
        figures.marketing,
        figures.utility,
        figures.authentication,
        figures.replies,
    ];
    kinds.iter().map(|kind| kind.cost).sum()
}

/// How many of the smallest units one whole unit of a currency has.
pub(super) fn unit_of(currency: &str) -> f64 {
    Money::of(1.0, currency).map_or(1, |unit| unit.amount.max(1)) as f64
}
