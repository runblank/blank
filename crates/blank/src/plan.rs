//! The prices for Cloud and the state the upgrade page shows.

/// The most seats one business may have.
pub const MAX_SEATS: u32 = 100;

/// Prices for Cloud as the service gives them, in cents a month.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prices {
    /// Whether Cloud can be bought. Until then the upgrade page registers interest.
    pub open: bool,
    /// The price of the included seats each month.
    pub base: u32,
    /// The price of each seat past the included ones each month.
    pub seat: u32,
    /// The seats included in the base price.
    pub included: u32,
}

impl Prices {
    /// The fewest seats a business may have: one, and never fewer than the included seats.
    pub fn fewest_seats(self) -> u32 {
        self.included.clamp(1, MAX_SEATS)
    }

    /// Keeps `seats` between the fewest seats and the most one business may have.
    pub fn clamp_seats(self, seats: u32) -> u32 {
        seats.clamp(self.fewest_seats(), MAX_SEATS)
    }

    /// The total price each month for `seats` seats, in cents.
    pub fn total(self, seats: u32) -> u32 {
        let extra = seats.saturating_sub(self.included);
        self.base.saturating_add(self.seat.saturating_mul(extra))
    }
}

/// Where paying for Cloud stands on the upgrade page, or registering interest in it before
/// it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentState {
    /// The page offers to continue to payment, or to register interest.
    Ready,
    /// The page waits for the payment in the browser.
    Waiting,
    /// The payment page could not be opened.
    Unreachable,
    /// The interest is on its way to us.
    Registering,
    /// The interest reached us.
    Registered,
    /// The interest did not reach us.
    NotRegistered,
}

impl PaymentState {
    /// Whether something is under way, so the number of seats has to stay.
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Waiting | Self::Registering)
    }
}

/// What the upgrade page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpgradeState {
    /// The prices the page is made from.
    pub prices: Prices,
    /// The number of seats, all together.
    pub seats: u32,
    /// Where paying stands.
    pub payment: PaymentState,
}

impl UpgradeState {
    /// The page at `prices`, starting at the fewest seats.
    pub fn new(prices: Prices) -> Self {
        Self {
            prices,
            seats: prices.fewest_seats(),
            payment: PaymentState::Ready,
        }
    }
}

/// What Cloud holds for a business whose owner already pays, once that is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudPlan {
    /// Cloud holds nothing yet.
    NotMoved,
    /// Cloud holds the business.
    Moved,
}

/// `cents` written as money: whole dollars without cents, another amount with two.
pub fn money(cents: u32) -> String {
    let dollars = cents / 100;
    let remainder = cents % 100;
    if remainder == 0 {
        format!("${dollars}")
    } else {
        format!("${dollars}.{remainder:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::money;

    #[test]
    fn money_shows_cents_only_when_there_are_some() {
        assert_eq!(money(0), "$0");
        assert_eq!(money(5), "$0.05");
        assert_eq!(money(49), "$0.49");
        assert_eq!(money(1200), "$12");
        assert_eq!(money(4900), "$49");
        assert_eq!(money(4950), "$49.50");
        assert_eq!(money(4955), "$49.55");
    }
}
