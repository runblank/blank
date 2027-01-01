//! What the screens of WhatsApp show, read from its tables as the person who asks.

use blank_protocol::{Failure, code};

pub(super) mod standing;

fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}
