//! WhatsApp as the store knows it, and the calls that read and change it.

use blank_protocol::{
    Nothing,
    call::{self, Method},
    whatsapp::{Counts, DoOf, DoneOr, Part, Standing, WhatsAppNews},
};
use blank_whatsapp::{Function, Refusal};
use gpui::{App, AppContext, Context, Task};

use crate::store::{Store, StoreEvent};

/// What the store holds of WhatsApp.
#[derive(Default)]
pub(crate) struct WhatsAppState {
    /// How it stands, as the server last said. `None` until the server has said.
    standing: Option<Standing>,
    /// The ask for how it stands that is under way.
    reading: Option<Task<()>>,
    /// Whether it changed while that ask was under way, so that it has to be asked again.
    stale: bool,
}

impl WhatsAppState {
    /// Forgets how it stands, so that nothing from another workspace or server stays shown.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What came of a function of WhatsApp: what it gave, or why it was not done.
pub struct Done<T> {
    /// What the function gave. `None` when it was refused.
    pub gave: Option<T>,
    /// Everything that stands in its way. When it was done, these only warn.
    pub refused: Vec<Refusal>,
}

impl Store {
    /// How WhatsApp stands as last heard from the server, or `None` until it has said.
    pub fn whatsapp(&self) -> Option<&Standing> {
        self.whatsapp_state.standing.as_ref()
    }

    /// The counts on the tabs of WhatsApp, all zero until the server has said.
    pub fn whatsapp_counts(&self) -> Counts {
        self.whatsapp()
            .map(|standing| standing.counts.clone())
            .unwrap_or_default()
    }

    /// Takes that something in WhatsApp changed, and tells the windows which parts to read
    /// again.
    pub(crate) fn whatsapp_changed(&mut self, news: WhatsAppNews, cx: &mut Context<Self>) {
        // How it stands holds the counts on the tabs of the templates and the flows.
        let counted = |part: &Part| matches!(part, Part::Standing | Part::Templates | Part::Flows);
        if news.parts.iter().any(counted) {
            self.read_whatsapp(cx);
        }
        cx.emit(StoreEvent::WhatsApp(news));
    }

    /// Asks the server how WhatsApp stands, once at a time. Does nothing while the workspace
    /// is not open.
    pub(crate) fn read_whatsapp(&mut self, cx: &mut Context<Self>) {
        if self.whatsapp_state.reading.is_some() {
            self.whatsapp_state.stale = true;
            return;
        }
        let Some(link) = self.open_link() else {
            return;
        };
        let asked = link.call::<call::WhatsAppStanding>(Nothing {});
        self.whatsapp_state.reading = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                store.whatsapp_state.reading = None;
                if let Ok(standing) = result
                    && store.whatsapp_state.standing.as_ref() != Some(&standing)
                {
                    store.whatsapp_state.standing = Some(standing);
                    cx.notify();
                }
                if std::mem::take(&mut store.whatsapp_state.stale) {
                    store.read_whatsapp(cx);
                }
            })
            .ok();
        }));
    }

    /// Asks one of the calls of WhatsApp, such as [`call::WhatsAppChats`]. `None` while the
    /// workspace is not open.
    pub fn whatsapp_ask<M: Method>(
        &self,
        asked: M::Params,
        cx: &App,
    ) -> Option<Task<anyhow::Result<M::Answer>>>
    where
        M::Answer: Send + 'static,
    {
        let call = self.open_link()?.call::<M>(asked);
        Some(cx.background_spawn(call))
    }

    /// Runs one function of WhatsApp for the person. `None` while the workspace is not open.
    pub fn whatsapp_do<F: Function>(
        &self,
        with: &F::With,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Done<F::Gives>>>>
    where
        F::Gives: Send + 'static,
    {
        let link = self.open_link()?;
        let asked = DoOf::of::<F>(with).map(|asked| link.call::<call::WhatsAppDo>(asked));
        Some(cx.background_spawn(async move {
            let DoneOr { done, refused, .. } = asked?.await?;
            let gave = done.map(DoneOr::gave::<F>).transpose()?;
            Ok(Done { gave, refused })
        }))
    }

    /// Asks what one function of WhatsApp would do and what stands in its way, and does
    /// nothing. `None` while the workspace is not open.
    pub fn whatsapp_check<F: Function>(
        &self,
        with: &F::With,
        cx: &App,
    ) -> Option<Task<anyhow::Result<DoneOr>>> {
        let link = self.open_link()?;
        let asked = DoOf::of::<F>(with).map(|asked| link.call::<call::WhatsAppCheck>(asked));
        Some(cx.background_spawn(async move { asked?.await }))
    }
}
