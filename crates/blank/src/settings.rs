use std::fmt;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use blank_core::{APP_VERSION, AiChoice, AiStanding, AiState, Named, Settings};
use blank_protocol::{MailKind, Mailbox};
use blank_theme::{ActiveTheme, ThemeColors, ThemeMode};
use blank_ui::{
    BackLink, Button, LevelSlider, LevelSliderEvent, Mark, MarkKind, PickChoice, PickList,
    PickListEvent, Segmented, SegmentedEvent, TextInput, TextInputEvent, TextStyles, Toast,
    ToastHolder, ToastTone, WorkingRing, WorkingRingSize, sizes,
};
use gpui::{
    App, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, KeyBinding, Render, ScrollHandle, SharedString, Stateful, Subscription, Task,
    Window, div, point, prelude::*, px,
};

use crate::actions::{FormActivate, MoveDown, MoveUp};
use crate::ai_logo::ai_logo;
use crate::plan::{CloudPlan, Prices};
use crate::restore::DataState;
use crate::store::Store;
use crate::update::{UpdatePhase, UpdateStatus};
use crate::voice_language::{self, LanguageStanding};
use crate::whatsapp::SettingsPane;

/// The width of the Settings side list, and the narrowest it may shrink to in a narrow
/// window.
const SIDE_WIDTH: f32 = 216.0;
const SIDE_MIN_WIDTH: f32 = 136.0;

/// The widest a part's column of rows gets.
const COLUMN_WIDTH: f32 = 560.0;

/// The width of the language drop-down in the Voice part.
const LANGUAGE_WIDTH: f32 = 220.0;

/// A control in a part that the keyboard can reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    SignOut,
    MailConnect,
    MailDisconnect,
    MailCancel,
    MailDisconnectYes,
    CheckAgain,
    SetUp,
    Cancel,
    OpenSetupPage,
    RetryPage,
    CodeContinue,
    Upgrade,
    MoveNow,
    OpenCloud,
    OpenCopy,
    CopyConfirm,
    CopyCancel,
    CheckUpdates,
    Restart,
    RetryLanguage,
}

impl Control {
    const ALL: [Control; 20] = [
        Self::SignOut,
        Self::MailConnect,
        Self::MailDisconnect,
        Self::MailCancel,
        Self::MailDisconnectYes,
        Self::CheckAgain,
        Self::SetUp,
        Self::Cancel,
        Self::OpenSetupPage,
        Self::RetryPage,
        Self::CodeContinue,
        Self::Upgrade,
        Self::MoveNow,
        Self::OpenCloud,
        Self::OpenCopy,
        Self::CopyConfirm,
        Self::CopyCancel,
        Self::CheckUpdates,
        Self::Restart,
        Self::RetryLanguage,
    ];

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|control| *control == self)
            .unwrap_or_default()
    }
}

/// Registers the key bindings of the Settings side names and controls.
pub fn bind_settings_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", FormActivate, Some("SettingsNav")),
        KeyBinding::new("space", FormActivate, Some("SettingsNav")),
        KeyBinding::new("up", MoveUp, Some("SettingsNav")),
        KeyBinding::new("down", MoveDown, Some("SettingsNav")),
        KeyBinding::new("enter", FormActivate, Some("SettingsControl")),
        KeyBinding::new("space", FormActivate, Some("SettingsControl")),
    ]);
}

/// What a button in the main Settings parts does when pressed.
type SettingsClick = dyn Fn(&mut SettingsView, &mut Window, &mut Context<SettingsView>);

/// Wraps a button so Tab reaches it and Enter or Space presses it.
fn focus_button(
    button: Button,
    id: impl Into<ElementId>,
    handle: &FocusHandle,
    enabled: bool,
    window: &Window,
    cx: &mut Context<SettingsView>,
    action: impl Fn(&mut SettingsView, &mut Window, &mut Context<SettingsView>) + 'static,
) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let handle = handle.clone().tab_stop(enabled);
    let focused = handle.is_focused(window) && enabled;
    let action: Rc<SettingsClick> = Rc::new(action);
    let click = action.clone();
    let button = button.on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)));
    div()
        .id(id)
        .track_focus(&handle)
        .key_context("SettingsControl")
        .on_action(cx.listener(move |this, _: &FormActivate, window, cx| {
            if enabled {
                cx.stop_propagation();
                action(this, window, cx);
            }
        }))
        .m(px(-1.0))
        .rounded(px(sizes::CORNER_CONTROL))
        .border_1()
        .border_color(if focused {
            colors.focus
        } else {
            gpui::transparent_black()
        })
        .child(button)
}

/// A part of setting the AI up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStep {
    /// Installing the AI's program.
    Installing,
    /// Signing in to the AI.
    SigningIn,
}

/// Why a part of setting the AI up did not get through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupFailureReason {
    /// It could not be started.
    CouldNotStart,
    /// It failed.
    Failed,
    /// It took too long and was stopped.
    TookTooLong,
}

/// A part of setting the AI up that did not get through, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetupFailure {
    /// The part that did not get through.
    pub step: SetupStep,
    /// Why it did not get through.
    pub reason: SetupFailureReason,
}

/// What the box under the AI's row shows for the AI's sign-in page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodeBox {
    /// Whether the sign-in page waits for a code to be pasted.
    pub needed: bool,
    /// Whether a pasted code is on its way to the server.
    pub sending: bool,
    /// Whether a pasted code was sent for this page.
    pub sent: bool,
    /// Whether the sign-in page's port is taken and there is no other page.
    pub port_taken: bool,
}

/// What the Settings view tells the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsEvent {
    /// The back link was clicked.
    Back,
    /// WhatsApp was chosen in the side list.
    WhatsApp,
    /// `Check again` was clicked.
    CheckAgain,
    /// `Open the setup page` was clicked. Carries the address.
    OpenSetupPage(String),
    /// `Set up` or `Sign in` was clicked.
    SetUp,
    /// A code was submitted in the AI's sign-in box. Carries the code.
    Code(String),
    /// `Try again` was clicked after the sign-in page's port was taken.
    RetryPage,
    /// `Cancel` was clicked.
    Cancel,
    /// `Sign out` was clicked.
    SignOut,
    /// A model or effort was chosen. Carries both choices to keep.
    SetAi(AiChoice),
    /// `Light` or `Dark` was chosen.
    ChooseLook(ThemeMode),
    /// `Check for updates` was clicked.
    CheckForUpdates,
    /// `Restart` was clicked.
    Restart,
    /// `Upgrade` was clicked.
    Upgrade,
    /// A control in the Cloud part was used.
    Cloud(crate::settings_cloud::CloudAction),
    /// `Move now` was clicked.
    MoveNow,
    /// `Open` was clicked for a workspace already on Cloud.
    OpenCloud,
    /// `Open a copy` was clicked in `Your data`.
    OpenCopy,
    /// `Open` was clicked for the copy that waits.
    ConfirmCopy,
    /// `Cancel` was clicked for the copy that waits.
    CancelCopy,
    /// `Disconnect` was confirmed for the person's mailbox.
    DisconnectMail,
    /// `Connect` was clicked for the person's mailbox.
    ConnectMail,
}

/// A small bordered label shown beside a name or version.
fn small_label(text: &str, colors: ThemeColors) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(sizes::CORNER_SMALL))
        .border_1()
        .border_color(colors.edge)
        .text_meta()
        .text_color(colors.soft)
        .whitespace_nowrap()
        .child(text.to_string())
}

/// The small outlined `Early beta` label shown beside a version.
fn early_beta_label(colors: ThemeColors) -> Div {
    small_label("Early beta", colors)
}

/// The small outlined `In use` label shown after the name of the AI in use.
fn in_use_label(colors: ThemeColors) -> Div {
    small_label("In use", colors)
}

/// A part of Settings, in the order the side list shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPart {
    /// The signed-in Blank account.
    Account,
    /// The person's mailbox.
    Email,
    /// The numbers on WhatsApp.
    WhatsApp,
    /// Light or dark.
    Look,
    /// The language the microphone listens in.
    Voice,
    /// The AI and its choices.
    Ai,
    /// The plan and payment.
    Plan,
    /// The people on a Cloud workspace.
    People,
    /// Backups, export and opening a copy.
    Data,
    /// Version and updates.
    About,
}

impl SettingsPart {
    /// Every part, in the order the side list shows them.
    const ALL: [SettingsPart; 10] = [
        Self::Account,
        Self::Email,
        Self::WhatsApp,
        Self::Look,
        Self::Voice,
        Self::Ai,
        Self::Plan,
        Self::People,
        Self::Data,
        Self::About,
    ];

    /// The name the side list and the part's heading show.
    pub fn title(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Email => "Email",
            Self::WhatsApp => "WhatsApp",
            Self::Look => "Look",
            Self::Voice => "Voice",
            Self::Ai => "AI",
            Self::Plan => "Plan",
            Self::People => "People",
            Self::Data => "Your data",
            Self::About => "About",
        }
    }

    /// Which group of the side list the part belongs to. A line sits between groups only when
    /// a part shows on both sides of it.
    fn group(self) -> u8 {
        match self {
            Self::Account | Self::Email | Self::WhatsApp | Self::Look | Self::Voice => 0,
            Self::Ai | Self::Plan | Self::People | Self::Data => 1,
            Self::About => 2,
        }
    }

    /// The part's place in [`SettingsPart::ALL`].
    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|part| *part == self)
            .unwrap_or_default()
    }
}

/// Which part shows: the part asked for when it is here, else the part chosen before while
/// it is still here, else the first part there is. Returns the part left to open when the
/// part asked for is not here yet.
fn resolve_part(
    visible: &[SettingsPart],
    chosen: SettingsPart,
    opening: Option<SettingsPart>,
) -> (SettingsPart, Option<SettingsPart>) {
    if let Some(wanted) = opening {
        if visible.contains(&wanted) {
            return (wanted, None);
        }
        let shown = if visible.contains(&chosen) {
            chosen
        } else {
            visible.first().copied().unwrap_or(SettingsPart::About)
        };
        return (shown, Some(wanted));
    }
    if visible.contains(&chosen) {
        (chosen, None)
    } else {
        (
            visible.first().copied().unwrap_or(SettingsPart::About),
            None,
        )
    }
}

/// The choices an AI offers and the ones a person chose, as the server sent them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsChoices {
    /// The models the AI offers. Empty leaves the Model row out.
    pub models: Vec<Named>,
    /// The efforts the AI offers. Empty leaves the Effort row out.
    pub efforts: Vec<Named>,
    /// The chosen model's id, or `None` for the AI's own choice.
    pub model: Option<String>,
    /// The chosen effort's id, or `None` for the AI's own choice.
    pub effort: Option<String>,
    /// The id of the model the AI uses when none is chosen, when it says.
    pub default_model: Option<String>,
    /// The id of the effort the AI uses when none is chosen, when it says.
    pub default_effort: Option<String>,
    /// The server's own version. `None` shows the app's own version.
    pub version: Option<String>,
}

impl SettingsChoices {
    /// The choices and chosen ids in a settings answer from the server.
    fn from_settings(settings: Settings) -> Self {
        Self {
            models: settings.ai.models,
            efforts: settings.ai.efforts,
            model: settings.ai.model,
            effort: settings.ai.effort,
            default_model: settings.ai.default_model,
            default_effort: settings.ai.default_effort,
            version: Some(settings.version),
        }
    }
}

/// A row in Settings whose choice the server keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceRow {
    /// The model row.
    Model,
    /// The effort row.
    Effort,
}

/// A choice sent to the server and not answered yet.
struct Saving {
    row: ChoiceRow,
    choice: AiChoice,
}

/// The signed-in Blank account as Settings shows it. It has no `Debug` that prints its
/// words, so that the email and name are never printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountDetails {
    /// The account's email, when known.
    pub email: Option<String>,
    /// The account's name, when known.
    pub name: Option<String>,
}

impl fmt::Debug for AccountDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccountDetails")
    }
}

/// The values the Settings view shows, given again whenever the store changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsValues {
    /// The prices for Cloud, when they are known.
    pub prices: Option<Prices>,
    /// Whether Blank is connected to its server.
    pub connected: bool,
    /// How the AI stands, once the server has said.
    pub ai: Option<AiDetails>,
    /// The signed-in Blank account, when sign-in is asked for and someone is signed in.
    pub account: Option<AccountDetails>,
    /// Whether an ask to look again is under way.
    pub checking: bool,
    /// Whether Blank can install this AI by itself.
    pub can_install: bool,
    /// Whether Blank can start this AI's sign-in by itself.
    pub can_sign_in: bool,
    /// The part of a set-up under way now, when one is.
    pub setup: Option<SetupStep>,
    /// The part of the last set-up that did not get through, when one did not.
    pub failure: Option<SetupFailure>,
    /// Whether an ask to start a set-up is under way.
    pub starting: bool,
    /// Whether an ask to stop a set-up is under way.
    pub cancelling: bool,
    /// How updating Blank stands.
    pub update: UpdateStatus,
}

/// What the Settings view is told about the AI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiDetails {
    /// The AI's name as a person knows it.
    pub name: String,
    /// The AI's version, when it is known.
    pub version: Option<String>,
    /// How it stands.
    pub state: AiState,
    /// The line a person types to sign in, when there is one.
    pub sign_in: Option<String>,
    /// The address of its setup page, when there is one.
    pub setup_url: Option<String>,
}

/// The models or efforts an AI offers, as choices a control shows.
fn pick_choices(offered: &[Named]) -> Vec<PickChoice> {
    offered
        .iter()
        .map(|item| PickChoice::new(item.id.clone(), item.name.clone()))
        .collect()
}

/// Every language in the pack list once, by name from A to Z, with its code as the key.
fn language_choices() -> Vec<PickChoice> {
    let mut seen: Vec<&str> = Vec::new();
    let mut choices: Vec<(&str, &str)> = Vec::new();
    for pack in blank_speech::packs() {
        for lang in &pack.languages {
            let code = lang.code.as_str();
            if !seen.contains(&code) {
                seen.push(code);
                choices.push((lang.name.as_str(), code));
            }
        }
    }
    choices.sort_by(|a, b| {
        a.0.to_lowercase()
            .cmp(&b.0.to_lowercase())
            .then_with(|| a.0.cmp(b.0))
    });
    choices
        .into_iter()
        .map(|(name, code)| PickChoice::new(code, name))
        .collect()
}

/// The choices the light and dark control shows.
fn look_choices() -> Vec<PickChoice> {
    vec![
        PickChoice::new("light", "Light"),
        PickChoice::new("dark", "Dark"),
    ]
}

/// The key of `mode` in the light and dark control.
fn look_key(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Light => "light",
        ThemeMode::Dark => "dark",
    }
}

/// The setup address, only when it begins with `https://`. Anything else counts as none.
fn setup_address(address: Option<&str>) -> Option<&str> {
    address.filter(|raw| raw.starts_with("https://"))
}

/// The first line Settings shows for the AI standing in `state`.
pub(crate) fn state_line(name: &str, state: AiState) -> String {
    match state {
        AiState::Ready => format!("{name} is ready."),
        AiState::NotSignedIn => "Not signed in.".to_string(),
        AiState::NotInstalled => "Not installed on this computer.".to_string(),
        AiState::Unknown => format!("Blank could not tell whether {name} is ready."),
    }
}

/// The line Settings shows when setting the AI up failed in `step` for `reason`.
pub(crate) fn failure_line(name: &str, step: SetupStep, reason: SetupFailureReason) -> String {
    match (step, reason) {
        (SetupStep::Installing, SetupFailureReason::CouldNotStart) => {
            "Blank could not start the installer.".to_string()
        }
        (SetupStep::Installing, SetupFailureReason::Failed) => {
            format!("Blank could not install {name}.")
        }
        (SetupStep::Installing, SetupFailureReason::TookTooLong) => {
            format!("Installing {name} took too long and was stopped.")
        }
        (SetupStep::SigningIn, SetupFailureReason::CouldNotStart) => {
            "Blank could not start the sign-in.".to_string()
        }
        (SetupStep::SigningIn, SetupFailureReason::Failed) => {
            "The sign-in did not finish.".to_string()
        }
        (SetupStep::SigningIn, SetupFailureReason::TookTooLong) => {
            "The sign-in took too long and was stopped.".to_string()
        }
    }
}

/// The mark at the left of the AI's row.
enum RowMark {
    /// One of the still shapes.
    Still(MarkKind),
    /// The turning ring that shows a set-up or a check under way.
    Working,
}

/// What an AI row's state hands to its layout: its mark, version, line, line colour, help
/// and action.
type AiRowParts<'a> = (
    RowMark,
    Option<&'a str>,
    String,
    Hsla,
    Option<Div>,
    Option<Stateful<Div>>,
);

/// Settings: how the AI on this computer stands and what to do about it.
pub struct SettingsView {
    /// The name of the place the back link returns to.
    back: SharedString,
    /// The part shown on the right.
    shown_part: SettingsPart,
    /// The part Settings was opened on, while it waits to show.
    opening: Option<SettingsPart>,
    /// The keyboard's handles on the names in the side list.
    part_focus: [FocusHandle; 10],
    /// The keyboard's handles on the controls of the parts.
    control_focus: [FocusHandle; 20],
    /// The keyboard's handles on the buttons that pick another AI.
    other_ai_focus: Vec<FocusHandle>,
    values: SettingsValues,
    side_scroll: ScrollHandle,
    part_scroll: ScrollHandle,
    /// The server's choices for the AI, once they have been read.
    choices: Option<SettingsChoices>,
    /// The choice sent to the server and not answered yet.
    saving: Option<Saving>,
    /// The row whose last save was refused.
    failed: Option<ChoiceRow>,
    /// Whether the choices are being read from the server.
    loading: bool,
    /// Whether a failed read of the choices was already reported since one last worked.
    read_failure_warned: bool,
    /// The models the AI offers.
    model: Entity<Segmented>,
    /// The efforts the AI offers, lowest first.
    effort: Entity<LevelSlider>,
    _choice_events: [Subscription; 2],
    /// The choices of light or dark.
    look: Entity<Segmented>,
    _look_event: Subscription,
    /// The language choices in the Voice part, once it has been shown.
    language_pick: Option<Entity<PickList>>,
    _language_events: Option<Subscription>,
    /// How the chosen language's pack stood when last drawn.
    language_shown: LanguageStanding,
    /// Whether a task is watching a language pack download.
    language_watching: bool,
    #[cfg(feature = "shots")]
    language_preview: Option<(String, LanguageStanding)>,
    /// The view itself, which holds the keyboard when Settings opens.
    focus_handle: FocusHandle,
    /// Whether the view has taken the keyboard for itself when it opened.
    focus_placed: bool,
    /// The AIs offered, in the order offered, when more than one is to be shown.
    offered: Vec<AiStanding>,
    /// The adapter name of the AI in use.
    chosen: Option<String>,
    /// Whether a pick of another AI is under way.
    picking: bool,
    /// The adapter name of the AI being picked, while its pick is on its way.
    picking_adapter: Option<String>,
    /// The name of the AI being picked, for the toast that says it is in use.
    picking_name: Option<String>,
    /// The server's words when it refused the last pick.
    pick_failure: Option<String>,
    /// What `Your data` shows while the business is on this computer.
    data: Option<DataState>,
    /// The person's mailbox, when there is one.
    mail: Option<Mailbox>,
    /// WhatsApp's own pages, when the window has them.
    whatsapp: Option<Entity<SettingsPane>>,
    /// Whether the mailbox asks before it is disconnected.
    disconnect_asking: bool,
    /// The toasts this view shows, such as the one that says the AI changed.
    toasts: Entity<ToastHolder>,
    /// The parts of Settings about a business on Cloud.
    pub(crate) cloud: crate::settings_cloud::CloudUi,
    /// The next id to give a toast.
    next_toast: u64,
    /// What the box under the AI's row shows for the AI's sign-in page.
    code_box: CodeBox,
    /// The field for a code the AI's sign-in page shows, once one is needed.
    code_input: Option<Entity<TextInput>>,
    _code_events: Option<Subscription>,
    /// Whether this account pays for a Cloud workspace of its own.
    paid_cloud: bool,
    /// What Cloud holds for that workspace, once known.
    cloud_plan: Option<CloudPlan>,
    /// The time words in the shown part, as last drawn.
    clock_key: Option<String>,
    /// The timer that checks whether those words have changed.
    _clock: Option<Task<()>>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl SettingsView {
    /// A Settings view whose back link names `back`. Until it is given values it shows that
    /// Blank is not connected.
    pub fn new(back: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        let look = cx.new(|cx| {
            Segmented::new(cx)
                .with_choices(look_choices())
                .with_chosen(look_key(cx.theme().mode))
        });
        let look_event = cx.subscribe(&look, |this, _, event: &SegmentedEvent, cx| {
            let SegmentedEvent::Picked(key) = event;
            let mode = match key.as_ref() {
                "dark" => ThemeMode::Dark,
                _ => ThemeMode::Light,
            };
            this.choose_look(mode, cx);
        });
        let model = cx.new(|cx| Segmented::new(cx).full());
        let effort = cx.new(LevelSlider::new);
        let choice_events = [
            cx.subscribe(&model, |this, _, event: &SegmentedEvent, cx| {
                let SegmentedEvent::Picked(key) = event;
                this.choose_model(key.to_string(), cx);
            }),
            cx.subscribe(&effort, |this, _, event: &LevelSliderEvent, cx| {
                let LevelSliderEvent::Picked(key) = event;
                this.choose_effort(key.to_string(), cx);
            }),
        ];
        let toasts = cx.new(ToastHolder::new);
        Self {
            back: back.into(),
            shown_part: SettingsPart::Account,
            opening: None,
            part_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            control_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            other_ai_focus: Vec::new(),
            values: SettingsValues {
                prices: None,
                connected: false,
                ai: None,
                account: None,
                checking: false,
                can_install: false,
                can_sign_in: false,
                setup: None,
                failure: None,
                starting: false,
                cancelling: false,
                update: UpdateStatus::default(),
            },
            side_scroll: ScrollHandle::new(),
            part_scroll: ScrollHandle::new(),
            choices: None,
            saving: None,
            failed: None,
            loading: false,
            read_failure_warned: false,
            model,
            effort,
            _choice_events: choice_events,
            look,
            _look_event: look_event,
            language_pick: None,
            _language_events: None,
            language_shown: LanguageStanding::Ready,
            language_watching: false,
            #[cfg(feature = "shots")]
            language_preview: None,
            focus_handle: cx.focus_handle(),
            focus_placed: false,
            offered: Vec::new(),
            chosen: None,
            picking: false,
            picking_adapter: None,
            picking_name: None,
            pick_failure: None,
            data: None,
            mail: None,
            whatsapp: None,
            disconnect_asking: false,
            toasts,
            cloud: crate::settings_cloud::CloudUi::new(cx),
            next_toast: 0,
            code_box: CodeBox::default(),
            code_input: None,
            _code_events: None,
            paid_cloud: false,
            cloud_plan: None,
            clock_key: None,
            _clock: None,
        }
    }

    /// The words that depend on the time now in the part shown.
    fn current_clock_key(&self) -> Option<String> {
        if !self.cloud.on_cloud() || !self.cloud.is_owner() {
            return None;
        }
        match self.shown_part {
            SettingsPart::Plan => self.cloud.plan_time_key(),
            SettingsPart::Data => self.cloud.data_time_key(),
            _ => None,
        }
    }

    /// Checks the time words at each new minute, and draws again only when one changes.
    fn watch_clock(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        let Some(key) = key else {
            self.clock_key = None;
            self._clock = None;
            return;
        };
        self.clock_key = Some(key);
        if self._clock.is_some() {
            return;
        }
        self._clock = Some(cx.spawn(async move |this, cx| {
            loop {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis() as u64)
                    .unwrap_or(0);
                let wait = 60_000u64.saturating_sub(now % 60_000).max(1);
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                let more = this
                    .update(cx, |view, cx| {
                        let key = view.current_clock_key();
                        if view.clock_key != key {
                            view.clock_key = key.clone();
                            if key.is_some() {
                                cx.notify();
                            }
                        }
                        key.is_some()
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        }));
    }

    /// Whether `part` has something to show for this person now.
    fn part_available(&self, part: SettingsPart) -> bool {
        match part {
            SettingsPart::Account => self.values.account.is_some(),
            SettingsPart::Email => {
                matches!(&self.mail, Some(Mailbox::Connected { .. } | Mailbox::None))
            }
            SettingsPart::WhatsApp => self.whatsapp.is_some(),
            SettingsPart::Look | SettingsPart::Voice | SettingsPart::Ai | SettingsPart::About => {
                true
            }
            SettingsPart::Plan => {
                if self.cloud.on_cloud() {
                    self.cloud.is_owner()
                } else if self.paid_cloud {
                    self.cloud_plan.is_some()
                } else {
                    self.values.prices.is_some()
                }
            }
            SettingsPart::People => {
                self.cloud.on_cloud() && self.cloud.is_owner() && self.cloud.shows_people()
            }
            SettingsPart::Data => {
                if self.cloud.on_cloud() {
                    self.cloud.is_owner()
                } else {
                    self.data.is_some()
                }
            }
        }
    }

    /// The parts that have something to show, in side-list order.
    fn visible_parts(&self) -> Vec<SettingsPart> {
        SettingsPart::ALL
            .into_iter()
            .filter(|part| self.part_available(*part))
            .collect()
    }

    /// Keeps the shown part one that is here, and opens the part Settings was opened on once
    /// it is here.
    fn sync_chosen(&mut self, cx: &mut Context<Self>) {
        let visible = self.visible_parts();
        let (chosen, opening) = resolve_part(&visible, self.shown_part, self.opening);
        let changed = chosen != self.shown_part;
        self.shown_part = chosen;
        self.opening = opening;
        if changed {
            self.part_scroll.set_offset(point(px(0.0), px(0.0)));
            cx.notify();
        }
    }

    /// Opens Settings on `part` once it has something to show.
    pub fn open_on(&mut self, part: SettingsPart, cx: &mut Context<Self>) {
        self.opening = Some(part);
        self.sync_chosen(cx);
    }

    /// Hands the view WhatsApp's own pages.
    pub fn set_whatsapp(&mut self, pane: Entity<SettingsPane>) {
        self.whatsapp = Some(pane);
    }

    /// Scrolls the part shown to its end.
    pub fn show_end(&mut self, cx: &mut Context<Self>) {
        self.part_scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Whether `part` is the one that shows.
    pub fn shows(&self, part: SettingsPart) -> bool {
        self.shown_part == part
    }

    /// Chooses the part shown, when it has something to show.
    fn choose_part(&mut self, part: SettingsPart, cx: &mut Context<Self>) {
        if self.part_available(part) {
            if part == SettingsPart::WhatsApp {
                cx.emit(SettingsEvent::WhatsApp);
            }
            self.opening = None;
            if self.shown_part != part {
                self.shown_part = part;
                self.part_scroll.set_offset(point(px(0.0), px(0.0)));
            }
            cx.notify();
        }
    }

    /// Moves the keyboard and the shown part to the next name up or down.
    fn step_part(
        &mut self,
        from: SettingsPart,
        step: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible = self.visible_parts();
        let Some(index) = visible.iter().position(|part| *part == from) else {
            return;
        };
        let next = if step < 0 {
            index.saturating_sub(1)
        } else {
            (index + 1).min(visible.len().saturating_sub(1))
        };
        let part = visible[next];
        self.choose_part(part, cx);
        self.part_focus[part.index()].focus(window, cx);
    }

    /// Keeps one keyboard handle for each AI offered.
    fn sync_other_ai_focus(&mut self, cx: &mut Context<Self>) {
        self.other_ai_focus.truncate(self.offered.len());
        while self.other_ai_focus.len() < self.offered.len() {
            self.other_ai_focus.push(cx.focus_handle().tab_stop(true));
        }
    }

    /// Shows freshly given values.
    pub fn show(&mut self, values: SettingsValues, cx: &mut Context<Self>) {
        self.values = values;
        self.sync_store(cx);
        self.sync_model_control(cx);
        self.sync_effort_control(cx);
        self.sync_chosen(cx);
        cx.notify();
    }

    /// Shows what the store knows about the business on Cloud.
    pub fn show_cloud(
        &mut self,
        snapshot: crate::settings_cloud::CloudSettingsView,
        cx: &mut Context<Self>,
    ) {
        self.cloud.show_cloud(snapshot, cx);
        self.sync_chosen(cx);
        if let Some(words) = self.cloud.take_toast() {
            let id = self.next_toast;
            self.next_toast = self.next_toast.wrapping_add(1);
            self.toasts.update(cx, |holder, cx| {
                holder.push(Toast::new(id, words).tone(ToastTone::Good), cx);
            });
        }
    }

    /// Shows whether this account pays for Cloud and what its machine holds, once known.
    pub fn set_cloud_plan(&mut self, paid: bool, plan: Option<CloudPlan>, cx: &mut Context<Self>) {
        if self.paid_cloud == paid && self.cloud_plan == plan {
            return;
        }
        self.paid_cloud = paid;
        self.cloud_plan = plan;
        self.sync_chosen(cx);
        cx.notify();
    }

    /// Shows what the `Your data` part shows, or hides it with `None`.
    pub fn show_data(&mut self, data: Option<DataState>, cx: &mut Context<Self>) {
        if self.data != data {
            self.data = data;
            self.sync_chosen(cx);
            cx.notify();
        }
    }

    /// Shows the person's mailbox in the `Your email` part, or hides it with `None`.
    pub fn show_mail(&mut self, mailbox: Option<Mailbox>, cx: &mut Context<Self>) {
        if self.mail != mailbox {
            self.mail = mailbox;
            self.disconnect_asking = false;
            self.sync_chosen(cx);
            cx.notify();
        }
    }

    /// Shows the disconnect question, for a picture.
    pub fn preview_disconnect(&mut self, cx: &mut Context<Self>) {
        self.disconnect_asking = true;
        cx.notify();
    }

    /// Shows what the box under the AI's row shows for the AI's sign-in page.
    pub fn show_code_box(&mut self, code_box: CodeBox, cx: &mut Context<Self>) {
        if self.code_box == code_box {
            return;
        }
        if !code_box.needed
            && let Some(input) = &self.code_input
        {
            input.update(cx, |input, cx| input.clear(cx));
        }
        self.code_box = code_box;
        cx.notify();
    }

    /// Puts `text` in the code field, for a picture.
    pub fn set_code_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.ensure_code_input(window, cx);
        input.update(cx, |input, cx| input.set_text(text, cx));
        cx.notify();
    }

    /// Makes the code field once it is needed.
    fn ensure_code_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        if let Some(input) = &self.code_input {
            return input.clone();
        }
        let input = cx.new(|cx| TextInput::new(window, cx));
        let events = cx.subscribe_in(
            &input,
            window,
            |this: &mut SettingsView, _, event: &TextInputEvent, _window, cx| match event {
                TextInputEvent::Changed => cx.notify(),
                TextInputEvent::Submitted(text) => this.submit_code(text.clone(), cx),
            },
        );
        self.code_input = Some(input.clone());
        self._code_events = Some(events);
        input
    }

    /// Asks the server to take `code` when the field holds one and the button is on.
    fn submit_code(&mut self, code: String, cx: &mut Context<Self>) {
        if code.is_empty() || self.code_box.sending || self.code_box.sent {
            return;
        }
        cx.emit(SettingsEvent::Code(code));
    }

    /// The `Continue` button of the code box, off while the field is empty and after a
    /// code was sent.
    fn continue_button(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let disabled = self.code_box.sending
            || self.code_box.sent
            || self
                .code_input
                .as_ref()
                .is_none_or(|input| input.read(cx).is_empty());
        let button = Button::new("settings-code-continue", "Continue")
            .disabled(disabled)
            .working(self.code_box.sending);
        self.control_button(
            button,
            Control::CodeContinue,
            !disabled,
            window,
            cx,
            |this, _, cx| {
                let text = this
                    .code_input
                    .as_ref()
                    .map(|input| input.read(cx).text().to_string())
                    .unwrap_or_default();
                this.submit_code(text, cx);
            },
        )
    }

    /// The `Code` row under the AI's row: its label, field and `Continue` button.
    fn code_box_row(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let input = self.code_input.as_ref()?.clone();
        let colors = cx.theme().colors;
        let field = div()
            .flex_none()
            .w(px(200.0))
            .h(px(sizes::CONTROL_HEIGHT))
            .px(px(9.0))
            .flex()
            .items_center()
            .rounded(px(sizes::CORNER_CONTROL))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.field)
            .child(input);
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(12.0))
                .mt(px(12.0))
                .child(
                    div()
                        .flex_none()
                        .text_body()
                        .text_color(colors.soft)
                        .child("Code"),
                )
                .child(field)
                .child(self.continue_button(window, cx)),
        )
    }

    /// The `Try again` button shown when the sign-in page's port is taken.
    fn retry_button(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        self.control_button(
            Button::new("settings-code-try-again", "Try again"),
            Control::RetryPage,
            true,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::RetryPage),
        )
    }

    /// Shows the AIs offered and which one is in use from the shared store, when there is
    /// one.
    fn sync_store(&mut self, cx: &mut Context<Self>) {
        let Some(store) = Store::shared(cx) else {
            return;
        };
        let (offered, chosen, picking) = {
            let store = store.read(cx);
            (
                store.ais().to_vec(),
                store.chosen_ai().map(str::to_string),
                store.is_picking_ai(),
            )
        };
        self.offered = offered;
        self.sync_other_ai_focus(cx);
        self.picking = picking;
        if self.chosen != chosen {
            self.note_chosen(chosen.clone());
        }
        if !picking && let Some(target) = self.picking_adapter.take() {
            let name = self
                .picking_name
                .take()
                .or_else(|| {
                    self.offered
                        .iter()
                        .find(|ai| ai.adapter == target)
                        .map(|ai| ai.name.clone())
                })
                .unwrap_or_default();
            if chosen.as_deref() == Some(target.as_str()) && !name.is_empty() {
                self.tell_now_using(name, cx);
            }
        }
    }

    /// Notes that the AI in use is now `chosen`, starting its choices fresh.
    fn note_chosen(&mut self, chosen: Option<String>) {
        self.chosen = chosen;
        self.choices = None;
        self.saving = None;
        self.failed = None;
        self.loading = false;
        self.read_failure_warned = false;
        self.pick_failure = None;
    }

    /// Shows the words the server gave when it refused a pick, in the part's line for a
    /// failure.
    pub fn pick_failed(&mut self, words: impl Into<String>, cx: &mut Context<Self>) {
        self.picking = false;
        self.picking_adapter = None;
        self.picking_name = None;
        self.pick_failure = Some(words.into());
        cx.notify();
    }

    /// Shows a toast that says Blank is now using the AI named `name`.
    fn tell_now_using(&mut self, name: String, cx: &mut Context<Self>) {
        let id = self.next_toast;
        self.next_toast = self.next_toast.wrapping_add(1);
        self.toasts.update(cx, |holder, cx| {
            holder.push(
                Toast::new(id, format!("Now using {name}.")).tone(ToastTone::Good),
                cx,
            );
        });
    }

    /// Shows the AIs offered, which one is in use and, when a pick is on its way, the
    /// adapter it is for, for a picture or a view without a store.
    pub fn show_offered(
        &mut self,
        ais: Vec<AiStanding>,
        chosen: &str,
        picking: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.offered = ais;
        self.sync_other_ai_focus(cx);
        let chosen = Some(chosen.to_string());
        if self.chosen != chosen {
            self.note_chosen(chosen);
        }
        self.picking = picking.is_some();
        self.picking_adapter = picking.map(str::to_string);
        self.picking_name = None;
        self.pick_failure = None;
        cx.notify();
    }

    /// Whether a pick of another AI is on its way.
    fn picking_active(&self) -> bool {
        self.picking || self.picking_adapter.is_some()
    }

    /// Whether a set-up of the AI in use is running or about to.
    fn setup_running(&self) -> bool {
        self.values.setup.is_some() || self.values.starting || self.values.cancelling
    }

    /// Asks the server to use the AI named `adapter`, and to set it up straight away when
    /// `set_up` is true.
    fn start_pick(&mut self, adapter: String, set_up: bool, cx: &mut Context<Self>) {
        if self.picking_active() || self.setup_running() {
            return;
        }
        let Some(store) = Store::shared(cx) else {
            return;
        };
        if store.read(cx).is_picking_ai() {
            return;
        }
        self.pick_failure = None;
        self.picking = true;
        self.picking_adapter = Some(adapter.clone());
        self.picking_name = self
            .offered
            .iter()
            .find(|ai| ai.adapter == adapter)
            .map(|ai| ai.name.clone());
        store.update(cx, |store, cx| {
            if set_up {
                store.pick_ai_and_set_up(&adapter, cx);
            } else {
                store.pick_ai(&adapter, cx);
            }
        });
        if !store.read(cx).is_picking_ai() {
            self.picking = false;
            self.picking_adapter = None;
            self.picking_name = None;
        }
        cx.notify();
    }

    /// Whether more than one AI is offered and shown.
    fn shows_several(&self) -> bool {
        if self.cloud.on_cloud() && !self.cloud.is_owner() {
            return false;
        }
        self.values.connected && self.offered.len() > 1
    }

    /// The adapter name of the AI in use.
    pub(crate) fn in_use_adapter(&self) -> Option<&str> {
        self.chosen
            .as_deref()
            .or_else(|| self.offered.first().map(|ai| ai.adapter.as_str()))
    }

    /// The values the view holds, as last shown.
    pub fn values(&self) -> &SettingsValues {
        &self.values
    }

    /// Shows the choices and chosen model and effort the server sent.
    pub fn show_choices(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.choices = Some(SettingsChoices::from_settings(settings));
        self.saving = None;
        self.failed = None;
        self.loading = false;
        self.read_failure_warned = false;
        self.sync_model_control(cx);
        self.sync_effort_control(cx);
        cx.notify();
    }

    /// Shows the choices and chosen model and effort directly, for a picture or a view
    /// without a server.
    pub fn show_choice_values(&mut self, choices: SettingsChoices, cx: &mut Context<Self>) {
        self.choices = Some(choices);
        self.saving = None;
        self.failed = None;
        self.loading = false;
        self.read_failure_warned = false;
        self.sync_model_control(cx);
        self.sync_effort_control(cx);
        cx.notify();
    }

    /// Puts the keyboard on the control of `row`, for a picture.
    pub fn focus_choice(
        &mut self,
        row: ChoiceRow,
        _index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_placed = true;
        let handle = match row {
            ChoiceRow::Model => self.model.read(cx).focus_handle(cx),
            ChoiceRow::Effort => self.effort.read(cx).focus_handle(cx),
        };
        window.focus(&handle, cx);
    }

    /// Whether the view still waits for the server's choices to be read.
    pub fn needs_settings(&self) -> bool {
        self.choices.is_none() && !self.loading
    }

    /// Says that reading the choices from the server has begun.
    pub fn loading_settings(&mut self) {
        self.loading = true;
    }

    /// Says that reading the choices from the server did not finish. Answers whether this is
    /// the first failure since a read last worked.
    pub fn settings_failed(&mut self, cx: &mut Context<Self>) -> bool {
        self.loading = false;
        let first = !self.read_failure_warned;
        self.read_failure_warned = true;
        cx.notify();
        first
    }

    /// Shows that the server refused the last choice or could not be reached: the row goes
    /// back to what held before and shows the red line under it.
    pub fn save_failed(&mut self, cx: &mut Context<Self>) {
        if let Some(saving) = self.saving.take() {
            self.failed = Some(saving.row);
        }
        self.sync_model_control(cx);
        self.sync_effort_control(cx);
        cx.notify();
    }

    /// Shows the refusal under `row`, for a picture.
    pub fn refuse_choice(&mut self, row: ChoiceRow, cx: &mut Context<Self>) {
        self.saving = None;
        self.failed = Some(row);
        self.sync_model_control(cx);
        self.sync_effort_control(cx);
        cx.notify();
    }

    /// The model and effort to show: the choice being saved when there is one, else the one
    /// that holds, else the AI's default.
    fn shown_ai_choices(&self) -> (Option<SharedString>, Option<SharedString>) {
        let Some(choices) = &self.choices else {
            return (None, None);
        };
        let (model, effort) = match &self.saving {
            Some(saving) => (&saving.choice.model, &saving.choice.effort),
            None => (&choices.model, &choices.effort),
        };
        let shown = |chosen: &Option<String>, default: &Option<String>| {
            chosen.clone().or_else(|| default.clone()).map(Into::into)
        };
        (
            shown(model, &choices.default_model),
            shown(effort, &choices.default_effort),
        )
    }

    /// Picks `model` and sends both choices to the server. The AI's default is kept as no
    /// choice, so it goes on following what the AI uses.
    fn choose_model(&mut self, model: String, cx: &mut Context<Self>) {
        if self.saving.is_some() || self.picking_active() {
            self.sync_model_control(cx);
            return;
        }
        let Some(choices) = &self.choices else {
            return;
        };
        let model = (choices.default_model.as_ref() != Some(&model)).then_some(model);
        let effort = choices.effort.clone();
        let current = choices.model.clone();
        if current == model {
            self.failed = None;
            cx.notify();
            return;
        }
        let choice = AiChoice { model, effort };
        self.failed = None;
        self.saving = Some(Saving {
            row: ChoiceRow::Model,
            choice: choice.clone(),
        });
        self.sync_model_control(cx);
        cx.emit(SettingsEvent::SetAi(choice));
        cx.notify();
    }

    /// Picks `mode` for the look of the window.
    fn choose_look(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        if cx.theme().mode != mode {
            cx.emit(SettingsEvent::ChooseLook(mode));
        }
    }

    /// Picks `effort` and sends both choices to the server. The AI's default is kept as no
    /// choice, so it goes on following what the AI uses.
    fn choose_effort(&mut self, effort: String, cx: &mut Context<Self>) {
        if self.saving.is_some() || self.picking_active() {
            self.sync_effort_control(cx);
            return;
        }
        let Some(choices) = &self.choices else {
            return;
        };
        let effort = (choices.default_effort.as_ref() != Some(&effort)).then_some(effort);
        let model = choices.model.clone();
        let current = choices.effort.clone();
        if current == effort {
            self.failed = None;
            cx.notify();
            return;
        }
        let choice = AiChoice { model, effort };
        self.failed = None;
        self.saving = Some(Saving {
            row: ChoiceRow::Effort,
            choice: choice.clone(),
        });
        self.sync_effort_control(cx);
        cx.emit(SettingsEvent::SetAi(choice));
        cx.notify();
    }

    /// One Settings row: its words on the left, its control on the right, with a line above.
    fn setting_row(cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(20.0))
            .min_h(px(32.0))
            .py(px(14.0))
            .border_t_1()
            .border_color(colors.line)
    }

    /// The words at the left of a row: a title and, when there is one, a line under it.
    fn setting_words(
        title: impl Into<String>,
        line: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let mut words = div().flex().flex_col().flex_1().min_w_0().child(
            div()
                .text_strong()
                .text_color(colors.ink)
                .child(title.into()),
        );
        if let Some(line) = line {
            words = words.child(div().text_body().text_color(colors.soft).child(line));
        }
        words
    }

    /// The buttons at the right of a row.
    fn row_actions() -> Div {
        div().flex().flex_none().items_center().gap(px(8.0))
    }

    /// Wraps one of the part controls so Tab reaches it and Enter or Space presses it.
    fn control_button(
        &self,
        button: Button,
        control: Control,
        enabled: bool,
        window: &Window,
        cx: &mut Context<Self>,
        action: impl Fn(&mut SettingsView, &mut Window, &mut Context<SettingsView>) + 'static,
    ) -> Stateful<Div> {
        focus_button(
            button,
            ("settings-control", control.index()),
            &self.control_focus[control.index()],
            enabled,
            window,
            cx,
            action,
        )
    }

    /// The red line under a row whose save was refused.
    fn save_failed_line(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        div()
            .text_body()
            .text_color(colors.bad)
            .child("Blank could not save that. Try again.")
    }

    /// Shows the model choices and the one in use.
    fn sync_model_control(&mut self, cx: &mut Context<Self>) {
        let Some(choices) = &self.choices else {
            return;
        };
        let models = pick_choices(&choices.models);
        let (shown, _) = self.shown_ai_choices();
        self.model.update(cx, |control, cx| {
            control.set_choices(models, cx);
            control.set_chosen(shown, cx);
        });
        cx.notify();
    }

    /// Shows the effort choices and the one in use.
    fn sync_effort_control(&mut self, cx: &mut Context<Self>) {
        let Some(choices) = &self.choices else {
            return;
        };
        let efforts = pick_choices(&choices.efforts);
        let (_, shown) = self.shown_ai_choices();
        self.effort.update(cx, |control, cx| {
            control.set_levels(efforts, cx);
            control.set_chosen(shown, cx);
        });
        cx.notify();
    }

    /// One choice under the AI in use: its words, then `control`, which gives each of
    /// `offered` an equal share of the width, with `Default` under the AI's default.
    fn ai_choice_row(
        &self,
        row: ChoiceRow,
        words: Div,
        control: impl IntoElement,
        offered: &[Named],
        default: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let failed = (self.failed == Some(row)).then(|| self.save_failed_line(cx));
        let default = offered
            .iter()
            .position(|item| Some(item.id.as_str()) == default)
            .map(|at| {
                div()
                    .flex()
                    .w_full()
                    .text_meta()
                    .text_color(colors.soft)
                    .children((0..offered.len()).map(|index| {
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .justify_center()
                            .when(index == at, |this| this.child("Default"))
                    }))
            });
        Self::setting_row(cx).pl(px(32.0)).child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(10.0))
                .child(words)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(control)
                        .children(default),
                )
                .children(failed),
        )
    }

    /// The `Model` row: each model the AI offers.
    fn model_row(&self, choices: &SettingsChoices, cx: &mut Context<Self>) -> Div {
        let words = Self::setting_words("Model", None, cx);
        self.ai_choice_row(
            ChoiceRow::Model,
            words,
            self.model.clone(),
            &choices.models,
            choices.default_model.as_deref(),
            cx,
        )
    }

    /// The model and effort rows under the AI in use, when there are any.
    fn ai_choices(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(choices) = self.choices.as_ref() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if !choices.models.is_empty() {
            rows.push(self.model_row(choices, cx));
        }
        if !choices.efforts.is_empty() {
            rows.push(self.effort_row(choices, cx));
        }
        rows
    }

    /// The `Plan` row: what Cloud holds for somebody who pays, or the free plan with its
    /// upgrade when prices are known.
    fn plan_section(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.paid_cloud {
            let plan = self.cloud_plan?;
            let (line, button) = match plan {
                CloudPlan::NotMoved => (
                    "Your business isn't on Cloud yet.",
                    self.control_button(
                        Button::new("settings-move-now", "Move now"),
                        Control::MoveNow,
                        true,
                        window,
                        cx,
                        |_, _, cx| cx.emit(SettingsEvent::MoveNow),
                    ),
                ),
                CloudPlan::Moved => (
                    "Your business is on Cloud.",
                    self.control_button(
                        Button::new("settings-open-cloud", "Open"),
                        Control::OpenCloud,
                        true,
                        window,
                        cx,
                        |_, _, cx| cx.emit(SettingsEvent::OpenCloud),
                    ),
                ),
            };
            return Some(
                Self::setting_row(cx)
                    .child(Self::setting_words("Cloud", Some(line.to_string()), cx))
                    .child(Self::row_actions().child(button)),
            );
        }
        self.values.prices?;
        let upgrade = self.control_button(
            Button::new("settings-upgrade", "Upgrade"),
            Control::Upgrade,
            true,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::Upgrade),
        );
        Some(
            Self::setting_row(cx)
                .child(Self::setting_words(
                    "Free",
                    Some("One person, on this computer.".to_string()),
                    cx,
                ))
                .child(Self::row_actions().child(upgrade)),
        )
    }

    /// The `Open a copy` button.
    fn open_copy_button(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        self.control_button(
            Button::new("settings-open-copy", "Open a copy").plain(),
            Control::OpenCopy,
            true,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::OpenCopy),
        )
    }

    /// The `Your data` row, while the business is on this computer.
    fn data_section(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let data = self.data.as_ref()?;
        let colors = cx.theme().colors;
        let row = match data {
            DataState::Idle => Self::setting_row(cx)
                .child(Self::setting_words(
                    "Open a copy",
                    Some("A copy you exported from Cloud opens here.".to_string()),
                    cx,
                ))
                .child(Self::row_actions().child(self.open_copy_button(window, cx))),
            DataState::Asking { file } => Self::setting_row(cx)
                .child(Self::setting_words(
                    format!("Open \"{file}\"?"),
                    Some("What is in Blank now is kept in a folder on this computer.".to_string()),
                    cx,
                ))
                .child(
                    Self::row_actions()
                        .child(self.control_button(
                            Button::new("settings-copy-confirm", "Open"),
                            Control::CopyConfirm,
                            true,
                            window,
                            cx,
                            |_, _, cx| cx.emit(SettingsEvent::ConfirmCopy),
                        ))
                        .child(self.control_button(
                            Button::new("settings-copy-cancel", "Cancel").plain(),
                            Control::CopyCancel,
                            true,
                            window,
                            cx,
                            |_, _, cx| cx.emit(SettingsEvent::CancelCopy),
                        )),
                ),
            DataState::Opening => Self::setting_row(cx).child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(8.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child(WorkingRing::new(WorkingRingSize::Small))
                    .child("Opening the copy."),
            ),
            DataState::Problem(problem) => {
                let mut row = Self::setting_row(cx).child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .text_body()
                        .text_color(colors.ink)
                        .child(problem.words()),
                );
                if matches!(problem, crate::restore::CopyProblem::Newer) {
                    row = row.child(
                        Self::row_actions().child(self.check_for_updates_button(window, cx)),
                    );
                } else {
                    row = row.child(Self::row_actions().child(self.open_copy_button(window, cx)));
                }
                row
            }
        };
        Some(row)
    }

    /// The mailbox's address and `Disconnect`, the question that asks once before
    /// disconnecting it, or `No mailbox connected` with `Connect`.
    fn mail_section(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let Some(mailbox) = &self.mail else {
            return None;
        };
        let (kind, address) = match mailbox {
            Mailbox::None => {
                let connect = self.control_button(
                    Button::new("settings-mail-connect", "Connect"),
                    Control::MailConnect,
                    true,
                    window,
                    cx,
                    |_, _, cx| cx.emit(SettingsEvent::ConnectMail),
                );
                return Some(
                    Self::setting_row(cx)
                        .child(Self::setting_words("No mailbox connected", None, cx))
                        .child(Self::row_actions().child(connect)),
                );
            }
            Mailbox::Connected { kind, address, .. } => (kind, address),
        };
        let kind_word = match kind {
            MailKind::Gmail => "Gmail",
            MailKind::Outlook => "Outlook",
        };
        let row = if self.disconnect_asking {
            Self::setting_row(cx)
                .child(Self::setting_words(
                    "Disconnect this mailbox?",
                    Some(format!("Your email stays in {kind_word}.")),
                    cx,
                ))
                .child(
                    Self::row_actions()
                        .child(self.control_button(
                            Button::new("settings-mail-disconnect-no", "Cancel").plain(),
                            Control::MailCancel,
                            true,
                            window,
                            cx,
                            |this, _, cx| {
                                this.disconnect_asking = false;
                                cx.notify();
                            },
                        ))
                        .child(self.control_button(
                            Button::new("settings-mail-disconnect-yes", "Disconnect").danger(),
                            Control::MailDisconnectYes,
                            true,
                            window,
                            cx,
                            |this, _, cx| {
                                this.disconnect_asking = false;
                                cx.emit(SettingsEvent::DisconnectMail);
                                cx.notify();
                            },
                        )),
                )
        } else {
            Self::setting_row(cx)
                .child(Self::setting_words(
                    address.clone(),
                    Some(kind_word.to_string()),
                    cx,
                ))
                .child(Self::row_actions().child(self.control_button(
                    Button::new("settings-mail-disconnect", "Disconnect").plain(),
                    Control::MailDisconnect,
                    true,
                    window,
                    cx,
                    |this, _, cx| {
                        this.disconnect_asking = true;
                        cx.notify();
                    },
                )))
        };
        Some(row)
    }

    /// The `Window` row: light or dark.
    fn look_row(&self, cx: &mut Context<Self>) -> Div {
        Self::setting_row(cx)
            .child(Self::setting_words("Window", None, cx))
            .child(self.look.clone())
    }

    /// How the chosen language's pack stands now.
    fn language_standing(&self) -> LanguageStanding {
        #[cfg(feature = "shots")]
        if let Some((_, standing)) = &self.language_preview {
            return standing.clone();
        }
        voice_language::standing()
    }

    /// The language code in use.
    fn language_chosen(&self) -> String {
        #[cfg(feature = "shots")]
        if let Some((code, _)) = &self.language_preview {
            return code.clone();
        }
        voice_language::chosen()
    }

    /// Saves a newly picked language and starts its download when needed.
    fn choose_language(&mut self, code: &str, cx: &mut Context<Self>) {
        #[cfg(feature = "shots")]
        if self.language_preview.is_some() {
            if let Some((chosen, _)) = &mut self.language_preview {
                *chosen = code.to_string();
            }
            cx.notify();
            return;
        }
        voice_language::choose(code);
        self.language_shown = self.language_standing();
        self.watch_language(cx);
        cx.notify();
    }

    /// Tries the chosen language's download again.
    fn retry_language(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "shots")]
        if self.language_preview.is_some() {
            return;
        }
        voice_language::retry();
        self.language_shown = self.language_standing();
        self.watch_language(cx);
        cx.notify();
    }

    /// Draws the part again as a download's progress changes or it ends.
    fn watch_language(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "shots")]
        if self.language_preview.is_some() {
            return;
        }
        if self.language_watching
            || !matches!(self.language_shown, LanguageStanding::Getting { .. })
        {
            return;
        }
        self.language_watching = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let more = this
                    .update(cx, |view, cx| {
                        let now = view.language_standing();
                        if now != view.language_shown {
                            view.language_shown = now.clone();
                            cx.notify();
                        }
                        matches!(now, LanguageStanding::Getting { .. })
                    })
                    .unwrap_or(false);
                if !more {
                    let _ = this.update(cx, |view, _| view.language_watching = false);
                    break;
                }
            }
        })
        .detach();
    }

    /// The drop-down of every language the packs hold, once the Voice part is shown.
    fn ensure_language_pick(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PickList> {
        if let Some(pick) = &self.language_pick {
            return pick.clone();
        }
        let code = self.language_chosen();
        let pick = cx.new(|cx| {
            PickList::new(window, cx)
                .with_no_none()
                .with_filter()
                .with_choices(language_choices())
                .with_chosen(code)
        });
        let events = cx.subscribe_in(
            &pick,
            window,
            |this: &mut SettingsView, _, event: &PickListEvent, _window, cx| {
                if let PickListEvent::Picked(Some(code)) = event {
                    let code = code.to_string();
                    this.choose_language(&code, cx);
                }
            },
        );
        self.language_pick = Some(pick.clone());
        self._language_events = Some(events);
        pick
    }

    /// The `Language` row: the language in use, how its pack stands, and its drop-down.
    fn voice_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pick = self.ensure_language_pick(window, cx);
        let standing = self.language_standing();
        self.language_shown = standing.clone();
        self.watch_language(cx);
        let colors = cx.theme().colors;
        let code = self.language_chosen();
        let name = blank_speech::language_name(&code)
            .unwrap_or(code.as_str())
            .to_string();
        let failure = matches!(standing, LanguageStanding::Failed)
            .then(|| format!("{name} didn't download. Check your internet."));
        let mut words = Self::setting_words("Language", failure, cx);
        if let LanguageStanding::Getting { progress } = &standing {
            words = words.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child(crate::voice_pill::ring(*progress, colors))
                    .child(format!("Getting {name} ready")),
            );
        }
        let mut row = Self::setting_row(cx).child(words);
        if matches!(standing, LanguageStanding::Failed) {
            row = row.child(Self::row_actions().child(self.control_button(
                Button::new("settings-language-try-again", "Try again").plain(),
                Control::RetryLanguage,
                true,
                window,
                cx,
                |this, _, cx| this.retry_language(cx),
            )));
        }
        row.child(div().flex_none().w(px(LANGUAGE_WIDTH)).child(pick))
    }

    /// Shows a language and how its pack stands, for a picture.
    #[cfg(feature = "shots")]
    pub fn preview_voice_language(
        &mut self,
        code: &str,
        standing: LanguageStanding,
        cx: &mut Context<Self>,
    ) {
        self.language_preview = Some((code.to_string(), standing.clone()));
        self.language_shown = standing;
        if let Some(pick) = &self.language_pick {
            pick.update(cx, |pick, cx| {
                pick.set_chosen(Some(code.to_string().into()), cx)
            });
        }
        cx.notify();
    }

    /// The `Blank` row: the version of Blank this window is talking to, how updating
    /// stands, and its action.
    fn about_row(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let update = &self.values.update;
        let (words, button): (Option<String>, Option<Stateful<Div>>) =
            match &update.phase {
                UpdatePhase::NotInstalled => (None, None),
                UpdatePhase::NotWritable => (
                    Some(if cfg!(target_os = "macos") {
                        "Move Blank to the Applications folder to get updates.".to_string()
                    } else {
                        "Move Blank to a folder you can write to, to get updates.".to_string()
                    }),
                    None,
                ),
                UpdatePhase::Idle => (None, Some(self.check_for_updates_button(window, cx))),
                UpdatePhase::Checking => (Some("Checking for updates…".to_string()), None),
                UpdatePhase::UpToDate => (
                    Some("Blank is up to date.".to_string()),
                    Some(self.check_for_updates_button(window, cx)),
                ),
                UpdatePhase::Downloading { version } => {
                    (Some(format!("Downloading Blank {version}…")), None)
                }
                UpdatePhase::Ready { version } => (
                    Some(format!("Blank {version} is ready.")),
                    Some(self.control_button(
                        Button::new("settings-update-restart", "Restart")
                            .plain()
                            .disabled(update.restarting),
                        Control::Restart,
                        !update.restarting,
                        window,
                        cx,
                        |_, _, cx| cx.emit(SettingsEvent::Restart),
                    )),
                ),
                UpdatePhase::CheckUnreachable => (
                    Some(
                        "Blank could not check for updates. Check your internet connection and try again."
                            .to_string(),
                    ),
                    Some(self.check_for_updates_button(window, cx)),
                ),
                UpdatePhase::CheckFailed => (
                    Some("Blank could not check for updates. Try again later.".to_string()),
                    Some(self.check_for_updates_button(window, cx)),
                ),
            };
        let version = self
            .choices
            .as_ref()
            .and_then(|choices| choices.version.as_deref())
            .unwrap_or(APP_VERSION);
        let mut details = div().flex().flex_col().flex_1().min_w_0().child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_strong()
                        .text_color(colors.ink)
                        .child(format!("Version {version}")),
                )
                .child(early_beta_label(colors)),
        );
        if let Some(words) = words {
            details = details.child(div().text_body().text_color(colors.soft).child(words));
        }
        let mut row = Self::setting_row(cx).child(details);
        if let Some(button) = button {
            row = row.child(Self::row_actions().child(button));
        }
        row
    }

    /// The quiet `Check for updates` button.
    fn check_for_updates_button(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        self.control_button(
            Button::new("settings-update-check", "Check for updates").plain(),
            Control::CheckUpdates,
            true,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::CheckForUpdates),
        )
    }

    /// The signed-in account's name and email, and `Sign out`.
    fn account_section(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let Some(account) = &self.values.account else {
            return div();
        };
        let words = match (&account.name, &account.email) {
            (Some(name), Some(email)) => Self::setting_words(name.clone(), Some(email.clone()), cx),
            (None, Some(email)) => Self::setting_words(email.clone(), None, cx),
            (Some(name), None) => Self::setting_words(name.clone(), None, cx),
            (None, None) => div().flex().flex_col().flex_1().min_w_0().child(
                div()
                    .text_body()
                    .text_color(colors.soft)
                    .child("Signed in."),
            ),
        };
        let sign_out = self.control_button(
            Button::new("settings-sign-out", "Sign out").plain(),
            Control::SignOut,
            true,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::SignOut),
        );
        Self::setting_row(cx)
            .child(words)
            .child(Self::row_actions().child(sign_out))
    }

    /// The `Effort` row: each effort the AI offers, with the quiet line that says what effort
    /// costs.
    fn effort_row(&self, choices: &SettingsChoices, cx: &mut Context<Self>) -> Div {
        let words = Self::setting_words(
            "Effort",
            Some("More effort gives better work and takes longer.".to_string()),
            cx,
        );
        self.ai_choice_row(
            ChoiceRow::Effort,
            words,
            self.effort.clone(),
            &choices.efforts,
            choices.default_effort.as_deref(),
            cx,
        )
    }

    /// A `Check again` button. While a look again is under way it reads `Checking` and shows
    /// the working form.
    fn check_again(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let button = Button::new(
            "settings-check-again",
            if self.values.checking {
                "Checking"
            } else {
                "Check again"
            },
        )
        .plain()
        .working(self.values.checking)
        .disabled(self.picking_active());
        self.control_button(
            button,
            Control::CheckAgain,
            !self.picking_active() && !self.values.checking,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::CheckAgain),
        )
    }

    /// The button that opens the AI's setup page.
    fn open_setup_page(
        &self,
        address: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let address = address.to_string();
        let button = Button::new("settings-open-setup-page", "Open the setup page")
            .disabled(self.picking_active());
        self.control_button(
            button,
            Control::OpenSetupPage,
            !self.picking_active(),
            window,
            cx,
            move |_, _, cx| cx.emit(SettingsEvent::OpenSetupPage(address.clone())),
        )
    }

    /// The `Set up` or `Sign in` button, whichever `label` names. It is the main button.
    /// While an ask to start is under way it reads `Starting` and shows the working form.
    fn set_up(
        &self,
        label: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let button = Button::new(
            "settings-set-up",
            if self.values.starting {
                "Starting"
            } else {
                label
            },
        )
        .working(self.values.starting)
        .disabled(self.picking_active());
        self.control_button(
            button,
            Control::SetUp,
            !self.picking_active() && !self.values.starting,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::SetUp),
        )
    }

    /// The `Cancel` button, the quiet style. While an ask to stop is under way it reads
    /// `Cancelling` and shows the working form.
    fn cancel(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let button = Button::new(
            "settings-cancel",
            if self.values.cancelling {
                "Cancelling"
            } else {
                "Cancel"
            },
        )
        .quiet()
        .working(self.values.cancelling)
        .disabled(self.picking_active());
        self.control_button(
            button,
            Control::Cancel,
            !self.picking_active() && !self.values.cancelling,
            window,
            cx,
            |_, _, cx| cx.emit(SettingsEvent::Cancel),
        )
    }

    /// Help under the second line: a sentence, then a line to type in its own box when there is
    /// one, then a note when there is one.
    fn help(
        &self,
        sentence: &str,
        line: Option<&str>,
        note: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let mut help = div()
            .flex()
            .flex_col()
            .mt(px(8.0))
            .max_w(px(560.0))
            .text_body()
            .text_color(colors.soft)
            .child(sentence.to_string());
        if let Some(line) = line {
            help = help.child(
                div()
                    .self_start()
                    .mt(px(8.0))
                    .py(px(6.0))
                    .px(px(10.0))
                    .rounded(px(sizes::CORNER_CONTROL))
                    .border_1()
                    .border_color(colors.line)
                    .bg(colors.field)
                    .whitespace_nowrap()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(line.to_string()),
            );
        }
        if let Some(note) = note {
            help = help.child(
                div()
                    .mt(px(8.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child(note.to_string()),
            );
        }
        help
    }

    /// The AI's row. The view shows it under the group head; the picture tool stacks rows of
    /// several views to show every state.
    pub fn row(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let base = || {
            div()
                .flex_none()
                .flex()
                .items_start()
                .gap(px(12.0))
                .min_h(px(32.0))
                .py(px(14.0))
                .border_t_1()
                .border_color(colors.line)
        };

        if self.cloud.on_cloud() && !self.cloud.is_owner() {
            return self.teammate_ai_row(cx);
        }
        if !self.values.connected {
            return base().child(
                div()
                    .text_body()
                    .text_color(colors.soft)
                    .child("Blank is not connected to its workspace, so it cannot check your AI."),
            );
        }

        let Some(ai) = &self.values.ai else {
            return base()
                .child(
                    div()
                        .flex_none()
                        .self_start()
                        .mt(px(4.0))
                        .child(WorkingRing::new(WorkingRingSize::Small)),
                )
                .child(
                    div()
                        .text_body()
                        .text_color(colors.soft)
                        .child("Checking your AI."),
                );
        };

        let name = ai.name.as_str();
        let known_version = ai.version.as_deref().filter(|version| !version.is_empty());
        let (kind, version, line, line_colour, help, button): AiRowParts<'_> = match self
            .values
            .setup
        {
            Some(SetupStep::Installing) => (
                RowMark::Working,
                known_version,
                format!("Installing {name}."),
                colors.ink,
                Some(self.help("This can take a few minutes.", None, None, cx)),
                Some(self.cancel(window, cx)),
            ),
            Some(SetupStep::SigningIn) => {
                let sentence = if self.code_box.needed {
                    format!(
                        "Your browser has opened the sign-in page for {name}. Sign in there, then paste the code it shows."
                    )
                } else if self.code_box.port_taken {
                    "Another sign-in is open on this computer. Close it, then try again."
                        .to_string()
                } else {
                    format!(
                        "Your browser has opened the sign-in page for {name}. Sign in there, then come back to this window."
                    )
                };
                let note = (!self.code_box.port_taken).then_some("Blank never sees your password.");
                (
                    RowMark::Working,
                    known_version,
                    "Waiting for you to sign in.".to_string(),
                    colors.ink,
                    Some(self.help(&sentence, None, note, cx)),
                    Some(self.cancel(window, cx)),
                )
            }
            None => match ai.state {
                // Nothing to say or do about an AI that works.
                AiState::Ready => (
                    RowMark::Still(MarkKind::Check),
                    known_version,
                    String::new(),
                    colors.ink,
                    None,
                    None,
                ),
                AiState::NotSignedIn => {
                    let sign_in = ai.sign_in.as_deref().filter(|line| !line.trim().is_empty());
                    if self.values.can_sign_in {
                        let sign_in_failure = self
                            .values
                            .failure
                            .filter(|failure| failure.step == SetupStep::SigningIn);
                        if let Some(failure) = sign_in_failure {
                            let line = failure_line(name, SetupStep::SigningIn, failure.reason);
                            let help = if self.cloud.on_cloud() {
                                self.help(crate::settings_cloud::support_help(), None, None, cx)
                            } else {
                                match sign_in {
                                    Some(sign_in) => self.help(
                                        "Try again. If it keeps happening, open the Terminal app, type the line below and press Return.",
                                        Some(sign_in),
                                        None,
                                        cx,
                                    ),
                                    None => self.help("Try again in a moment.", None, None, cx),
                                }
                            };
                            (
                                RowMark::Still(MarkKind::Look),
                                known_version,
                                line,
                                colors.bad,
                                Some(help),
                                Some(self.set_up("Sign in", window, cx)),
                            )
                        } else {
                            let help = self.help(
                                &format!(
                                    "Blank opens the sign-in page for {name} in your browser. Sign in there to connect it."
                                ),
                                None,
                                Some("Blank never sees your password."),
                                cx,
                            );
                            (
                                RowMark::Still(MarkKind::Look),
                                known_version,
                                crate::settings_cloud::owner_ai_line(
                                    self.cloud.on_cloud(),
                                    name,
                                    AiState::NotSignedIn,
                                ),
                                colors.ink,
                                Some(help),
                                Some(self.set_up("Sign in", window, cx)),
                            )
                        }
                    } else {
                        let help = if self.cloud.on_cloud() {
                            self.help(crate::settings_cloud::support_help(), None, None, cx)
                        } else {
                            match sign_in {
                                Some(line) => self.help(
                                    "Open the Terminal app, type the line below and press Return. Then follow what it says.",
                                    Some(line),
                                    Some("Blank checks again when you come back to this window."),
                                    cx,
                                ),
                                None => self.help(
                                    &format!("Sign in to {name} on this computer."),
                                    None,
                                    Some("Blank checks again when you come back to this window."),
                                    cx,
                                ),
                            }
                        };
                        (
                            RowMark::Still(MarkKind::Look),
                            known_version,
                            crate::settings_cloud::owner_ai_line(
                                self.cloud.on_cloud(),
                                name,
                                AiState::NotSignedIn,
                            ),
                            colors.ink,
                            Some(help),
                            Some(self.check_again(window, cx)),
                        )
                    }
                }
                AiState::NotInstalled => {
                    if self.values.can_install {
                        let install_failure = self
                            .values
                            .failure
                            .filter(|failure| failure.step == SetupStep::Installing);
                        if let Some(failure) = install_failure {
                            let line = failure_line(name, SetupStep::Installing, failure.reason);
                            let help = self.help(
                                "Check your internet connection and try again.",
                                None,
                                None,
                                cx,
                            );
                            (
                                RowMark::Still(MarkKind::Look),
                                None,
                                line,
                                colors.bad,
                                Some(help),
                                Some(self.set_up("Set up", window, cx)),
                            )
                        } else {
                            let help = self.help(
                                &format!(
                                    "Blank can install {name} for you. Then your browser opens so you can sign in."
                                ),
                                None,
                                None,
                                cx,
                            );
                            (
                                RowMark::Still(MarkKind::Look),
                                None,
                                crate::settings_cloud::owner_ai_line(
                                    self.cloud.on_cloud(),
                                    name,
                                    AiState::NotInstalled,
                                ),
                                colors.ink,
                                Some(help),
                                Some(self.set_up("Set up", window, cx)),
                            )
                        }
                    } else {
                        let address = setup_address(ai.setup_url.as_deref());
                        let (help, button) = if self.cloud.on_cloud() {
                            (
                                self.help(crate::settings_cloud::support_help(), None, None, cx),
                                self.check_again(window, cx),
                            )
                        } else {
                            match address {
                                Some(address) => (
                                    self.help(
                                        &format!(
                                            "{name} is a program that runs in the terminal. Its setup page shows how to install it."
                                        ),
                                        None,
                                        Some("Blank checks again when you come back to this window."),
                                        cx,
                                    ),
                                    self.open_setup_page(address, window, cx),
                                ),
                                None => (
                                    self.help(
                                        &format!("Install {name} on this computer."),
                                        None,
                                        Some("Blank checks again when you come back to this window."),
                                        cx,
                                    ),
                                    self.check_again(window, cx),
                                ),
                            }
                        };
                        (
                            RowMark::Still(MarkKind::Look),
                            None,
                            crate::settings_cloud::owner_ai_line(
                                self.cloud.on_cloud(),
                                name,
                                AiState::NotInstalled,
                            ),
                            colors.ink,
                            Some(help),
                            Some(button),
                        )
                    }
                }
                AiState::Unknown => (
                    RowMark::Still(MarkKind::Look),
                    known_version,
                    crate::settings_cloud::owner_ai_line(
                        self.cloud.on_cloud(),
                        name,
                        AiState::Unknown,
                    ),
                    colors.bad,
                    None,
                    Some(self.check_again(window, cx)),
                ),
            },
        };

        let mut line1 = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(ai.name.clone()),
            );
        let several = self.shows_several();
        if several && button.is_some() {
            line1 = line1.child(in_use_label(colors));
        }
        if let Some(version) = version {
            line1 = line1.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(version.to_string()),
            );
        }

        let state_mark = match kind {
            RowMark::Still(kind) => Mark::new(kind).into_any_element(),
            RowMark::Working => WorkingRing::new(WorkingRingSize::Small).into_any_element(),
        };
        let mut text = div().flex().flex_col().flex_1().min_w_0().child(line1);
        let one_line = line.is_empty();
        if !one_line {
            text = text.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(state_mark)
                    .child(div().text_body().text_color(line_colour).child(line)),
            );
        }
        if let Some(help) = help {
            text = text.child(help);
        }
        if self.values.setup == Some(SetupStep::SigningIn) {
            if self.code_box.needed {
                if let Some(controls) = self.code_box_row(window, cx) {
                    text = text.child(controls);
                }
            } else if self.code_box.port_taken {
                text = text.child(
                    div()
                        .self_start()
                        .mt(px(10.0))
                        .child(self.retry_button(window, cx)),
                );
            }
        }

        let logo = ai_logo(self.in_use_adapter().unwrap_or_default(), px(22.0), colors);
        let mut row = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(20.0))
            .min_h(px(32.0))
            .py(px(14.0))
            .border_t_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .when(one_line, |this| this.items_center())
                    .when(!one_line, |this| this.items_start())
                    .gap(px(12.0))
                    .child(logo)
                    .child(text),
            );
        if let Some(button) = button {
            row = row.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .min_w(px(104.0))
                    .child(button),
            );
        } else if several {
            row = row.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .child(Mark::new(MarkKind::Check))
                    .child(div().text_body().text_color(colors.ink).child("In use")),
            );
        }
        row
    }

    /// The rows of the AIs offered, in the order offered: the one in use the way it
    /// always is, and each other one its name, how it stands and the button that picks it.
    fn offered_rows(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Div> {
        if !self.shows_several() {
            let mut rows = vec![self.row(window, cx)];
            rows.extend(self.ai_choices(cx));
            return rows;
        }
        let chosen = self.in_use_adapter().map(str::to_string);
        if !self
            .offered
            .iter()
            .any(|ai| Some(ai.adapter.as_str()) == chosen.as_deref())
        {
            let mut rows = vec![self.row(window, cx)];
            rows.extend(self.ai_choices(cx));
            return rows;
        }
        let mut rows = Vec::with_capacity(self.offered.len() + 2);
        for (index, ai) in self.offered.iter().enumerate() {
            if Some(ai.adapter.as_str()) == chosen.as_deref() {
                rows.push(self.row(window, cx));
                rows.extend(self.ai_choices(cx));
            } else {
                rows.push(self.other_ai_row(index, ai, window, cx));
            }
        }
        rows
    }

    /// One row for an offered AI other than the one in use: its name, how it stands and
    /// the button that picks it.
    fn other_ai_row(
        &self,
        index: usize,
        ai: &AiStanding,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let blocked = self.setup_running() || self.picking_active();
        let name = ai.name.clone();
        let line_colour = if ai.state == AiState::Unknown {
            colors.bad
        } else {
            colors.ink
        };
        let this_picking = self.picking_adapter.as_deref() == Some(ai.adapter.as_str());
        let (label, set_up) = match ai.state {
            AiState::NotSignedIn => (format!("Sign in to {name}"), true),
            AiState::NotInstalled => (format!("Set up {name}"), true),
            AiState::Ready | AiState::Unknown => (format!("Use {name}"), false),
        };
        let mut button = Button::new(("settings-use-ai", index), label).plain();
        if this_picking {
            button = button.working(true);
        } else if blocked {
            button = button.disabled(true);
        }
        let handle = self
            .other_ai_focus
            .get(index)
            .cloned()
            .unwrap_or_else(|| cx.focus_handle().tab_stop(true));
        let adapter = ai.adapter.clone();
        let button = focus_button(
            button,
            ("settings-use-ai", index),
            &handle,
            !this_picking && !blocked,
            window,
            cx,
            move |this, _, cx| this.start_pick(adapter.clone(), set_up, cx),
        );
        let state = (ai.state != AiState::Ready).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .when(ai.state != AiState::Unknown, |this| {
                    this.child(Mark::new(MarkKind::Look))
                })
                .child(div().text_body().text_color(line_colour).child(
                    crate::settings_cloud::owner_ai_line(self.cloud.on_cloud(), &name, ai.state),
                ))
        });
        let version = ai.version.as_deref().filter(|version| !version.is_empty());
        let mut line1 = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(name.clone()),
            );
        if let Some(version) = version {
            line1 = line1.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(version.to_string()),
            );
        }
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(20.0))
            .min_h(px(32.0))
            .py(px(14.0))
            .border_t_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .gap(px(12.0))
                    .child(ai_logo(&ai.adapter, px(22.0), colors))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(line1)
                            .children(state)
                            .child(
                                div()
                                    .mt(px(2.0))
                                    .text_meta()
                                    .text_color(colors.soft)
                                    .child("Switching starts a new conversation."),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .min_w(px(104.0))
                    .child(button),
            )
    }

    /// The server's words when it refused a pick, when one was refused.
    fn pick_failure_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let words = self.pick_failure.clone()?;
        let colors = cx.theme().colors;
        Some(
            div()
                .flex_none()
                .pt(px(10.0))
                .text_body()
                .text_color(colors.bad)
                .child(words),
        )
    }

    /// The heading at the top of a part, with the seats count beside People when known.
    fn part_heading(&self, part: SettingsPart, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let mut head = div()
            .flex()
            .flex_none()
            .items_baseline()
            .gap(px(12.0))
            .mb(px(14.0))
            .child(
                div()
                    .text_plan()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.ink)
                    .child(part.title()),
            );
        if part == SettingsPart::People
            && let Some(info) = self.cloud.people_info()
        {
            head = head.child(
                div()
                    .ml_auto()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(info),
            );
        }
        head
    }

    /// One name in the side list, marked when it is the part shown.
    fn part_name(
        &self,
        part: SettingsPart,
        chosen: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let handle = self.part_focus[part.index()].clone();
        let focused = handle.is_focused(window);
        let click_focus = handle.clone();
        let activate_focus = handle.clone();
        div()
            .id(("settings-part", part.index()))
            .track_focus(&handle)
            .key_context("SettingsNav")
            .on_action(cx.listener(move |this, _: &FormActivate, window, cx| {
                this.choose_part(part, cx);
                activate_focus.focus(window, cx);
            }))
            .on_action(cx.listener(move |this, _: &MoveUp, window, cx| {
                this.step_part(part, -1, window, cx);
            }))
            .on_action(cx.listener(move |this, _: &MoveDown, window, cx| {
                this.step_part(part, 1, window, cx);
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                click_focus.focus(window, cx);
                this.choose_part(part, cx);
            }))
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(sizes::CORNER_CONTROL))
            .border_1()
            .border_color(if focused {
                colors.focus
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .when(chosen, |this| this.bg(colors.pick))
            .when(!chosen, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(chosen, |this| this.text_button())
                    .when(!chosen, |this| this.text_body())
                    .text_color(colors.ink)
                    .child(part.title()),
            )
    }

    /// The rows of the part shown.
    fn part_body(
        &mut self,
        part: SettingsPart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        match part {
            SettingsPart::Account => Some(self.account_section(window, cx)),
            SettingsPart::Email => self.mail_section(window, cx),
            SettingsPart::WhatsApp => {
                let pane = self.whatsapp.clone()?;
                Some(div().flex().flex_col().child(pane))
            }
            SettingsPart::Look => Some(div().flex().flex_col().child(self.look_row(cx))),
            SettingsPart::Voice => Some(div().flex().flex_col().child(self.voice_row(window, cx))),
            SettingsPart::Ai => Some(self.ai_section(window, cx)),
            SettingsPart::Plan => {
                if self.cloud.on_cloud() {
                    if self.cloud.is_owner() {
                        Some(self.cloud.plan_section(window, cx))
                    } else {
                        None
                    }
                } else {
                    self.plan_section(window, cx)
                }
            }
            SettingsPart::People => {
                if self.cloud.on_cloud() && self.cloud.is_owner() && self.cloud.shows_people() {
                    Some(self.cloud.people_section(window, cx))
                } else {
                    None
                }
            }
            SettingsPart::Data => {
                if self.cloud.on_cloud() {
                    if self.cloud.is_owner() {
                        Some(self.cloud.your_data_section(window, cx))
                    } else {
                        None
                    }
                } else {
                    self.data_section(window, cx)
                }
            }
            SettingsPart::About => Some(div().flex().flex_col().child(self.about_row(window, cx))),
        }
    }

    /// The AI part: every AI offered, the choices of the one in use, and a refused pick.
    fn ai_section(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col();
        for row in self.offered_rows(window, cx) {
            body = body.child(row);
        }
        if self.shows_several()
            && let Some(line) = self.pick_failure_line(cx)
        {
            body = body.child(line);
        }
        body
    }

    /// Handles keys while the Settings view itself holds the keyboard. Tab moves to the first
    /// choice on the screen, and Space and Enter change nothing. A field on the page keeps its
    /// spaces.
    fn key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if key == "tab" {
            cx.stop_propagation();
            if event.keystroke.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
        } else if key == "enter"
            || (self.focus_handle.is_focused(window)
                && (key == "space" || event.keystroke.key_char.as_deref() == Some(" ")))
        {
            cx.stop_propagation();
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let clock_key = self.current_clock_key();
        self.watch_clock(clock_key, cx);
        if !self.focus_placed {
            self.focus_placed = true;
            window.focus(&self.focus_handle, cx);
        }
        if self.code_box.needed {
            self.ensure_code_input(window, cx);
        }

        let visible = self.visible_parts();
        let mut nav = div().flex().flex_col().flex_none();
        let mut last_group = None;
        for part in &visible {
            let group = part.group();
            if last_group.is_some_and(|last| last != group) {
                nav = nav.child(
                    div()
                        .flex_none()
                        .h(px(1.0))
                        .mx(px(10.0))
                        .my(px(10.0))
                        .bg(colors.line),
                );
            }
            last_group = Some(group);
            nav = nav.child(self.part_name(*part, *part == self.shown_part, window, cx));
        }
        let side = div()
            .id("settings-side")
            .flex()
            .flex_col()
            .flex_grow_0()
            // It gives way before the part beside it does.
            .flex_shrink(1000.0)
            .flex_basis(px(SIDE_WIDTH))
            .min_w(px(SIDE_MIN_WIDTH))
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.side_scroll)
            .py(px(18.0))
            .px(px(12.0))
            .border_r_1()
            .border_color(colors.line)
            .child(
                div().flex().flex_none().ml(px(10.0)).child(
                    BackLink::new("settings-back", self.back.clone())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Back))),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .mt(px(6.0))
                    .mx(px(10.0))
                    .mb(px(14.0))
                    .text_title()
                    .text_color(colors.ink)
                    .truncate()
                    .child("Settings"),
            )
            .child(nav);

        // WhatsApp's pages have their own names and widths.
        let own_heading = self.shown_part == SettingsPart::WhatsApp;
        let mut column = div().flex().flex_col().w_full();
        if !own_heading {
            column = column
                .max_w(px(COLUMN_WIDTH))
                .child(self.part_heading(self.shown_part, cx));
        }
        if let Some(body) = self.part_body(self.shown_part, window, cx) {
            column = column.child(body);
        }
        let part = div()
            .id("settings-part")
            .flex()
            .flex_col()
            .flex_grow_1()
            .flex_shrink_1()
            .flex_basis(px(COLUMN_WIDTH))
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.part_scroll)
            .px(px(40.0))
            .pt(px(if own_heading { 24.0 } else { 26.0 }))
            .pb(px(26.0))
            .child(column);

        div()
            .relative()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key_down))
            .child(side)
            .child(part)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right(px(16.0))
                    .bottom(px(4.0))
                    .flex()
                    .justify_end()
                    .child(self.toasts.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{SettingsPart, resolve_part, setup_address};

    #[test]
    fn the_shown_part_waits_for_its_reason_and_falls_back_when_it_goes() {
        let visible = [SettingsPart::Look, SettingsPart::Ai, SettingsPart::About];
        assert_eq!(
            resolve_part(&visible, SettingsPart::Account, None),
            (SettingsPart::Look, None)
        );
        assert_eq!(
            resolve_part(&visible, SettingsPart::Account, Some(SettingsPart::Ai)),
            (SettingsPart::Ai, None)
        );
        assert_eq!(
            resolve_part(
                &[SettingsPart::Look, SettingsPart::About],
                SettingsPart::Ai,
                None
            ),
            (SettingsPart::Look, None)
        );
        assert_eq!(
            resolve_part(&visible, SettingsPart::Look, Some(SettingsPart::Email)),
            (SettingsPart::Look, Some(SettingsPart::Email))
        );
    }

    #[test]
    fn only_an_https_address_counts_as_one() {
        assert_eq!(
            setup_address(Some("https://code.claude.com/docs/en/setup")),
            Some("https://code.claude.com/docs/en/setup")
        );
        assert_eq!(setup_address(Some("http://example.com/setup")), None);
        assert_eq!(setup_address(Some("code.claude.com")), None);
        assert_eq!(setup_address(Some("")), None);
        assert_eq!(setup_address(None), None);
    }
}
