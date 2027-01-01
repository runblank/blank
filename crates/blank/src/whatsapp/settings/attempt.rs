//! One try to connect a number: Blank opens Meta's page in the browser and waits until
//! somebody has finished there.

use std::time::Duration;

use blank_client::open_in_browser;
use blank_protocol::{
    call::{self, Method},
    whatsapp::{AttemptOf, ConnectBegin, ConnectState},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, WorkingRing, WorkingRingSize};
use gpui::{
    App, AsyncApp, Context, Div, EventEmitter, SharedString, Task, WeakEntity, div, prelude::*, px,
};

use crate::whatsapp::Frame;

/// How often Blank asks whether somebody has finished in the browser.
const ASKS_EVERY: Duration = Duration::from_secs(2);

/// How many asks in a row may go wrong before the try counts as failed.
const MOST_MISSES: usize = 5;

/// What is said when a try fails for a reason nobody gave.
pub(in crate::whatsapp) const DID_NOT_WORK: &str = "That didn't work. Try again.";

/// How a try ended.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum AttemptEvent {
    /// The number is connected under this name.
    Connected { number: String, phone: String },
    /// It is not connected. [`Attempt::failure`] says why, unless a person ended it.
    Ended,
}

/// The try that is under way, if one is.
pub(super) struct Attempt {
    frame: Frame,
    /// Its name at the server, once it has begun there.
    named: Option<AttemptOf>,
    /// The wait for the browser. Dropping it ends the wait.
    waiting: Option<Task<()>>,
    /// Why the last one did not work.
    failure: Option<SharedString>,
}

impl EventEmitter<AttemptEvent> for Attempt {}

impl Attempt {
    pub(super) fn new(frame: Frame) -> Self {
        Self {
            frame,
            named: None,
            waiting: None,
            failure: None,
        }
    }

    /// Whether somebody is to finish in the browser.
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// Why the last try did not work.
    pub(super) fn failure(&self) -> Option<SharedString> {
        self.failure.clone()
    }

    /// Opens Meta's page in the browser and waits for what comes of it.
    pub(super) fn begin(&mut self, asked: ConnectBegin, cx: &mut Context<Self>) {
        if self.is_waiting() {
            return;
        }
        self.failure = None;
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let ended = connect(&this, asked, cx).await;
            this.update(cx, |this, cx| this.ended(ended, cx)).ok();
        }));
        cx.notify();
    }

    /// Stops waiting, and tells the server to forget this try.
    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        self.failure = None;
        self.forget(cx);
        cx.emit(AttemptEvent::Ended);
        cx.notify();
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        let named = self.named.take();
        if let Some(told) =
            named.and_then(|named| self.ask::<call::WhatsAppConnectCancel>(named, cx))
        {
            told.detach();
        }
    }

    fn ask<M: Method>(&self, asked: M::Params, cx: &App) -> Option<Task<anyhow::Result<M::Answer>>>
    where
        M::Answer: Send + 'static,
    {
        self.frame.store()?.read(cx).whatsapp_ask::<M>(asked, cx)
    }

    fn ended(&mut self, ended: anyhow::Result<ConnectState>, cx: &mut Context<Self>) {
        self.waiting = None;
        let event = match ended {
            Ok(ConnectState::Connected { number, phone }) => {
                self.named = None;
                AttemptEvent::Connected { number, phone }
            }
            Ok(ConnectState::Canceled | ConnectState::Waiting) => {
                self.named = None;
                AttemptEvent::Ended
            }
            Ok(ConnectState::Failed { why }) => {
                self.named = None;
                self.failure = Some(why.into());
                AttemptEvent::Ended
            }
            Err(_) => {
                self.forget(cx);
                self.failure = Some(DID_NOT_WORK.into());
                AttemptEvent::Ended
            }
        };
        cx.emit(event);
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
    this.update(cx, |this, _| this.named = Some(named.clone()))?;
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

/// The line that says where to go on, with the button that ends the wait.
pub(super) fn waiting_line(cancel: Button, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .items_center()
        .gap(px(9.0))
        .h(px(28.0))
        .mt(px(16.0))
        .text_color(colors.ink)
        .child(
            div()
                .flex_none()
                .text_color(colors.main)
                .child(WorkingRing::new(WorkingRingSize::Small)),
        )
        .child(div().flex_1().min_w_0().child("Finish in your browser"))
        .child(cancel.plain())
}
