use std::{
    cell::RefCell,
    collections::HashMap,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use blank_core::{TurnNewest, TurnPreview, TurnTab};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::motion::{Appear, Lit, OPEN, Press, QUICK, Side};
use blank_ui::{
    Button, Logo, LongTextInput, LongTextInputEvent, Mark, MarkKind, ProgressLine, TextStyles,
    WorkingRing, WorkingRingSize, icons,
    sizes::{CORNER_CONTAINER, CORNER_CONTROL, CORNER_MARK},
};
use gpui::{
    AnyElement, BoxShadow, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, Hsla, IntoElement, KeyDownEvent, Render, Subscription, Task, Window, div,
    prelude::*, px, relative, svg,
};

use crate::{
    ai_logo::{ai_logo, ai_name},
    bar::Bar,
    setup_preview::{SetupPane, SetupPreview},
};

/// The hint in the field while the first run asks the person to describe the business.
pub const DESCRIBE_HINT: &str = "What you do, and the apps you pay for today.";

/// The shortest window in which the build and ready screens show the logo. Below this the
/// list fills the room and the logo would be cut off.
const LOGO_MIN_HEIGHT: f32 = 520.0;

/// The width of the rail at the left of the Build and Ready screens.
const RAIL_WIDTH: f32 = 264.0;

/// What the pane on the right of the Build and Ready screens shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneContent {
    /// Nothing is built yet: the quiet placeholder bars at 55% opacity, with a turning ring
    /// in the strip while `working` is true.
    NothingYet {
        /// Whether the strip shows a turning ring.
        working: bool,
    },
    /// The last turn's preview of the workspace, with a tab for each list and page and the
    /// newest one marked.
    Preview {
        /// How the workspace would look after the parts finished so far.
        preview: TurnPreview,
        /// Whether the build is still running.
        working: bool,
    },
}

/// What the first-run view tells the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirstRunEvent {
    /// Connect, Sign in or Try again was clicked.
    Connect,
    /// Cancel was clicked.
    Cancel,
    /// Approve was clicked.
    Approve,
    /// Open Settings was clicked.
    OpenSettings,
    /// A row of offered AIs was clicked or picked with the keyboard. Carries its adapter name.
    Pick(String),
    /// Continue was clicked for the picked AI.
    Continue,
    /// Stop was clicked on the Build page or while a change is made.
    Stop,
    /// Ask was sent from the Ready screen with the words typed.
    Ask(String),
}

/// What the AI said about the last change asked for from the Ready screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadyAnswer {
    /// The AI's answer, in words.
    Done(String),
    /// Why the change could not be made, in words.
    Failed(String),
}

/// How one offered AI stands, as a choice row on the Connect step shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceRow {
    /// The adapter's name, as the server calls it.
    pub adapter: String,
    /// The AI's own name as the server gives it.
    pub name: String,
    /// How the AI stands, in the short words at the end of the row.
    pub status: String,
}

/// What the one main button on the Connect step's choice does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChooseAction {
    /// Confirms the picked AI and goes on.
    Continue,
    /// Installs the picked AI.
    Connect,
    /// Signs in to the picked AI.
    SignIn,
}

/// The Connect step when more than one AI is offered: the AIs to choose from and the one
/// main button for the picked one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChooseState {
    /// Every offered AI, in the order offered.
    pub ais: Vec<ChoiceRow>,
    /// The adapter's name of the picked AI.
    pub chosen: String,
    /// The picked AI's own name as the server gives it.
    pub name: String,
    /// What the main button does.
    pub action: ChooseAction,
    /// Whether a pick is on its way to the server.
    pub picking: bool,
}

/// How connecting the AI stands.
#[derive(Clone, PartialEq, Eq)]
pub enum ConnectState {
    /// Blank is checking the AI.
    Checking,
    /// More than one AI is offered: the person chooses which one, in the state given.
    Choose(ChooseState),
    /// Blank can set the AI up.
    Offer {
        /// The AI's own name as the server gives it.
        name: String,
        /// Whether the button only signs in to the AI.
        sign_in_only: bool,
    },
    /// Blank is installing the AI's program.
    Installing {
        /// The AI's own name as the server gives it.
        name: String,
    },
    /// Blank waits for the person to sign in.
    SigningIn {
        /// The AI's own name as the server gives it.
        name: String,
    },
    /// Connecting failed, with a sentence saying why.
    Failed {
        /// The sentence shown to the person.
        sentence: String,
    },
    /// The AI needs something Blank cannot do by itself, with a sentence saying so.
    Other {
        /// The sentence shown to the person.
        sentence: String,
    },
}

/// How one row of a first-run rail stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstRunRowState {
    /// Waiting its turn.
    Later,
    /// Under way now.
    Working,
    /// Ticked off as done.
    Done,
}

/// One row of a first-run rail.
#[derive(Clone, PartialEq, Eq)]
pub struct FirstRunRow {
    /// How the row stands.
    pub state: FirstRunRowState,
    /// The words shown on the row.
    pub words: String,
}

/// The foot of the Build rail: how far the work is and how long it has run.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildFoot {
    /// How much of the work is done, from 0 to 1.
    pub progress: f32,
    /// The count of finished steps at the left of the clock, such as `3 of 8`. `None` shows
    /// the clock alone.
    pub count: Option<String>,
    /// When the AI began, in seconds since 1970. `None` shows `0:00`.
    pub started: Option<u64>,
    /// When the AI last showed a sign of life while quiet, in seconds since 1970.
    pub quiet: Option<u64>,
}

/// What the first-run view shows.
#[derive(Clone, PartialEq)]
pub enum FirstRunScreen {
    /// Connect to the AI, in the state given.
    Connect(ConnectState),
    /// Ask the person to describe their business.
    Describe {
        /// A note shown under the sub, when there is one.
        note: Option<String>,
    },
    /// Blank is building the workspace, with the rows of the rail given.
    Build {
        /// The rows to show.
        rows: Vec<FirstRunRow>,
        /// The foot of the rail. `None` while the workspace is still opening.
        foot: Option<BuildFoot>,
        /// What the pane on the right shows.
        pane: PaneContent,
    },
    /// The workspace is ready to approve, in the same rail and pane layout.
    Ready {
        /// The rows of the rail, all in the done form, in order.
        rows: Vec<FirstRunRow>,
        /// Whether an approval is under way.
        approving: bool,
        /// What the pane on the right shows.
        pane: PaneContent,
        /// Whether a change asked for from this screen is being made.
        changing: bool,
        /// Whether a change was made before, so the field asks for anything else.
        said: bool,
        /// The answer to the last change, when there is one.
        answer: Option<ReadyAnswer>,
        /// The rows the last change brought that were not there before.
        lit: Vec<usize>,
    },
}

/// The first-run screen: connect the AI, describe the business, then approve what was built.
pub struct FirstRunView {
    screen: FirstRunScreen,
    /// The window's bar, shown inside the Describe screen so the field sits under the words.
    bar: Option<Entity<Bar>>,
    /// One keyboard focus handle for each choice row, by adapter name.
    row_focus: RefCell<HashMap<String, FocusHandle>>,
    /// Where the view reads the time, in seconds since 1970. The picture tool fixes it.
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// The last reading of the clock.
    now: u64,
    /// The once-a-second tick while a build shows its foot.
    tick: Option<Task<()>>,
    /// Which drawing of the screen is shown, so a step change slides once.
    screen_gen: u64,
    /// The side the newest step slides in from.
    screen_from: Side,
    /// Whether the newest step should slide in.
    screen_animate: bool,
    /// The throwaway preview the Ready screen draws in its pane, when one is given.
    setup_preview: Option<Entity<SetupPreview>>,
    /// Tells when the preview's pane changes, so the view draws it again.
    _setup_preview_observation: Option<Subscription>,
    /// The field for asking for a change on the Ready screen, made on its first drawing.
    field: Option<Entity<LongTextInput>>,
    /// Keeps the field's events connected.
    _field_events: Option<Subscription>,
    /// Whether the next drawing gives the keyboard to the Ready screen's field.
    focus_ready: bool,
    /// The rows of the last change shown lit, to tell a new light-up from the same one.
    ready_lit: Vec<usize>,
    /// Which lighting of rows is shown, so it runs once for each change.
    ready_lit_gen: u64,
}

impl EventEmitter<FirstRunEvent> for FirstRunView {}

impl Default for FirstRunView {
    fn default() -> Self {
        Self::new()
    }
}

impl FirstRunView {
    /// A first-run view that shows the AI is being checked until it is told otherwise.
    pub fn new() -> Self {
        let clock: Arc<dyn Fn() -> u64 + Send + Sync> = Arc::new(unix_now);
        let now = clock();
        Self {
            screen: FirstRunScreen::Connect(ConnectState::Checking),
            bar: None,
            row_focus: RefCell::new(HashMap::new()),
            clock,
            now,
            tick: None,
            screen_gen: 0,
            screen_from: Side::Right,
            screen_animate: false,
            setup_preview: None,
            _setup_preview_observation: None,
            field: None,
            _field_events: None,
            focus_ready: false,
            ready_lit: Vec::new(),
            ready_lit_gen: 0,
        }
    }

    /// Gives the view the throwaway preview whose pane the Ready screen draws.
    pub fn set_setup_preview(&mut self, preview: Entity<SetupPreview>, cx: &mut Context<Self>) {
        if self.setup_preview.as_ref() != Some(&preview) {
            self._setup_preview_observation = Some(cx.observe(&preview, |_, _, cx| cx.notify()));
            self.setup_preview = Some(preview);
            cx.notify();
        }
    }

    /// Gives the view the window's bar, which the Describe screen places under its words.
    pub fn set_bar(&mut self, bar: Entity<Bar>, cx: &mut Context<Self>) {
        self.bar = Some(bar);
        cx.notify();
    }

    /// Gives the view the time to count from, in seconds since 1970. The picture tool uses
    /// this to hold the clock still.
    pub fn set_clock(
        &mut self,
        clock: impl Fn() -> u64 + Send + Sync + 'static,
        cx: &mut Context<Self>,
    ) {
        self.clock = Arc::new(clock);
        self.now = (self.clock)();
        cx.notify();
    }

    /// Shows `screen`.
    pub fn show(&mut self, screen: FirstRunScreen, cx: &mut Context<Self>) {
        let old_rank = screen_rank(&self.screen);
        let new_rank = screen_rank(&screen);
        if old_rank != new_rank {
            self.screen_gen = self.screen_gen.wrapping_add(1);
            self.screen_from = if new_rank > old_rank {
                Side::Right
            } else {
                Side::Left
            };
            self.screen_animate = true;
        }
        let was_ready = matches!(&self.screen, FirstRunScreen::Ready { .. });
        let was_changing = matches!(&self.screen, FirstRunScreen::Ready { changing: true, .. });
        let was_failed = matches!(
            &self.screen,
            FirstRunScreen::Ready {
                answer: Some(ReadyAnswer::Failed(_)),
                ..
            }
        );
        let was_done = matches!(
            &self.screen,
            FirstRunScreen::Ready {
                answer: Some(ReadyAnswer::Done(_)),
                ..
            }
        );
        if let FirstRunScreen::Ready {
            changing,
            said,
            answer,
            lit,
            ..
        } = &screen
        {
            if !was_ready {
                self.focus_ready = true;
            }
            // The answer can come a moment after the change has ended.
            if !was_done
                && matches!(answer, Some(ReadyAnswer::Done(_)))
                && let Some(field) = &self.field
            {
                field.update(cx, |field, cx| field.clear(cx));
            }
            if was_changing && !changing {
                self.focus_ready = true;
            }
            if !changing && matches!(answer, Some(ReadyAnswer::Failed(_))) && !was_failed {
                self.focus_ready = true;
            }
            if let Some(field) = &self.field {
                let placeholder = if *said {
                    "Anything else to change?"
                } else {
                    "What should change?"
                };
                field.update(cx, |field, cx| field.set_placeholder(placeholder, cx));
            }
            if *lit != self.ready_lit {
                self.ready_lit = lit.clone();
                self.ready_lit_gen = self.ready_lit_gen.wrapping_add(1);
            }
        }
        self.screen = screen;
        self.now = (self.clock)();
        if self.needs_clock() {
            self.ensure_tick(cx);
        }
        cx.notify();
    }

    /// Puts `text` in the Ready screen's field. The picture tool uses this.
    pub fn set_ready_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_field(window, cx);
        if let Some(field) = &self.field {
            field.update(cx, |field, cx| field.set_text(text, cx));
        }
    }

    /// Makes the Ready screen's field once, with its events connected.
    fn ensure_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.is_some() {
            return;
        }
        let placeholder = if matches!(&self.screen, FirstRunScreen::Ready { said: true, .. }) {
            "Anything else to change?"
        } else {
            "What should change?"
        };
        let field = cx.new(|cx| {
            LongTextInput::new(window, cx)
                .with_placeholder(placeholder)
                .with_max_lines(5)
                .submit_on_enter()
                .unboxed(px(40.0))
        });
        let events = cx.subscribe_in(
            &field,
            window,
            |this, _, event: &LongTextInputEvent, _window, cx| match event {
                LongTextInputEvent::Changed => cx.notify(),
                LongTextInputEvent::Submitted(text) => {
                    let changing =
                        matches!(&this.screen, FirstRunScreen::Ready { changing: true, .. });
                    let words = text.trim();
                    if !changing && !words.is_empty() {
                        cx.emit(FirstRunEvent::Ask(words.to_string()));
                    }
                }
                LongTextInputEvent::Cancelled => {}
            },
        );
        self.field = Some(field);
        self._field_events = Some(events);
    }

    /// Whether the screen shows something whose time moves.
    fn needs_clock(&self) -> bool {
        matches!(&self.screen, FirstRunScreen::Build { foot: Some(_), .. })
    }

    /// Starts the once-a-second tick that moves the clock while the page shows.
    fn ensure_tick(&mut self, cx: &mut Context<Self>) {
        if self.tick.is_some() {
            return;
        }
        self.tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep = this.update(cx, |this, cx| {
                    if !this.needs_clock() {
                        return false;
                    }
                    this.now = (this.clock)();
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.tick = None;
                if this.needs_clock() {
                    this.ensure_tick(cx);
                }
            });
        }));
    }

    /// The screen the view holds, as last shown.
    pub fn screen(&self) -> &FirstRunScreen {
        &self.screen
    }

    /// The screen for building the workspace while the person waits.
    fn build(
        &self,
        rows: &[FirstRunRow],
        foot: Option<&BuildFoot>,
        pane_content: &PaneContent,
        logo: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let now = self.now;
        let rail = rail()
            .when(logo, |this| {
                this.child(div().mb(px(22.0)).child(Logo::new().height(18.0)))
            })
            .child(rail_title("Building your workspace.", colors))
            .child(rail_sub(
                "Takes about 5 minutes, depending on what you need.",
                None,
                colors,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .mt(px(16.0))
                    .overflow_hidden()
                    .children(rows.iter().map(|row| rail_row(row, colors))),
            )
            .when_some(foot, |this, foot| {
                this.child(build_foot(foot, now, colors, cx))
            });
        workspace_screen(rail, pane_content, colors)
    }

    /// The screen for approving the workspace once it is ready.
    #[allow(clippy::too_many_arguments)]
    fn ready(
        &mut self,
        rows: &[FirstRunRow],
        approving: bool,
        pane: SetupPane,
        pane_fallback: &PaneContent,
        changing: bool,
        answer: Option<&ReadyAnswer>,
        lit: &[usize],
        logo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        self.ensure_field(window, cx);
        let field = self.field.clone().expect("the ready screen's field");
        field.update(cx, |field, cx| {
            field.set_read_only(changing, window, cx);
        });
        if self.focus_ready {
            self.focus_ready = false;
            let handle = field.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| handle.focus(window, cx));
        }
        let focused = field.read(cx).focus_handle(cx).is_focused(window);
        let has_text = !field.read(cx).text().trim().is_empty();
        let mut rail = rail()
            .when(logo, |this| {
                this.child(
                    div()
                        .flex_none()
                        .mb(px(18.0))
                        .child(Logo::new().height(18.0)),
                )
            })
            .child(rail_title("Your workspace\nis set up.", colors).flex_none())
            .child(
                rail_body(
                    "This is a preview with example records. Look around and ask for any changes.",
                    7.0,
                    colors,
                )
                .flex_none(),
            )
            .child(
                rail_body(
                    "When it looks right, approve it and take the tour.",
                    7.0,
                    colors,
                )
                .flex_none(),
            );

        let mut footer = div().flex().items_center().gap(px(8.0)).h(px(28.0));
        if changing {
            footer = footer
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child(WorkingRing::new(WorkingRingSize::Small))
                        .child("Making your change"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("first-run-change-stop")
                        .text_body()
                        .text_color(colors.soft)
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(move |style| style.text_color(colors.ink))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::Stop)))
                        .child("Stop"),
                );
        } else {
            let mut ask = div()
                .id("first-run-ask")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(28.0))
                .px(px(13.0))
                .rounded(px(5.0))
                .text_button()
                .bg(if has_text { colors.main } else { colors.pick })
                .text_color(if has_text {
                    colors.on_main
                } else {
                    colors.wait
                })
                .child("Ask");
            if has_text {
                ask = ask
                    .cursor_pointer()
                    .hover(move |style| style.bg(colors.over))
                    .active(move |style| style.bg(colors.down))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let Some(field) = this.field.clone() else {
                            return;
                        };
                        let words = field.read(cx).text().trim().to_string();
                        if !words.is_empty() {
                            cx.emit(FirstRunEvent::Ask(words));
                        }
                    }));
            }
            footer = footer.child(div().flex_1()).child(ask);
        }

        let ring = if focused { 0.24 } else { 0.12 };
        let spread = if focused { 4.0 } else { 3.0 };
        rail = rail.child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .mt(px(16.0))
                .pl(px(11.0))
                .pr(px(7.0))
                .pt(px(9.0))
                .pb(px(7.0))
                .rounded(px(CORNER_CONTROL))
                .border(px(1.5))
                .border_color(colors.main)
                .bg(colors.raise)
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.main.opacity(ring))
                        .spread_radius(px(spread)),
                ])
                .child(field)
                .child(footer),
        );

        if let Some(answer) = answer {
            let (words, colour) = match answer {
                ReadyAnswer::Done(words) => (words, colors.soft),
                ReadyAnswer::Failed(words) => (words, colors.bad),
            };
            rail = rail.child(
                div()
                    .flex_none()
                    .mt(px(8.0))
                    .w_full()
                    .min_w_0()
                    .line_clamp(5)
                    .text_body()
                    .text_color(colour)
                    .child(words.clone()),
            );
        }

        let label = if approving {
            "Approving"
        } else {
            "Approve workspace"
        };
        let (background, words) = if changing {
            (colors.off_fill, colors.off_ink)
        } else {
            (colors.main, colors.on_main)
        };
        let mut approve = div()
            .id("first-run-approve")
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.0))
            .h(px(34.0))
            .w_full()
            .rounded(px(CORNER_CONTROL))
            .text_button()
            .whitespace_nowrap()
            .bg(background)
            .text_color(words);
        if approving {
            approve = approve.child(WorkingRing::new(WorkingRingSize::Small));
        }
        approve = approve.child(label.to_string());
        if !changing && !approving {
            approve = approve
                .cursor_pointer()
                .hover(move |style| style.bg(colors.over))
                .active(move |style| style.bg(colors.down))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::Approve)));
        }
        rail = rail.child(
            div()
                .flex_none()
                .mt(px(10.0))
                .w_full()
                .child(Press::new("first-run-approve-press", approve)),
        );

        let mut list = div()
            .id("first-run-set")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .mt(px(18.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(colors.line)
            .overflow_y_scroll();
        for (index, row) in rows.iter().enumerate() {
            let item = rail_row(row, colors).rounded(px(4.0));
            if lit.contains(&index) {
                let key = self
                    .ready_lit_gen
                    .wrapping_mul(10_000)
                    .wrapping_add(index as u64);
                list = list.child(Lit::new(("first-run-ready-lit", key), colors.pick, item));
            } else {
                list = list.child(item);
            }
        }
        rail = rail.child(list);
        div()
            .size_full()
            .flex()
            .flex_row()
            .items_stretch()
            .overflow_hidden()
            .child(rail)
            .child(preview_pane(pane, pane_fallback, colors))
    }

    /// The screen for describing the business.
    fn describe(&self, note: &Option<String>, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let mut page = div()
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .max_w(px(640.0))
            .child(title("Describe your business.", colors, true));
        if let Some(note) = note {
            page = page.child(
                div()
                    .mt(px(16.0))
                    .w_full()
                    .line_clamp(3)
                    .text_body()
                    .text_color(colors.ink)
                    .text_center()
                    .child(note.clone()),
            );
        }
        if let Some(bar) = &self.bar {
            page = page.child(div().mt(px(24.0)).w_full().child(bar.clone()));
        }
        page
    }

    /// The screens for connecting the AI.
    fn connect(&self, state: &ConnectState, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let heading = title("Your AI workspace.", colors, true);

        match state {
            ConnectState::Checking => column()
                .child(heading)
                .child(ring_group("Checking your AI.", colors.soft)),
            ConnectState::Choose(choice) => self.choose(choice, heading, window, colors, cx),
            ConnectState::Offer { name, sign_in_only } => {
                let label = if *sign_in_only {
                    format!("Sign in to {name}")
                } else {
                    format!("Connect {name}")
                };
                let button = Button::new("first-run-connect", label)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::Connect)));
                column()
                    .child(heading)
                    .child(div().mt(px(22.0)).child(button))
            }
            ConnectState::Installing { name } => {
                let cancel = Button::new("first-run-cancel", "Cancel")
                    .quiet()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::Cancel)));
                column()
                    .child(heading)
                    .child(ring_group(&format!("Installing {name}."), colors.ink))
                    .child(hint("This can take a few minutes.", 6.0, colors))
                    .child(div().mt(px(16.0)).child(cancel))
            }
            ConnectState::SigningIn { .. } => {
                let cancel = Button::new("first-run-cancel", "Cancel")
                    .quiet()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::Cancel)));
                column()
                    .child(heading)
                    .child(ring_group("Waiting for you to sign in.", colors.ink))
                    .child(hint(
                        "Sign in in your browser, then come back to this window.",
                        6.0,
                        colors,
                    ))
                    .child(div().mt(px(16.0)).child(cancel))
            }
            ConnectState::Failed { sentence: words } => {
                let button = Button::new("first-run-try-again", "Try again")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::Connect)));
                column()
                    .child(heading)
                    .child(sentence(words, colors.bad))
                    .child(div().mt(px(22.0)).child(button))
            }
            ConnectState::Other { sentence: words } => {
                let button = Button::new("first-run-open-settings", "Open Settings")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::OpenSettings)));
                column()
                    .child(heading)
                    .child(sentence(words, colors.soft))
                    .child(div().mt(px(22.0)).child(button))
            }
        }
    }

    /// The Connect step with more than one AI offered: a quiet line, one clickable row per
    /// AI in order, and the one main button for the picked AI under them.
    fn choose(
        &self,
        choice: &ChooseState,
        heading: Div,
        window: &Window,
        colors: ThemeColors,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut rows = div()
            .w_full()
            .mt(px(22.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(3.0))
            .border_1()
            .border_color(colors.line)
            .rounded(px(CORNER_CONTAINER));
        for (index, row) in choice.ais.iter().enumerate() {
            let picked = row.adapter == choice.chosen;
            let focus = self.row_focus(&row.adapter, cx);
            let focused = focus.is_focused(window);
            let click_focus = focus.clone();
            let click_adapter = row.adapter.clone();
            let key_adapter = row.adapter.clone();
            let mut item = div()
                .id(("first-run-ai", index))
                .flex()
                .items_center()
                .h(px(44.0))
                .px(px(10.0))
                .gap(px(12.0))
                .rounded(px(CORNER_CONTROL))
                .cursor_pointer()
                .track_focus(&focus)
                .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                    click_focus.focus(window, cx);
                    cx.emit(FirstRunEvent::Pick(click_adapter.clone()));
                }))
                .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                    if activates_row(event) {
                        cx.emit(FirstRunEvent::Pick(key_adapter.clone()));
                        cx.stop_propagation();
                    }
                }))
                .when(picked, |this| this.bg(colors.pick))
                .when(!picked, |this| {
                    this.hover(move |style| style.bg(colors.hover))
                });
            if focused {
                item = item.shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ]);
            }
            let shown_name = ai_name(&row.adapter).unwrap_or(row.name.as_str());
            rows = rows.child(
                item.child(ai_logo(&row.adapter, px(20.0), colors))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .text_color(colors.ink)
                            .child(shown_name.to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(row.status.clone()),
                    ),
            );
        }

        let name = ai_name(&choice.chosen).unwrap_or(choice.name.as_str());
        let label = match choice.action {
            ChooseAction::Continue => format!("Continue with {name}"),
            ChooseAction::Connect => format!("Connect {name}"),
            ChooseAction::SignIn => format!("Sign in to {name}"),
        };
        let action = choice.action;
        let button = Button::new("first-run-connect", label)
            .working(choice.picking)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(match action {
                    ChooseAction::Continue => FirstRunEvent::Continue,
                    ChooseAction::Connect | ChooseAction::SignIn => FirstRunEvent::Connect,
                });
            }));
        column()
            .child(heading)
            .child(sub("Select your AI.", colors))
            .child(rows)
            .child(div().mt(px(22.0)).child(button))
    }

    /// The keyboard focus handle of one choice row, made the first time it is shown.
    fn row_focus(&self, adapter: &str, cx: &mut Context<Self>) -> FocusHandle {
        let mut handles = self.row_focus.borrow_mut();
        handles
            .entry(adapter.to_string())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
}

/// Whether a key press picks the focused choice row.
fn activates_row(event: &KeyDownEvent) -> bool {
    let modifiers = &event.keystroke.modifiers;
    if modifiers.platform || modifiers.control || modifiers.alt {
        return false;
    }
    matches!(event.keystroke.key.as_str(), "enter" | "space")
}

impl Render for FirstRunView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let logo = f32::from(window.viewport_size().height) >= LOGO_MIN_HEIGHT;
        let screen = self.screen.clone();
        let body = match &screen {
            FirstRunScreen::Connect(state) => room(self.connect(state, window, cx)),
            FirstRunScreen::Describe { note } => room(self.describe(note, cx)),
            FirstRunScreen::Build { rows, foot, pane } => {
                self.build(rows, foot.as_ref(), pane, logo, cx)
            }
            FirstRunScreen::Ready {
                rows,
                approving,
                pane,
                changing,
                answer,
                lit,
                ..
            } => {
                let setup_pane = self
                    .setup_preview
                    .as_ref()
                    .map(|preview| preview.read(cx).pane())
                    .unwrap_or(SetupPane::Opening);
                self.ready(
                    rows,
                    *approving,
                    setup_pane,
                    pane,
                    *changing,
                    answer.as_ref(),
                    lit,
                    logo,
                    window,
                    cx,
                )
            }
        };
        Appear::new(("first-run-screen", self.screen_gen), body)
            .from(self.screen_from)
            .distance(20.0)
            .duration(OPEN)
            .skip(!self.screen_animate)
    }
}

/// How far through first setup a screen stands.
fn screen_rank(screen: &FirstRunScreen) -> u8 {
    match screen {
        FirstRunScreen::Connect(_) => 0,
        FirstRunScreen::Describe { .. } => 1,
        FirstRunScreen::Build { .. } => 2,
        FirstRunScreen::Ready { .. } => 3,
    }
}

/// The room the view is given: one column centred left to right and top to bottom, cut to fit.
fn room(content: Div) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .px(px(24.0))
        .child(content)
}

/// The rail at the left of the Build and Ready screens: 264 px wide, full height, with its
/// padding inside.
fn rail() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(RAIL_WIDTH))
        .h_full()
        .pt(px(26.0))
        .pr(px(20.0))
        .pb(px(18.0))
        .pl(px(24.0))
        .overflow_hidden()
}

/// The rail's title: 20 px on 26, semibold, `ink`, left aligned.
fn rail_title(text: &str, colors: ThemeColors) -> Div {
    div()
        .w_full()
        .min_w_0()
        .text_title()
        .text_color(colors.ink)
        .text_left()
        .child(text.to_string())
}

/// The rail's sub line: 12 px on 16, `soft`, left aligned, 6 px under the title. It wraps,
/// cut after `lines` when given.
fn rail_sub(text: &str, lines: Option<usize>, colors: ThemeColors) -> Div {
    let mut sub = div()
        .mt(px(6.0))
        .w_full()
        .min_w_0()
        .text_meta()
        .text_color(colors.soft)
        .text_left()
        .child(text.to_string());
    if let Some(lines) = lines {
        sub = sub.line_clamp(lines);
    }
    sub
}

/// One paragraph on the rail: body text in `soft`, wrapping, `top` pixels under what is
/// above it.
fn rail_body(text: &str, top: f32, colors: ThemeColors) -> Div {
    div()
        .mt(px(top))
        .w_full()
        .min_w_0()
        .text_body()
        .text_color(colors.soft)
        .text_left()
        .child(text.to_string())
}

/// One row of the rail: a 12 px mark, a 10 px gap, and the words on one line cut with an
/// ellipsis, 26 px high.
fn rail_row(row: &FirstRunRow, colors: ThemeColors) -> Div {
    let (mark, words_colour, words_weight) = match row.state {
        FirstRunRowState::Done => (
            Mark::new(MarkKind::Check).into_any_element(),
            colors.ink,
            FontWeight::NORMAL,
        ),
        FirstRunRowState::Working => (
            WorkingRing::new(WorkingRingSize::Small).into_any_element(),
            colors.ink,
            FontWeight::MEDIUM,
        ),
        FirstRunRowState::Later => (
            svg()
                .data(icons::CIRCLE_DASHED)
                .flex_none()
                .size(px(12.0))
                .text_color(colors.edge)
                .into_any_element(),
            colors.soft,
            FontWeight::NORMAL,
        ),
    };

    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(26.0))
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(12.0))
                .child(mark),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_body()
                .font_weight(words_weight)
                .text_color(words_colour)
                .child(row.words.clone()),
        )
}

/// The Build and Ready screen: the rail on the left and the pane taking the rest.
fn workspace_screen(rail: Div, pane_content: &PaneContent, colors: ThemeColors) -> Div {
    div()
        .size_full()
        .flex()
        .flex_row()
        .items_stretch()
        .overflow_hidden()
        .child(rail)
        .child(pane(pane_content, colors))
}

/// The time now in whole seconds since 1970.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// The foot of the Build rail: the progress line and, under it, the count and clock at the
/// left and `Stop` at the right.
fn build_foot(
    foot: &BuildFoot,
    now: u64,
    colors: ThemeColors,
    cx: &mut Context<FirstRunView>,
) -> Div {
    let clock = clock_text(foot.started, now);
    let left = match &foot.count {
        Some(count) => format!("{count} · {clock}"),
        None => clock,
    };
    let mut root = div().flex().flex_col().flex_none().w_full();
    if let Some(quiet) = foot.quiet {
        let minutes = (now.saturating_sub(quiet) / 60).max(3);
        root = root.child(
            div()
                .mb(px(12.0))
                .w_full()
                .min_w_0()
                .text_meta()
                .text_color(colors.ink)
                .child(format!(
                    "Your AI has been quiet for {minutes} minutes. It may still be working. You can wait, or stop and try again."
                )),
        );
    }
    root.child(ProgressLine::new(foot.progress)).child(
        div()
            .mt(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .child(
                div()
                    .text_meta()
                    .text_color(colors.soft)
                    .whitespace_nowrap()
                    .child(left),
            )
            .child(
                div()
                    .id("first-run-stop")
                    .text_meta()
                    .text_color(colors.soft)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(move |style| style.text_color(colors.ink))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FirstRunEvent::Stop)))
                    .child("Stop"),
            ),
    )
}

/// The time since `started` as minutes and two-digit seconds, such as `2:41`. With no
/// start time it shows `0:00`.
fn clock_text(started: Option<u64>, now: u64) -> String {
    let seconds = started.map_or(0, |started| now.saturating_sub(started));
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The pane's strip: a tab for each list and page of `preview`, with the newest marked,
/// followed by the turning ring and quiet bars while the build runs. With no tab and no
/// ring it holds three quiet bars, so it never stands empty.
fn pane_strip(preview: Option<&TurnPreview>, working: bool, colors: ThemeColors) -> Div {
    let mut strip = div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(36.0))
        .px(px(14.0))
        .gap(px(18.0))
        .border_b_1()
        .border_color(colors.line);
    if let Some(preview) = preview {
        let newest_list = match &preview.newest {
            Some(TurnNewest::List { id, .. }) => Some(id.as_str()),
            _ => None,
        };
        let newest_page = match &preview.newest {
            Some(TurnNewest::Page { id, .. }) => Some(id.as_str()),
            _ => None,
        };
        for tab in &preview.lists {
            strip = strip.child(pane_tab(
                &tab.name,
                newest_list == Some(tab.id.as_str()),
                colors,
            ));
        }
        for tab in &preview.pages {
            strip = strip.child(pane_tab(
                &tab.name,
                newest_page == Some(tab.id.as_str()),
                colors,
            ));
        }
    }
    if working {
        strip = strip.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .child(WorkingRing::new(WorkingRingSize::Small))
                .child(strip_bar(colors)),
        );
        strip = strip.child(strip_bar(colors)).child(strip_bar(colors));
    } else if preview.is_none_or(|preview| preview.lists.is_empty() && preview.pages.is_empty()) {
        strip = strip
            .child(strip_bar(colors))
            .child(strip_bar(colors))
            .child(strip_bar(colors));
    }
    strip
}

/// One tab in the pane's strip: the name in 13 px on 18, medium, on one line, with the
/// ink colour and a 2 px line on the strip's bottom edge when it is the newest.
fn pane_tab(name: &str, newest: bool, colors: ThemeColors) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h_full()
        .text_strong()
        .text_color(if newest { colors.ink } else { colors.soft })
        .whitespace_nowrap()
        .child(name.to_string())
        .when(newest, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(-1.0))
                    .h(px(2.0))
                    .bg(colors.ink),
            )
        })
}

/// The pane on the right: a bordered container holding a 36 px strip above the workspace
/// view. `content` says what the strip and view show.
fn pane(content: &PaneContent, colors: ThemeColors) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .mt(px(16.0))
        .mr(px(16.0))
        .mb(px(16.0))
        .border_1()
        .border_color(colors.line)
        .rounded(px(CORNER_CONTAINER))
        .bg(colors.raise)
        .overflow_hidden()
        .child(pane_content(content, colors))
}

/// The inside of a pane of build bars: a strip of tabs or quiet bars above the view.
fn pane_content(content: &PaneContent, colors: ThemeColors) -> Div {
    let (strip, view, dim) = match content {
        PaneContent::NothingYet { working } => (
            pane_strip(None, *working, colors),
            nothing_yet_view(colors),
            true,
        ),
        PaneContent::Preview { preview, working } => {
            let strip = pane_strip(Some(preview), *working, colors);
            match &preview.newest {
                Some(TurnNewest::List { id, columns }) => {
                    let name = preview_name(&preview.lists, id);
                    (strip, newest_list_view(&name, columns, colors), false)
                }
                Some(TurnNewest::Page { id, rows }) => {
                    let name = preview_name(&preview.pages, id);
                    (strip, newest_page_view(&name, rows, colors), false)
                }
                None => (strip, nothing_yet_view(colors), true),
            }
        }
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(strip)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .pt(px(14.0))
                .px(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .when(dim, |this| this.opacity(0.55))
                        .child(view),
                ),
        )
}

/// The Ready screen's pane: the throwaway preview window, or what stands in its place
/// while it opens or when it could not open.
fn preview_pane(pane: SetupPane, fallback: &PaneContent, colors: ThemeColors) -> Div {
    let body: AnyElement = match pane {
        SetupPane::Open(window) => {
            let key = window.entity_id();
            let view = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(window);
            Appear::new(("setup-preview-window", key), view)
                .from(Side::None)
                .distance(0.0)
                .duration(QUICK)
                .into_any_element()
        }
        SetupPane::Opening => {
            let placeholder = pane_content(&PaneContent::NothingYet { working: false }, colors);
            div()
                .relative()
                .flex()
                .flex_col()
                .size_full()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .opacity(0.55)
                        .child(placeholder),
                )
                .child(pane_message("Opening your preview", true, colors))
                .into_any_element()
        }
        SetupPane::NotOpened => {
            let build = pane_content(fallback, colors);
            div()
                .relative()
                .flex()
                .flex_col()
                .size_full()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .opacity(0.45)
                        .child(build),
                )
                .child(pane_message(
                    "Blank could not open the preview. You can still ask for changes or approve.",
                    false,
                    colors,
                ))
                .into_any_element()
        }
    };
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .mt(px(14.0))
        .mr(px(14.0))
        .mb(px(14.0))
        .border_1()
        .border_color(colors.line)
        .rounded(px(CORNER_CONTROL))
        .bg(colors.field)
        .overflow_hidden()
        .child(body)
}

/// Words in the middle of a pane, with a turning ring before them when `ring` is true.
fn pane_message(text: &str, ring: bool, colors: ThemeColors) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px(px(24.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .max_w(px(320.0))
                .text_body()
                .text_color(colors.soft)
                .when(ring, |this| {
                    this.child(WorkingRing::new(WorkingRingSize::Small))
                })
                .child(div().min_w_0().text_center().child(text.to_string())),
        )
}

/// The name a preview's lists or pages give `id`.
fn preview_name(tabs: &[TurnTab], id: &str) -> String {
    tabs.iter()
        .find(|tab| tab.id == id)
        .map(|tab| tab.name.clone())
        .unwrap_or_else(|| id.to_string())
}

/// The width share of a list's column: the first takes 1.4 and every other takes 1.
fn list_share(column: usize) -> f32 {
    if column == 0 { 1.4 } else { 1.0 }
}

/// The width of a bar in column `column` of row `row`, as a share of the column, from the
/// sample table, taking the column's number modulo four.
fn list_bar_width(row: usize, column: usize) -> f32 {
    const WIDTHS: [[f32; 4]; 7] = [
        [62.0, 48.0, 30.0, 40.0],
        [48.0, 70.0, 36.0, 44.0],
        [70.0, 40.0, 52.0, 36.0],
        [54.0, 58.0, 34.0, 48.0],
        [66.0, 44.0, 40.0, 30.0],
        [50.0, 62.0, 46.0, 40.0],
        [58.0, 36.0, 50.0, 44.0],
    ];
    WIDTHS[row][column % 4] / 100.0
}

/// The newest list in the pane: its name and empty box over a header of at most six
/// column names and seven empty rows. A list with no columns shows only the head row and
/// the seven row lines.
fn newest_list_view(name: &str, columns: &[String], colors: ThemeColors) -> Div {
    let columns = &columns[..columns.len().min(6)];
    let head = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .h(px(28.0))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(16.0))
                .line_height(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.ink)
                .child(name.to_string()),
        )
        .child(
            div()
                .flex_none()
                .w(px(66.0))
                .h(px(22.0))
                .border_1()
                .border_color(colors.line)
                .rounded(px(CORNER_CONTROL)),
        );
    let mut view = div().flex().flex_col().w_full().child(head);
    if !columns.is_empty() {
        view = view.child(
            div()
                .mt(px(8.0))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(colors.line)
                .children(columns.iter().enumerate().map(|(column, name)| {
                    div()
                        .flex_grow(list_share(column))
                        .flex_shrink(1.0)
                        .flex_basis(px(0.0))
                        .min_w_0()
                        .truncate()
                        .text_meta()
                        .text_color(colors.soft)
                        .child(name.clone())
                })),
        );
    }
    for row in 0..7 {
        view = view.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(34.0))
                .gap(px(12.0))
                .border_b_1()
                .border_color(colors.line)
                .children(columns.iter().enumerate().map(move |(column, _)| {
                    div()
                        .flex_grow(list_share(column))
                        .flex_shrink(1.0)
                        .flex_basis(px(0.0))
                        .min_w_0()
                        .child(
                            div()
                                .h(px(8.0))
                                .w(relative(list_bar_width(row, column)))
                                .rounded(px(CORNER_MARK))
                                .bg(colors.bone),
                        )
                })),
        );
    }
    view
}

/// The newest page in the pane: its name over at most four rows of boxes, with at most
/// six boxes in each row.
fn newest_page_view(name: &str, rows: &[usize], colors: ThemeColors) -> Div {
    let head = div().flex().flex_none().items_center().h(px(28.0)).child(
        div()
            .min_w_0()
            .truncate()
            .text_size(px(16.0))
            .line_height(px(22.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.ink)
            .child(name.to_string()),
    );
    let mut view = div().flex().flex_col().w_full().child(head);
    for blocks in rows.iter().take(4) {
        let mut row = div().flex().flex_none().gap(px(10.0)).mt(px(10.0));
        for _ in 0..(*blocks).min(6) {
            row = row.child(page_box(colors));
        }
        view = view.child(row);
    }
    view
}

/// One box in a page's row: 66 px high with a quiet line border, holding a short bar and
/// a taller one 12 px under it.
fn page_box(colors: ThemeColors) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .flex_basis(px(0.0))
        .min_w_0()
        .h(px(66.0))
        .p(px(12.0))
        .border_1()
        .border_color(colors.line)
        .rounded(px(CORNER_CONTAINER))
        .overflow_hidden()
        .child(
            div()
                .h(px(8.0))
                .w(relative(0.60))
                .rounded(px(CORNER_MARK))
                .bg(colors.bone),
        )
        .child(
            div()
                .mt(px(12.0))
                .h(px(12.0))
                .w(relative(0.36))
                .rounded(px(CORNER_MARK))
                .bg(colors.bone),
        )
}

/// One quiet bar in the pane's strip: 48 by 8 px, the mark corner, in `bone`.
fn strip_bar(colors: ThemeColors) -> Div {
    div()
        .flex_none()
        .w(px(48.0))
        .h(px(8.0))
        .rounded(px(CORNER_MARK))
        .bg(colors.bone)
}

/// The "nothing built yet" view inside the pane: a head bar, a header row and seven rows
/// of four columns of quiet bars.
fn nothing_yet_view(colors: ThemeColors) -> Div {
    const SHARES: [f32; 4] = [1.4, 1.0, 1.0, 0.8];
    const HEADER: [f32; 4] = [0.40, 0.50, 0.40, 0.50];
    const ROWS: [[f32; 4]; 7] = [
        [0.62, 0.48, 0.30, 0.40],
        [0.48, 0.70, 0.36, 0.44],
        [0.70, 0.40, 0.52, 0.36],
        [0.54, 0.58, 0.34, 0.48],
        [0.66, 0.44, 0.40, 0.30],
        [0.50, 0.62, 0.46, 0.40],
        [0.58, 0.36, 0.50, 0.44],
    ];
    let columns = |widths: [f32; 4]| {
        SHARES
            .into_iter()
            .zip(widths)
            .map(move |(share, width)| placeholder_column(share, width, colors))
    };
    div()
        .flex()
        .flex_col()
        .w_full()
        .child(
            div().flex().flex_none().items_center().h(px(28.0)).child(
                div()
                    .w(px(90.0))
                    .h(px(12.0))
                    .rounded(px(CORNER_MARK))
                    .bg(colors.bone),
            ),
        )
        .child(
            div()
                .mt(px(8.0))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(colors.line)
                .children(columns(HEADER)),
        )
        .children(ROWS.into_iter().map(move |widths| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(34.0))
                .gap(px(12.0))
                .border_b_1()
                .border_color(colors.line)
                .children(columns(widths))
        }))
}

/// One column of the placeholder view: a share of the row, holding a bone bar that is
/// `width` of the column wide.
fn placeholder_column(share: f32, width: f32, colors: ThemeColors) -> Div {
    div()
        .flex_grow(share)
        .flex_shrink(1.0)
        .flex_basis(px(0.0))
        .min_w_0()
        .child(
            div()
                .h(px(8.0))
                .w(relative(width))
                .rounded(px(CORNER_MARK))
                .bg(colors.bone),
        )
}

/// The centred column everything sits in.
fn column() -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .max_w(px(416.0))
}

/// The heading: Blank's lockup 32 px above the title line in the large first-run size,
/// when `logo` is true.
fn title(text: &str, colors: ThemeColors, logo: bool) -> Div {
    let mut heading = div().flex().flex_col().items_center();
    if logo {
        heading = heading.child(div().mb(px(32.0)).child(Logo::new()));
    }
    heading.child(
        div()
            .text_hello()
            .text_color(colors.ink)
            .text_center()
            .child(text.to_string()),
    )
}

/// The sub line, centred 6 px under the title.
fn sub(text: &str, colors: ThemeColors) -> Div {
    div()
        .mt(px(6.0))
        .text_body()
        .text_color(colors.soft)
        .text_center()
        .child(text.to_string())
}

/// The turning ring with a line beside it, centred as one group 22 px under the title.
fn ring_group(line: &str, colour: Hsla) -> Div {
    div()
        .mt(px(22.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(WorkingRing::new(WorkingRingSize::Small))
        .child(div().text_body().text_color(colour).child(line.to_string()))
}

/// A quiet meta line `top` pixels under what is above it.
fn hint(text: &str, top: f32, colors: ThemeColors) -> Div {
    div()
        .mt(px(top))
        .text_meta()
        .text_color(colors.soft)
        .text_center()
        .child(text.to_string())
}

/// A sentence under the title, at most 416 px wide and wrapped.
fn sentence(text: &str, colour: Hsla) -> Div {
    div()
        .mt(px(22.0))
        .max_w(px(416.0))
        .text_body()
        .text_color(colour)
        .text_center()
        .child(text.to_string())
}
