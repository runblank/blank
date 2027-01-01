//! What the screens of WhatsApp show, read from its tables as the person who asks.

use blank_protocol::{Failure, code};

pub(super) mod numbers;
pub(super) mod standing;

pub(super) fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}

/// A count, which is never below zero.
fn whole(count: impl Into<i64>) -> u64 {
    count.into().try_into().unwrap_or_default()
}

/// A moment that is still to come.
fn ahead(until: Option<i64>) -> Option<i64> {
    until.filter(|until| *until > crate::shared::unix_secs() as i64)
}
