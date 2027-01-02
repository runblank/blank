use std::{cell::RefCell, rc::Rc, time::Instant};

use blank_theme::ActiveTheme;
use blank_ui::motion::{self, Appear, OPEN, QUICK, Side};
use blank_ui::sizes::{BAR_FIELD_HEIGHT, CORNER_CONTAINER};
use blank_ui::{
    Button, LongTextInput, LongTextInputEvent, RowMenu, RowMenuEvent, RowMenuItem, TextStyles,
    WorkingRing, WorkingRingSize, icons,
};
use gpui::{
    Action, Animation, AnimationExt, App, Bounds, BoxShadow, Context, Entity, EventEmitter,
    FocusHandle, Focusable, Hsla, IntoElement, Pixels, Render, ScrollHandle, SharedString,
    Subscription, Window, canvas, div, fill, point, prelude::*, px, relative, size, svg,
};

use crate::actions::{Dismiss, NewExcelFile, NewPdf, NewWordFile, OpenFile};
use crate::voice_pill::{VoicePill, VoicePillEvent, VoicePillState};

/// The height of one line of the reply and of what was asked.
const REPLY_LINE_HEIGHT: f32 = 18.0;
/// The tallest the reply may be: twelve and a half lines.
const REPLY_MAX_HEIGHT: f32 = 250.0;
/// The width of the mark that shows how far a long reply is scrolled.
const REPLY_MARK_WIDTH: f32 = 3.0;
/// How far the mark sits in from the inside of the box's border.
const REPLY_MARK_INSET: f32 = 4.0;
/// The shortest the mark may be.
const REPLY_MARK_MIN_HEIGHT: f32 = 24.0;

const PLACEHOLDER: &str = "Ask for anything";

/// The height of one line inside the bar's field.
const FIELD_LINE_HEIGHT: f32 = 20.0;

/// What the bar at the bottom of the window stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarGround {
    /// The window, with a line above it.
    Window,
    /// The call above it, which has the line.
    Call,
    /// The dimmed window under a dialog, which shows around it.
    Dialog,
}

/// What the bar tells the window.
#[derive(Clone, PartialEq, Eq)]
pub enum BarEvent {
    /// Enter was pressed. Carries the text exactly as typed or pasted.
    Sent(String),
    /// Review was clicked in the reply. Carries the row on Today to mark.
    Review(i64),
    /// Stop was clicked while the AI works.
    Stopped,
    /// The microphone button was pressed to start speaking.
    StartSpeaking,
    /// The microphone button was pressed to stop speaking.
    StopSpeaking,
    /// Escape was pressed while listening, to throw the spoken words away.
    DiscardSpoken,
    /// Try again was clicked after a language did not download.
    TryAgain,
    /// Open settings was clicked when the microphone is off for Blank.
    OpenMicrophoneSettings,
}

enum BarState {
    /// The field is shown.
    Ready,
    Working {
        /// What the person sent, on one line.
        sent: SharedString,
        status: SharedString,
    },
    Done {
        /// What the person asked, on one line.
        asked: SharedString,
        summary: SharedString,
        /// The row on Today the reply offers to review, when it offers one.
        review: Option<i64>,
        /// The text to put back in the field when dismissed; `None` brings the empty field.
        restore: Option<String>,
    },
}

/// The one text line at the bottom of every window.
pub struct Bar {
    field: Entity<LongTextInput>,
    plus_menu: Entity<RowMenu>,
    focus_handle: FocusHandle,
    state: BarState,
    /// Whether the bar is drawn without its bottom-strip frame, so that its field can sit
    /// inside a screen.
    frameless: bool,
    /// What the bar stands on.
    ground: BarGround,
    /// Where the reply is scrolled to while it is shown.
    reply_scroll: ScrollHandle,
    /// Where the plus button was last drawn, in window coordinates.
    plus_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// Which drawing of the step words is shown, so each new step animates once.
    status_gen: u64,
    /// The step words just replaced, still fading out.
    status_old: Option<(SharedString, u64)>,
    /// Whether the newest step words should slide in, or stand still when steps came fast.
    status_animate: bool,
    /// When the step words last changed.
    status_changed_at: Option<Instant>,
    /// Which drawing of the reply is shown, so it animates once when it arrives.
    reply_gen: u64,
    /// The wave and messages that float above the bar while speaking.
    voice_pill: Entity<VoicePill>,
    /// Whether the voice is busy listening or waiting for its last words.
    voice_busy: bool,
    /// Whether the microphone is listening now.
    listening: bool,
    /// Whether the microphone is closed while the last words arrive.
    stopping: bool,
    _subscription: Subscription,
    _plus_subscription: Subscription,
    _voice_subscription: Subscription,
}

impl Bar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            LongTextInput::new(window, cx)
                .with_placeholder(PLACEHOLDER)
                .submit_on_enter()
                .escape_leaves_text()
                .passes_keys_on()
                .unboxed(px(FIELD_LINE_HEIGHT))
        });
        let subscription =
            cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                LongTextInputEvent::Changed => cx.notify(),
                LongTextInputEvent::Cancelled => this.field_cancelled(window, cx),
                LongTextInputEvent::Submitted(text) => cx.emit(BarEvent::Sent(text.clone())),
            });
        let voice_pill = cx.new(|cx| VoicePill::new(window, cx));
        let voice_subscription = cx.subscribe(&voice_pill, |_this, _, event, cx| match event {
            VoicePillEvent::OpenSettings => cx.emit(BarEvent::OpenMicrophoneSettings),
            VoicePillEvent::TryAgain => cx.emit(BarEvent::TryAgain),
        });
        let plus_menu = cx.new(|cx| {
            RowMenu::new(
                vec![
                    RowMenuItem::new("Open a file from this computer"),
                    RowMenuItem::new("New Excel file").separated(),
                    RowMenuItem::new("New Word file"),
                    RowMenuItem::new("New PDF"),
                ],
                cx,
            )
            .icon(icons::PLUS)
            .upward()
        });
        let plus_subscription = cx.subscribe_in(&plus_menu, window, |_, _, event, window, cx| {
            let RowMenuEvent::Taken(index) = *event;
            let action: Box<dyn Action> = match index {
                0 => Box::new(OpenFile),
                1 => Box::new(NewExcelFile),
                2 => Box::new(NewWordFile),
                3 => Box::new(NewPdf),
                _ => return,
            };
            window.dispatch_action(action, cx);
        });

        Self {
            field,
            plus_menu,
            focus_handle: cx.focus_handle(),
            state: BarState::Ready,
            frameless: false,
            ground: BarGround::Window,
            reply_scroll: ScrollHandle::new(),
            plus_bounds: Rc::new(RefCell::new(None)),
            status_gen: 0,
            status_old: None,
            status_animate: false,
            status_changed_at: None,
            reply_gen: 0,
            voice_pill,
            voice_busy: false,
            listening: false,
            stopping: false,
            _subscription: subscription,
            _plus_subscription: plus_subscription,
            _voice_subscription: voice_subscription,
        }
    }

    /// Escape landed in the field: close the microphone-off message, throw away a busy
    /// listening, or let the window handle Escape as it does elsewhere.
    fn field_cancelled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.voice_pill.read(cx).state().clone();
        if matches!(state, VoicePillState::MicOff) {
            self.voice_pill
                .update(cx, |pill, cx| pill.set_state(VoicePillState::Hidden, cx));
            cx.notify();
            return;
        }
        if self.voice_busy || matches!(state, VoicePillState::DownloadFailed { .. }) {
            cx.emit(BarEvent::DiscardSpoken);
            return;
        }
        window.dispatch_action(Box::new(Dismiss), cx);
    }

    /// Says whether the voice is busy listening or waiting for its last words.
    pub fn set_voice_busy(&mut self, busy: bool) {
        self.voice_busy = busy;
    }

    /// Shows the pill listening or hides it, and swaps the microphone button for a stop square.
    pub fn set_listening(&mut self, listening: bool, cx: &mut Context<Self>) {
        self.listening = listening;
        self.stopping = false;
        self.voice_pill.update(cx, |pill, cx| {
            pill.set_state(
                if listening {
                    VoicePillState::Listening
                } else {
                    VoicePillState::Hidden
                },
                cx,
            );
        });
        cx.notify();
    }

    /// Shows the wave at half strength until the last words are in.
    pub fn set_stopping(&mut self, cx: &mut Context<Self>) {
        self.listening = false;
        self.stopping = true;
        self.voice_pill
            .update(cx, |pill, cx| pill.set_state(VoicePillState::Stopping, cx));
        cx.notify();
    }

    /// Notes that the microphone was closed while a failed download message stays.
    pub fn stop_with_message(&mut self, cx: &mut Context<Self>) {
        self.listening = false;
        self.stopping = true;
        cx.notify();
    }

    /// Shows the pill with the narrower wave and a ring while a language is prepared.
    pub fn set_getting_language(&mut self, language: impl Into<String>, cx: &mut Context<Self>) {
        let language: SharedString = language.into().into();
        self.voice_pill.update(cx, |pill, cx| {
            pill.set_state(
                VoicePillState::GettingLanguage {
                    language,
                    progress: 0.0,
                },
                cx,
            );
        });
        cx.notify();
    }

    /// Changes how far the language's file has downloaded, from 0 to 1.
    pub fn set_language_progress(&mut self, progress: f32, cx: &mut Context<Self>) {
        self.voice_pill
            .update(cx, |pill, cx| pill.set_progress(progress, cx));
    }

    /// Puts the wave back after a language was being made ready: full strength while
    /// the microphone is open, half strength while stopping.
    pub fn show_wave(&mut self, cx: &mut Context<Self>) {
        let next = if self.stopping {
            VoicePillState::Stopping
        } else if self.listening {
            VoicePillState::Listening
        } else {
            return;
        };
        if !matches!(
            self.voice_pill.read(cx).state(),
            VoicePillState::GettingLanguage { .. }
        ) {
            return;
        }
        self.voice_pill
            .update(cx, |pill, cx| pill.set_state(next, cx));
    }

    /// Tells the pill the microphone's level now, from 0 to 1.
    pub fn set_level(&mut self, level: f32, cx: &mut Context<Self>) {
        self.voice_pill.update(cx, |pill, _| pill.set_level(level));
    }

    /// Replaces the recent levels the wave shows, newest last.
    pub fn set_wave(&mut self, levels: &[f32], cx: &mut Context<Self>) {
        self.voice_pill
            .update(cx, |pill, cx| pill.set_levels(levels, cx));
    }

    /// Shows that the microphone is off for Blank.
    pub fn show_microphone_off(&mut self, cx: &mut Context<Self>) {
        self.voice_pill
            .update(cx, |pill, cx| pill.set_state(VoicePillState::MicOff, cx));
        cx.notify();
    }

    /// Shows that a language did not download.
    pub fn show_download_failed(&mut self, language: impl Into<String>, cx: &mut Context<Self>) {
        let language: SharedString = language.into().into();
        self.voice_pill.update(cx, |pill, cx| {
            pill.set_state(VoicePillState::DownloadFailed { language }, cx);
        });
        cx.notify();
    }

    /// Hides the pill and puts the microphone button back.
    pub fn hide_voice(&mut self, cx: &mut Context<Self>) {
        self.listening = false;
        self.stopping = false;
        self.voice_pill
            .update(cx, |pill, cx| pill.set_state(VoicePillState::Hidden, cx));
        cx.notify();
    }

    /// Whether the microphone is listening now.
    pub fn is_listening(&self) -> bool {
        self.listening
    }

    /// Starts a run of spoken words at the caret.
    pub fn start_spoken(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.start_spoken(cx));
    }

    /// Replaces the spoken words with the settled words and the words still coming in.
    pub fn set_spoken(&mut self, settled: &str, pending: &str, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, cx| field.set_spoken(settled, pending, cx));
    }

    /// Makes all the spoken words settled, so they are drawn like typed words.
    pub fn end_spoken(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.end_spoken(cx));
    }

    /// Empties the spoken words so speaking can start over.
    pub fn clear_spoken(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.clear_spoken(cx));
    }

    /// Takes the spoken words out of the field.
    pub fn take_spoken(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.take_spoken(cx));
    }

    /// Whether the words in the field came from speech.
    pub fn has_spoken_words(&self, cx: &App) -> bool {
        self.field.read(cx).has_spoken()
    }

    /// What is in the field now, line breaks included.
    pub fn text(&self, cx: &App) -> String {
        self.field.read(cx).text().to_string()
    }

    /// Where the plus button was last drawn, in window coordinates, or `None` when it is
    /// not on screen.
    pub fn plus_bounds(&self) -> Option<Bounds<Pixels>> {
        *self.plus_bounds.borrow()
    }

    /// Sets what the bar stands on.
    pub fn set_ground(&mut self, ground: BarGround, cx: &mut Context<Self>) {
        if self.ground != ground {
            self.ground = ground;
            cx.notify();
        }
    }

    /// Draws the bar without its bottom strip: no background, top line or padding, so the field
    /// can sit inside a screen.
    pub fn set_frameless(&mut self, frameless: bool, cx: &mut Context<Self>) {
        if self.frameless != frameless {
            self.frameless = frameless;
            if frameless {
                *self.plus_bounds.borrow_mut() = None;
            }
            cx.notify();
        }
    }

    /// Replaces the text in the field.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let text = text.into();
        self.field.update(cx, |field, cx| field.set_text(&text, cx));
    }

    /// Changes the hint shown in the field while it is empty. `None` puts the bar's usual
    /// hint back.
    pub fn set_placeholder(&mut self, placeholder: Option<&str>, cx: &mut Context<Self>) {
        let placeholder = placeholder.unwrap_or(PLACEHOLDER);
        self.field
            .update(cx, |field, cx| field.set_placeholder(placeholder, cx));
    }

    /// Puts the caret in the field.
    pub fn focus_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.focus_handle(cx).focus(window, cx);
    }

    /// Opens the plus menu, for pictures.
    pub fn preview_plus_menu_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.plus_menu.focus_handle(cx);
        window.defer(cx, move |window, cx| {
            handle.focus(window, cx);
            handle.dispatch_action(&blank_ui::row_menu::Activate, window, cx);
        });
    }

    /// Whether the keyboard is in the field, so that what is typed already goes there.
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.field.focus_handle(cx).is_focused(window)
    }

    /// Puts the caret in the field and types `text` there. Returns false, and does nothing,
    /// while the bar shows work under way or what was done.
    pub fn type_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !matches!(self.state, BarState::Ready) {
            return false;
        }
        self.focus_field(window, cx);
        self.field
            .update(cx, |field, cx| field.insert(text, window, cx));
        true
    }

    /// Puts the caret in the field and pastes there. Does nothing while the bar shows work
    /// under way or what was done.
    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, BarState::Ready) {
            return;
        }
        self.focus_field(window, cx);
        self.field
            .update(cx, |field, cx| field.paste_clipboard(window, cx));
    }

    /// Shows that work has started on the text now in the field. `status` is a few words, shown
    /// at the right.
    pub fn set_working(
        &mut self,
        status: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sent = one_line(self.field.read(cx).text()).into();
        *self.plus_bounds.borrow_mut() = None;
        self.state = BarState::Working {
            sent,
            status: status.into(),
        };
        self.status_gen = self.status_gen.wrapping_add(1);
        self.status_old = None;
        self.status_animate = true;
        self.status_changed_at = Some(cx.background_executor().now());
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Changes the few words shown under the sent words while work is under way.
    pub fn set_status(&mut self, status: impl Into<SharedString>, cx: &mut Context<Self>) {
        let status = status.into();
        let now = cx.background_executor().now();
        if let BarState::Working { status: shown, .. } = &mut self.state {
            if *shown == status {
                return;
            }
            let fast = self
                .status_changed_at
                .is_some_and(|at| now.saturating_duration_since(at) < QUICK);
            if fast {
                self.status_old = None;
                self.status_animate = false;
            } else {
                self.status_old = Some((shown.clone(), self.status_gen));
                self.status_animate = true;
            }
            *shown = status;
            self.status_gen = self.status_gen.wrapping_add(1);
            self.status_changed_at = Some(now);
            cx.notify();
        }
    }

    /// Shows what was asked and, under it, one sentence that says what was done.
    pub fn set_done(
        &mut self,
        summary: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = one_line(self.field.read(cx).text()).into();
        self.field.update(cx, |field, cx| field.clear(cx));
        self.state = BarState::Done {
            asked,
            summary: summary.into(),
            review: None,
            restore: None,
        };
        self.reply_gen = self.reply_gen.wrapping_add(1);
        self.reply_scroll = ScrollHandle::new();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Offers `Review` in the reply for the row with `row`, or takes it away when `None`.
    pub fn set_review(&mut self, row: Option<i64>, cx: &mut Context<Self>) {
        if let BarState::Done { review, .. } = &mut self.state
            && *review != row
        {
            *review = row;
            cx.notify();
        }
    }

    /// The row on Today the reply offers to review, when it offers one.
    pub fn review_row(&self) -> Option<i64> {
        match &self.state {
            BarState::Done { review, .. } => *review,
            _ => None,
        }
    }

    /// Shows what was asked and, under it, one sentence that says why the work could not be
    /// done, and keeps the text so that dismissing brings it back.
    pub fn set_failed(
        &mut self,
        summary: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sent = self.field.read(cx).text().to_owned();
        let asked = one_line(&sent).into();
        self.field.update(cx, |field, cx| field.clear(cx));
        self.state = BarState::Done {
            asked,
            summary: summary.into(),
            review: None,
            restore: Some(sent),
        };
        self.reply_gen = self.reply_gen.wrapping_add(1);
        self.reply_scroll = ScrollHandle::new();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Tells the window that Review was clicked, with the row it reviews.
    fn review(&mut self, row: i64, cx: &mut Context<Self>) {
        cx.emit(BarEvent::Review(row));
    }

    /// Tells the window that what is typed in the field is ready to send.
    fn send(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, BarState::Ready) {
            return;
        }
        let text = self.field.read(cx).text().to_string();
        if text.trim().is_empty() {
            return;
        }
        cx.emit(BarEvent::Sent(text));
    }

    /// Brings the field back with the text that was sent, its caret at the end. Does nothing
    /// unless work is under way.
    pub fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, BarState::Working { .. }) {
            return;
        }
        let sent = self.field.read(cx).text().to_owned();
        self.field.update(cx, |field, cx| field.set_text(sent, cx));
        self.state = BarState::Ready;
        self.status_old = None;
        self.status_changed_at = None;
        self.focus_field(window, cx);
        cx.notify();
    }

    /// Whether the bar shows work under way.
    pub fn is_working(&self) -> bool {
        matches!(self.state, BarState::Working { .. })
    }

    /// Whether the bar shows what was done and waits to be dismissed.
    pub fn is_done(&self) -> bool {
        matches!(self.state, BarState::Done { .. })
    }

    /// The few words shown under the sent words while work is under way.
    pub fn working_status(&self) -> Option<&str> {
        match &self.state {
            BarState::Working { status, .. } => Some(status.as_ref()),
            _ => None,
        }
    }

    /// The sentence shown once work is done or failed.
    pub fn summary(&self) -> Option<&str> {
        match &self.state {
            BarState::Done { summary, .. } => Some(summary.as_ref()),
            _ => None,
        }
    }

    /// Whether the reply shown does not fit its area, so that the keys that move the mark
    /// scroll it instead.
    pub fn reply_scrolls(&self) -> bool {
        matches!(self.state, BarState::Done { .. }) && self.reply_scroll.max_offset().y > px(0.0)
    }

    /// Scrolls the reply by one line, down when `down` is true.
    pub fn scroll_reply_line(&mut self, down: bool, cx: &mut Context<Self>) {
        let by = px(REPLY_LINE_HEIGHT);
        self.scroll_reply_by(if down { -by } else { by }, cx);
    }

    /// Scrolls the reply by its area's height less one line, down when `down` is true.
    pub fn scroll_reply_page(&mut self, down: bool, cx: &mut Context<Self>) {
        let height = self.reply_scroll.bounds().size.height;
        let by = (height - px(REPLY_LINE_HEIGHT)).max(px(0.0));
        self.scroll_reply_by(if down { -by } else { by }, cx);
    }

    /// Puts the reply at its start, or with `last` at its end.
    pub fn scroll_reply_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let max = self.reply_scroll.max_offset();
        let y = if last { -max.y } else { px(0.0) };
        self.reply_scroll.set_offset(point(px(0.0), y));
        cx.notify();
    }

    /// Scrolls the reply by `delta` px: negative moves down, positive moves up.
    fn scroll_reply_by(&mut self, delta: Pixels, cx: &mut Context<Self>) {
        let offset = self.reply_scroll.offset();
        let max = self.reply_scroll.max_offset();
        let y = (offset.y + delta).clamp(-max.y, px(0.0));
        self.reply_scroll.set_offset(point(px(0.0), y));
        cx.notify();
    }

    /// Brings the field back, empty after work that was done or with the text that was sent
    /// after work that failed, its caret at the end. Does nothing unless the bar is done.
    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restore = match &self.state {
            BarState::Done { restore, .. } => restore.clone(),
            _ => return,
        };
        match restore {
            Some(sent) => self.field.update(cx, |field, cx| field.set_text(sent, cx)),
            None => self.field.update(cx, |field, cx| field.clear(cx)),
        }
        self.state = BarState::Ready;
        self.status_old = None;
        self.status_changed_at = None;
        self.reply_scroll = ScrollHandle::new();
        self.focus_field(window, cx);
        cx.notify();
    }

    /// The field at rest, with its send arrow at the right end.
    fn field_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let focused =
            matches!(self.state, BarState::Ready) && self.field.focus_handle(cx).is_focused(window);

        let has_text = !self.field.read(cx).text().trim().is_empty();

        div()
            .flex()
            .items_end()
            .gap(px(8.0))
            .w_full()
            .min_h(px(BAR_FIELD_HEIGHT))
            .pl(px(if self.frameless { 12.0 } else { 5.0 }))
            .pr(px(6.0))
            .rounded(px(CORNER_CONTAINER))
            .border_1()
            .border_color(if focused { colors.focus } else { colors.edge })
            .bg(colors.field)
            .text_body()
            .text_color(colors.ink)
            .when(focused, |this| {
                this.shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ])
            })
            .when(!self.frameless, |this| {
                let plus_bounds = self.plus_bounds.clone();
                this.child(
                    div()
                        .relative()
                        .flex_none()
                        .pb(px(4.0))
                        .child(self.plus_menu.clone())
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    *plus_bounds.borrow_mut() = Some(bounds);
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .py(px(8.0))
                    .child(self.field.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_end()
                    .gap(px(4.0))
                    .pb(px(5.0))
                    .when(matches!(self.state, BarState::Ready), |this| {
                        let listening = self.listening;
                        this.child(
                            div()
                                .id(("bar-mic", cx.entity_id()))
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(26.0))
                                .rounded_full()
                                .cursor_pointer()
                                .when(listening, |this| this.bg(colors.fill))
                                .when(!listening, |this| {
                                    this.hover(move |style| style.bg(colors.fill))
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.listening {
                                        cx.emit(BarEvent::StopSpeaking);
                                    } else {
                                        cx.emit(BarEvent::StartSpeaking);
                                    }
                                }))
                                .child(if listening {
                                    div()
                                        .size(px(10.0))
                                        .rounded(px(2.0))
                                        .bg(colors.ink)
                                        .into_any_element()
                                } else {
                                    svg()
                                        .data(icons::MIC)
                                        .size(px(16.0))
                                        .text_color(colors.ink)
                                        .into_any_element()
                                }),
                        )
                    })
                    .child(
                        Button::new(("bar-send", cx.entity_id()), "")
                            .icon_only(icons::ARROW_UP)
                            .round()
                            .disabled(!has_text)
                            .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                    ),
            )
    }
}

/// Words on one line: line breaks become spaces.
fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

/// Paints a small mark at `bounds`'s left edge, at the right of the reply's area, when the
/// reply is taller than the area. It shows how much of the reply is in view and where.
fn paint_reply_mark(
    bounds: Bounds<Pixels>,
    scroll: &ScrollHandle,
    color: Hsla,
    window: &mut Window,
) {
    let area = scroll.bounds();
    let max = scroll.max_offset();
    if max.y <= px(0.0) {
        return;
    }
    let content_height = area.size.height + max.y;
    let height = (area.size.height * (area.size.height / content_height))
        .max(px(REPLY_MARK_MIN_HEIGHT))
        .min(area.size.height);
    let offset = scroll.offset();
    let progress = (-offset.y / max.y).clamp(0.0, 1.0);
    let top = area.top() + (area.size.height - height) * progress;
    let mark = Bounds::new(point(bounds.left(), top), size(bounds.size.width, height));
    window.paint_quad(fill(mark, color).corner_radii(px(REPLY_MARK_WIDTH * 0.5)));
}

/// How tall the reply's area may be in a window `window_height` px high: twelve and a half
/// lines, never more than 40% of the window, and at least two and a half lines.
fn reply_limit(window_height: f32) -> f32 {
    let share = window_height * 0.4;
    if share >= REPLY_MAX_HEIGHT {
        REPLY_MAX_HEIGHT
    } else {
        let whole_lines = ((share - REPLY_LINE_HEIGHT * 0.5) / REPLY_LINE_HEIGHT)
            .floor()
            .max(2.0);
        (whole_lines + 0.5) * REPLY_LINE_HEIGHT
    }
}

impl EventEmitter<BarEvent> for Bar {}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let entity = cx.entity_id();
        if self.frameless || matches!(self.state, BarState::Working { .. }) {
            *self.plus_bounds.borrow_mut() = None;
        }

        let content = match &self.state {
            BarState::Done {
                asked,
                summary,
                review,
                ..
            } => {
                let asked = asked.clone();
                let summary = summary.clone();
                let review = *review;
                let limit = px(reply_limit(f32::from(window.viewport_size().height)));
                let mark_scroll = self.reply_scroll.clone();
                let mark_color = colors.edge;

                let reply = div()
                    .relative()
                    .flex()
                    .flex_col()
                    .w_full()
                    .min_w_0()
                    .pt(px(4.0))
                    .pl(px(13.0))
                    .pr(px(40.0))
                    .pb(px(12.0))
                    .id(("bar-done", entity))
                    .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(16.0))
                            .w_full()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_body()
                                    .text_color(colors.soft)
                                    .child(asked),
                            )
                            .when_some(review, |this, row| {
                                this.child(
                                    Button::new(("bar-review", entity), "Review")
                                        .quiet()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.review(row, cx);
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id(("bar-reply", entity))
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w_full()
                            .min_w_0()
                            .mt(px(3.0))
                            .max_h(limit)
                            .overflow_x_hidden()
                            .overflow_y_scroll()
                            .track_scroll(&self.reply_scroll)
                            .child(
                                div()
                                    .flex_none()
                                    .w_full()
                                    .min_w_0()
                                    .text_body()
                                    .text_color(colors.ink)
                                    .child(summary),
                            ),
                    )
                    .child(
                        div().absolute().top(px(2.0)).right(px(4.0)).child(
                            Button::new(("bar-close", entity), "")
                                .quiet()
                                .icon_only(icons::X)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.dismiss(window, cx);
                                })),
                        ),
                    )
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                paint_reply_mark(bounds, &mark_scroll, mark_color, window);
                            },
                        )
                        .absolute()
                        .top_0()
                        .right(px(REPLY_MARK_INSET))
                        .w(px(REPLY_MARK_WIDTH))
                        .h(px(REPLY_MARK_WIDTH)),
                    );

                let reply = Appear::new(("bar-reply-appear", self.reply_gen), reply)
                    .from(Side::Below)
                    .distance(8.0)
                    .duration(OPEN);

                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .min_w_0()
                    .child(reply)
                    .child(
                        div()
                            .id(("bar-done-field", entity))
                            .flex()
                            .w_full()
                            .min_w_0()
                            .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx)))
                            .child(self.field_row(window, cx)),
                    )
                    .into_any_element()
            }
            BarState::Ready => self.field_row(window, cx).into_any_element(),
            BarState::Working { sent, status } => {
                let sent = sent.clone();
                let status = status.clone();
                let status_old = self.status_old.clone();
                let status_gen = self.status_gen;
                let status_animate = self.status_animate;
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .w_full()
                    .py(px(8.0))
                    .pl(px(12.0))
                    .pr(px(5.0))
                    .rounded(px(CORNER_CONTAINER))
                    .border_1()
                    .border_color(colors.edge)
                    .bg(colors.field)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .truncate()
                                    .text_body()
                                    .text_color(colors.ink)
                                    .child(sent),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .w_full()
                                    .min_w_0()
                                    .text_meta()
                                    .text_color(colors.soft)
                                    .child(WorkingRing::new(WorkingRingSize::Small))
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .when_some(status_old, |this, (old, old_gen)| {
                                                this.child(
                                                    div()
                                                        .absolute()
                                                        .top_0()
                                                        .left_0()
                                                        .w_full()
                                                        .min_w_0()
                                                        .truncate()
                                                        .child(old)
                                                        .with_animation(
                                                            ("bar-status-old", old_gen),
                                                            Animation::new(motion::QUICK),
                                                            |el, delta| {
                                                                el.opacity(
                                                                    (1.0 - 2.5 * delta).max(0.0),
                                                                )
                                                                .top(px(-6.0 * delta))
                                                            },
                                                        ),
                                                )
                                            })
                                            .child(
                                                Appear::new(
                                                    ("bar-status", status_gen),
                                                    div().min_w_0().truncate().child(status),
                                                )
                                                .from(Side::Below)
                                                .distance(6.0)
                                                .duration(QUICK)
                                                .skip(!status_animate),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        Button::new(("bar-stop", entity), "Stop")
                            .plain()
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(BarEvent::Stopped))),
                    )
                    .into_any_element()
            }
        };

        let strip = div()
            .flex()
            .flex_col()
            .flex_none()
            .track_focus(&self.focus_handle)
            .w_full()
            .child(content);
        let strip = if self.frameless {
            strip
        } else {
            strip
                .when(self.ground != BarGround::Dialog, |this| this.bg(colors.bg))
                .when(self.ground != BarGround::Call, |this| {
                    this.border_t_1().border_color(colors.line)
                })
                .px(px(16.0))
                .pt(px(8.0))
                .pb(px(12.0))
        };
        let pill_below = self.frameless;
        div().relative().flex_none().w_full().child(strip).child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .when(pill_below, |this| this.top(relative(1.0)).pt(px(11.0)))
                .when(!pill_below, |this| this.bottom(relative(1.0)).pb(px(11.0)))
                .flex()
                .justify_center()
                .child(self.voice_pill.clone()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::reply_limit;

    /// The reply keeps to 40% of a short window and at least two and a half lines.
    #[test]
    fn reply_limit_follows_the_window() {
        assert_eq!(reply_limit(900.0), 250.0);
        assert_eq!(reply_limit(590.0), 225.0);
        assert_eq!(reply_limit(430.0), 171.0);
        assert_eq!(reply_limit(420.0), 153.0);
        assert_eq!(reply_limit(100.0), 45.0);
    }
}
