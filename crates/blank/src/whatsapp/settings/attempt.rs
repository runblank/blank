//! One try to connect a number: Blank opens Meta's page in the browser and waits until
//! somebody has finished there.

use std::time::Duration;

use blank_client::open_in_browser;
use blank_protocol::{
    call::{self, Method},
    whatsapp::{AttemptOf, ConnectBegin, ConnectState},
};
use gpui::{App, AppContext, AsyncApp, Context, EventEmitter, Task, WeakEntity};

use crate::whatsapp::Frame;

/// How often Blank asks whether somebody has finished in the browser.
const ASKS_EVERY: Duration = Duration::from_secs(2);

/// How many asks in a row may go wrong before the try counts as failed.
const MOST_MISSES: usize = 5;

/// How a try ended.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum AttemptEvent {
    /// The number is connected under this name.
    Connected { number: String, phone: String },
}

/// The try that is under way, if one is.
pub(super) struct Attempt {
    frame: Frame,
    /// The wait for the browser. Dropping it ends the wait.
    waiting: Option<Task<()>>,
}

impl EventEmitter<AttemptEvent> for Attempt {}

impl Attempt {
    pub(super) fn new(frame: Frame) -> Self {
        Self {
            frame,
            waiting: None,
        }
    }

    /// Whether somebody is to finish in the browser.
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// Opens Meta's page in the browser and waits for what comes of it.
    pub(super) fn begin(&mut self, asked: ConnectBegin, cx: &mut Context<Self>) {
        if self.is_waiting() {
            return;
        }
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let ended = connect(&this, asked, cx).await;
            this.update(cx, |this, cx| this.ended(ended, cx)).ok();
        }));
        cx.notify();
    }

    fn ask<M: Method>(&self, asked: M::Params, cx: &App) -> Option<Task<anyhow::Result<M::Answer>>>
    where
        M::Answer: Send + 'static,
    {
        self.frame.store()?.read(cx).whatsapp_ask::<M>(asked, cx)
    }

    fn ended(&mut self, ended: anyhow::Result<ConnectState>, cx: &mut Context<Self>) {
        self.waiting = None;
        if let Ok(ConnectState::Connected { number, phone }) = ended {
            cx.emit(AttemptEvent::Connected { number, phone });
        }
        cx.notify();
    }
}

/// Begins at the server, opens the browser, and asks again and again how it stands until
/// something has come of it.
async fn connect(
    this: &WeakEntity<Attempt>,
    asked: ConnectBegin,
    cx: &mut AsyncApp,
) -> anyhow::Result<ConnectState> {
    let begun = this
        .update(cx, |this, cx| {
            this.ask::<call::WhatsAppConnectBegin>(asked, cx)
        })?
        .ok_or_else(|| anyhow::anyhow!("The workspace is not open."))?
        .await?;
    let named = AttemptOf {
        attempt: begun.attempt,
    };
    cx.background_spawn(async move { open_in_browser(&begun.url) })
        .await?;
    let mut missed = 0;
    loop {
        cx.background_executor().timer(ASKS_EVERY).await;
        let asked = this.update(cx, |this, cx| {
            this.ask::<call::WhatsAppConnectState>(named.clone(), cx)
        })?;
        // While the workspace is closed nobody can say, and the browser goes on.
        let Some(asked) = asked else {
            continue;
        };
        match asked.await {
            Ok(ConnectState::Waiting) => missed = 0,
            Ok(ended) => return Ok(ended),
            Err(error) if missed + 1 == MOST_MISSES => return Err(error),
            Err(_) => missed += 1,
        }
    }
}
