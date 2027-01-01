//! WhatsApp on the server: what its screens ask for and the line to Meta.

#[allow(dead_code)]
mod key;
#[allow(dead_code)]
mod meta;
#[allow(dead_code)]
mod news;

/// What the server keeps for WhatsApp while it runs.
#[allow(dead_code)]
pub(crate) struct WhatsApp {
    meta: meta::Line,
    news: news::News,
}

impl WhatsApp {
    pub(crate) fn new() -> WhatsApp {
        WhatsApp {
            meta: meta::Line::new(),
            news: news::News::default(),
        }
    }
}
