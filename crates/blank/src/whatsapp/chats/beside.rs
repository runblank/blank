//! What the owner's lists hold about whoever the open chat is with, at the right of it. The
//! lists' settings say which columns. Without any there is nothing here.

use blank_protocol::{
    call,
    whatsapp::{ChatOf, Record, RecordValue},
};
use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_SMALL};
use gpui::{Context, Div, IntoElement, Render, Subscription, Task, Window, div, prelude::*, px};

use super::Who;
use crate::{
    list::shown_text,
    store::StoreEvent,
    whatsapp::{Frame, Somebody, parts::SIDE_PANEL_WIDTH},
};

/// The records beside the open chat.
pub struct Beside {
    frame: Frame,
    /// Whose records they are.
    of: Option<ChatOf>,
    records: Vec<Record>,
    reading: Option<Task<()>>,
    /// Something changed while they were read, so they have to be read once more.
    stale: bool,
    _heard: Option<Subscription>,
}

impl Beside {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let heard = frame.store().map(|store| {
            cx.subscribe(store, |this, _, event: &StoreEvent, cx| {
                if matches!(event, StoreEvent::Changed) {
                    this.read(cx);
                }
            })
        });
        Self {
            frame,
            of: None,
            records: Vec::new(),
            reading: None,
            stale: false,
            _heard: heard,
        }
    }

    /// Whether there is nothing to show.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Takes whoever the open chat is with now. What shows stays until theirs was read.
    pub fn follow(&mut self, who: Option<Who>, cx: &mut Context<Self>) {
        let of = match who {
            Some(Who::Chat(id)) => Some(ChatOf::Id(id)),
            Some(Who::With(Somebody { phone, number, .. })) => Some(ChatOf::With { number, phone }),
            Some(Who::Phone(_)) | None => None,
        };
        if of.is_some() && self.of != of {
            self.of = of;
            self.reading = None;
            self.stale = false;
            self.read(cx);
        }
    }

    /// Reads the records, once at a time.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.stale = true;
            return;
        }
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.zip(self.of.clone());
        let asked =
            asked.and_then(|(store, of)| store.whatsapp_ask::<call::WhatsAppRecords>(of, cx));
        self.reading = asked.map(|asked| {
            cx.spawn(async move |this, cx| {
                let records = asked.await.unwrap_or_default();
                this.update(cx, |this, cx| {
                    this.reading = None;
                    if this.records != records {
                        this.records = records;
                        cx.notify();
                    }
                    if std::mem::take(&mut this.stale) {
                        this.read(cx);
                    }
                })
                .ok();
            })
        });
    }

    fn record(&self, at: usize, record: &Record, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let mut name = div()
            .id(("beside-name", at))
            .min_w_0()
            .text_name()
            .text_color(colors.ink)
            .child(record.name.clone());
        if let Some(sheet) = record.sheet.clone() {
            name = name
                .cursor_pointer()
                .mx(px(-4.0))
                .px(px(4.0))
                .rounded(px(CORNER_SMALL))
                .hover(move |style| style.bg(colors.fill))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.frame.open_sheet(sheet.clone(), cx);
                }));
        }
        let value = |value: &RecordValue| {
            div()
                .flex()
                .items_start()
                .gap(px(12.0))
                .text_body()
                .child(
                    div()
                        .flex_none()
                        .w(px(104.0))
                        .text_color(colors.soft)
                        .child(value.label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(colors.ink)
                        .child(shown_text(value.kind, Some(&value.value))),
                )
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(20.0))
            .py(px(12.0))
            .when(at > 0, |this| this.border_t_1().border_color(colors.line))
            .child(
                div()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(record.list.clone()),
            )
            .child(div().flex().pb(px(4.0)).child(name))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(record.values.iter().map(value)),
            )
    }
}

impl Render for Beside {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let records = self.records.iter().enumerate();
        let records: Vec<Div> = records
            .map(|(at, record)| self.record(at, record, cx))
            .collect();
        div()
            .id("beside-chat")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDE_PANEL_WIDTH))
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .children(records)
    }
}
