//! An order that was asked to be paid in a chat, as it stands now.

use blank_core::{Filter, ListQuery};
use blank_protocol::whatsapp::{
    ListOf, PaidAgain, PaymentLine, PaymentNow, PaymentState, RefundNow, RefundState,
};
use blank_whatsapp::{Content, Money, OrderState, Payment, SentSpecial};

use crate::whatsapp::parts::{MenuChoice, MenuLine, StateTone, When};

/// The key of the line in the menu that gives the money back.
pub const REFUND: &str = "refund";

/// The order that a message asks to be paid, when it is such a message.
pub fn order_in(content: &Content) -> Option<&Payment> {
    match content {
        Content::Payment(payment) => Some(payment),
        Content::Template(sent) => match &sent.special {
            Some(SentSpecial::Payment(payment)) => Some(payment),
            _ => None,
        },
        _ => None,
    }
}

/// Asks for the order with this number.
pub fn of_order(number: &str) -> ListOf {
    let filter = Filter {
        column: "order_number".to_string(),
        keep: vec![number.to_string()],
        from: None,
        to: None,
    };
    ListOf {
        find: ListQuery {
            filters: vec![filter],
            ..ListQuery::default()
        },
        from: 0,
        count: 1,
    }
}

/// How an order stands.
#[derive(Clone, PartialEq, Eq)]
pub struct OrderNow {
    pub state: PaymentState,
    /// Since when, in seconds since 1970.
    pub at: i64,
    /// How it was paid, such as UPI.
    with: Option<String>,
    /// What the customer was told last about the order itself.
    pub step: Option<OrderState>,
    /// What went back to the customer, or is on its way to them, the oldest first.
    pub refunds: Vec<RefundNow>,
    /// What the customer paid for it again, the oldest first.
    pub again: Vec<PaidAgain>,
    /// Only the business itself can give the money back, in its own UPI app.
    by_upi: bool,
}

impl From<PaymentNow> for OrderNow {
    fn from(now: PaymentNow) -> Self {
        Self {
            state: now.state,
            at: now.at,
            with: now.with,
            step: now.step,
            refunds: now.refunds,
            again: now.again,
            by_upi: now.by_upi,
        }
    }
}

impl From<&PaymentLine> for OrderNow {
    fn from(line: &PaymentLine) -> Self {
        Self {
            state: line.state,
            ..Self::waiting(line.at)
        }
    }
}

impl OrderNow {
    /// An order that nobody has paid yet, asked for at this moment.
    pub fn waiting(at: i64) -> Self {
        Self {
            state: PaymentState::Waiting,
            at,
            with: None,
            step: None,
            refunds: Vec::new(),
            again: Vec::new(),
            by_upi: false,
        }
    }

    /// The customer has paid, whatever became of the money since.
    pub fn was_paid(&self) -> bool {
        matches!(self.state, PaymentState::Paid | PaymentState::Refunded)
    }

    /// The colour and the word for the payment.
    pub fn mark(&self) -> (StateTone, &'static str) {
        match self.state {
            PaymentState::Waiting => (StateTone::Waits, "Waiting for payment"),
            PaymentState::Paid => (StateTone::Good, "Paid"),
            // The lines of the refunds say the rest.
            PaymentState::Refunded if !self.refunds.is_empty() => (StateTone::Good, "Paid"),
            PaymentState::Failed => (StateTone::Bad, "Payment failed"),
            PaymentState::NotPaidInTime => (StateTone::Bad, "Not paid in time"),
            PaymentState::Canceled => (StateTone::Still, "Canceled"),
            PaymentState::Refunded => (StateTone::Still, "Refunded"),
        }
    }

    /// The quiet words behind it, for an order that can be paid until `until`.
    pub fn since(&self, until: Option<i64>) -> Option<String> {
        let on = |at: i64| When::at(at).full_date_and_time();
        Some(match self.state {
            PaymentState::Waiting => format!("until {}", on(until?)),
            PaymentState::Canceled => return None,
            PaymentState::Refunded if self.refunds.is_empty() => return None,
            PaymentState::Paid | PaymentState::Refunded => {
                paid_words(self.with.as_deref(), self.at)
            }
            PaymentState::Failed => match until {
                Some(until) => format!("{}. They can try again until {}.", on(self.at), on(until)),
                None => on(self.at),
            },
            PaymentState::NotPaidInTime => {
                format!("It ended on {}.", on(until.unwrap_or(self.at)))
            }
        })
    }

    /// The states the order can be put in now.
    pub fn next(&self) -> Vec<OrderState> {
        match (self.state, self.step) {
            (PaymentState::Canceled, _) => Vec::new(),
            (_, Some(step)) => step.next(),
            (_, None) => OrderState::ALL.to_vec(),
        }
    }

    /// The lines of a menu with the states that can come next.
    pub fn steps(&self) -> Vec<MenuChoice> {
        let steps = self.next().into_iter().map(|state| {
            let choice = MenuChoice::new(state.name(), state.name());
            match state {
                OrderState::Canceled if self.was_paid() => {
                    choice.disabled(true).more("Already paid")
                }
                _ => choice,
            }
        });
        steps.collect()
    }

    /// The number of what goes back before the order's own money: what came again, as long as
    /// something of it is left.
    pub fn goes_first(&self, paid: &Money) -> Option<String> {
        let numbers = self.again.iter().map(|again| &again.number);
        let mut left = numbers.filter(|number| self.left(paid, Some(number)).amount > 0);
        left.next().cloned()
    }

    /// What of `paid` didn't go back, and isn't on its way either. It is the order's own money,
    /// or what came again under this number.
    pub fn left(&self, paid: &Money, again: Option<&str>) -> Money {
        let again = again.and_then(|number| self.again.iter().find(|again| again.number == number));
        let refunds = again.map_or(&self.refunds, |again| &again.refunds).iter();
        let back = refunds.filter(|refund| refund.state != RefundState::Failed);
        let back: i64 = back.map(|refund| refund.amount.amount).sum();
        let left = match self.state {
            PaymentState::Refunded if again.is_none() => 0,
            _ => (paid.amount - back).max(0),
        };
        Money {
            amount: left,
            currency: paid.currency.clone(),
        }
    }

    /// Everything that can be done with the order, for which the customer pays `total`.
    pub fn menu(&self, total: &Money) -> Vec<MenuLine> {
        let steps = self.steps();
        let mut lines = Vec::new();
        if !steps.is_empty() {
            lines.push(MenuLine::Heading("Update the order".into()));
            lines.extend(steps.into_iter().map(MenuLine::from));
        }
        if self.was_paid() {
            if !lines.is_empty() {
                lines.push(MenuLine::Separator);
            }
            let refund = MenuChoice::new(REFUND, "Refund");
            let all_back = self.goes_first(total).is_none() && self.left(total, None).amount == 0;
            lines.push(MenuLine::from(match (self.by_upi, all_back) {
                (true, _) => refund.disabled(true).more("Refund from your UPI app"),
                (false, true) => refund.disabled(true).more("Done"),
                (false, false) => refund,
            }));
        } else if lines.is_empty() {
            let nothing = MenuChoice::new("nothing", "Nothing more to do");
            lines.push(MenuLine::from(nothing.disabled(true)));
        }
        lines
    }
}

/// How it was paid, and when.
fn paid_words(with: Option<&str>, at: i64) -> String {
    let at = When::at(at).full_date_and_time();
    match with {
        Some(with) => format!("with {with}, {at}"),
        None => at,
    }
}

/// The colour and the word for money that came again, and the quiet words behind it.
pub fn again_line(again: &PaidAgain) -> ((StateTone, &'static str), Option<String>) {
    let words = paid_words(again.with.as_deref(), again.at);
    ((StateTone::Attention, "Paid again"), Some(words))
}

/// The colour and the word for money that goes back to the customer.
pub fn refund_mark(refund: &RefundNow) -> (StateTone, &'static str) {
    match refund.state {
        RefundState::OnItsWay => (StateTone::Waits, "Refund on its way"),
        RefundState::Refunded => (StateTone::Still, "Refunded"),
        RefundState::Failed => {
            let words = "The refund didn't go through. Try again.";
            (StateTone::Bad, words)
        }
    }
}

/// How much it is, how fast it goes and when that was. Of one that failed there is nothing more
/// to say.
pub fn refund_words(refund: &RefundNow) -> Option<String> {
    if refund.state == RefundState::Failed {
        return None;
    }
    let speed = if refund.instant { "instant" } else { "normal" };
    let at = When::at(refund.at).full_date_and_time();
    Some(format!("{}, {speed}, {at}", refund.amount))
}
