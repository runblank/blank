//! What the screens of WhatsApp show, read from its tables as the person who asks.

use blank_db::{WhatsAppFind, WhatsAppPart};
use blank_protocol::{
    Failure, code,
    whatsapp::{ListOf, Listed},
};
use blank_whatsapp::FileRef;

pub(super) mod calls;
pub(super) mod numbers;
pub(super) mod standing;

pub(super) fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}

fn find(asked: ListOf) -> WhatsAppFind {
    let ListOf { find, from, count } = asked;
    WhatsAppFind { find, from, count }
}

/// A part of a list, each row turned into what the screen shows.
fn listed<A, B>(part: WhatsAppPart<A>, shown: impl FnMut(A) -> B) -> Listed<B> {
    Listed {
        rows: part.rows.into_iter().map(shown).collect(),
        from: part.from,
        total: part.total,
        all: part.all,
    }
}

/// A count, which is never below zero.
fn whole(count: impl Into<i64>) -> u64 {
    count.into().try_into().unwrap_or_default()
}

/// A moment that is still to come.
fn ahead(until: Option<i64>) -> Option<i64> {
    until.filter(|until| *until > crate::shared::unix_secs() as i64)
}

/// A file that is known only by where it lies.
fn file_at(path: &str) -> FileRef {
    FileRef {
        path: Some(path.to_string()),
        name: path.rsplit('/').next().unwrap_or_default().to_string(),
        ..FileRef::default()
    }
}
