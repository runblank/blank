//! The sidebar of a window: what stands in it, and what a press there does.

use blank_core::{Place, sidebar_groups};
use blank_protocol::MoveInSidebar;
use blank_theme::ActiveTheme;
use blank_ui::{
    Sidebar, SidebarContent, SidebarEvent, SidebarGroup, SidebarNote, SidebarRow, ToastTone, icons,
    motion::{Fade, OPEN, QUICK, Side},
    sizes::{SIDEBAR_IN_PANE_WIDTH, SIDEBAR_WIDTH, TOP_BAR_HEIGHT},
};
use gpui::{
    AnyElement, App, BoxShadow, Context, Entity, SharedString, Subscription, Task, Window, div,
    prelude::*, px,
};

use self::kept::Kept;
use super::{BlankWindow, grouped};
use crate::{cloud::CloudNotice, plan::CloudPlan, settings::SettingsPart, update::UpdatePhase};

const TODAY: &str = "today";
const SCHEDULED: &str = "scheduled";
mod kept;

/// Under this width of the window the sidebar is hidden by itself.
const SMALL_WINDOW: f32 = 800.0;

/// What the sidebar names the row of Email.
pub const EMAIL: &str = "email";
const WHATSAPP: &str = "whatsapp";
const SETTINGS: &str = "settings";
const PAGE: &str = "page:";
const LIST: &str = "list:";

/// What the sidebar names the row of a place.
pub fn row_key(place: &Place) -> SharedString {
    match place {
        Place::Today => TODAY.into(),
        Place::Scheduled => SCHEDULED.into(),
        Place::Page(id) => format!("{PAGE}{id}").into(),
        Place::List(id) => format!("{LIST}{id}").into(),
    }
}

/// The place whose row has this key.
fn place_of(key: &str) -> Option<Place> {
    if let Some(id) = key.strip_prefix(PAGE) {
        return Some(Place::Page(id.to_string()));
    }
    if let Some(id) = key.strip_prefix(LIST) {
        return Some(Place::List(id.to_string()));
    }
    match key {
        TODAY => Some(Place::Today),
        SCHEDULED => Some(Place::Scheduled),
        _ => None,
    }
}

/// What the window has to say, and what a press on it does.
#[derive(Clone, Debug, PartialEq)]
enum Notice {
    Reconnecting,
    NoConnection,
    Plan(CloudPlan),
    ConnectAi,
    Update { version: String, restarting: bool },
}

impl Notice {
    fn note(&self) -> SidebarNote {
        match self {
            Self::Reconnecting => SidebarNote::new("Reconnecting…"),
            Self::NoConnection => {
                SidebarNote::new("No connection. Blank keeps trying.").button("Try now")
            }
            Self::Plan(CloudPlan::NotMoved) => {
                SidebarNote::new("Your business isn't on Cloud yet.").button("Move now")
            }
            Self::Plan(CloudPlan::Moved) => {
                SidebarNote::new("Your business is on Cloud.").button("Open")
            }
            Self::ConnectAi => SidebarNote::new("Connect your AI").pressed(),
            Self::Update {
                version,
                restarting,
            } => SidebarNote::new(format!("Blank {version} is ready."))
                .button("Restart")
                .off(*restarting),
        }
    }
}

/// The sidebar as one window has it.
pub(super) struct WindowSidebar {
    pub(super) view: Entity<Sidebar>,
    /// How it was left, and by whom.
    kept: Kept,
    whose: Option<String>,
    /// Writes that down.
    writing: Option<Task<()>>,
    /// Whether the window is too small for it. It opens over the place then.
    small: bool,
    over: bool,
    /// Whether rows go that may have the keyboard.
    goes: bool,
    /// How far it stands beside the place, and how far it is over it, from 0 to 1.
    shares: [Fade; 2],
    _events: Subscription,
}

/// The sidebar as it is drawn: beside the place, as the strip over the place, or over all.
#[derive(Default)]
pub(super) struct SidebarParts {
    pub(super) beside: Option<AnyElement>,
    pub(super) strip: Option<AnyElement>,
    pub(super) over: Option<AnyElement>,
}

impl WindowSidebar {
    pub(super) fn new(preview: bool, cx: &mut Context<BlankWindow>) -> Self {
        let view = cx.new(|_| match preview {
            true => Sidebar::in_pane(),
            false => Sidebar::default(),
        });
        let events = cx.subscribe(&view, |this, _, event: &SidebarEvent, cx| {
            this.sidebar_event(event, cx);
        });
        Self {
            view,
            kept: Kept::default(),
            whose: None,
            writing: None,
            small: false,
            over: false,
            goes: false,
            shares: [Fade::new(1.0), Fade::new(0.0)].map(|share| share.duration(OPEN)),
            _events: events,
        }
    }
}

impl BlankWindow {
    fn sidebar_event(&mut self, event: &SidebarEvent, cx: &mut Context<Self>) {
        match event {
            SidebarEvent::Opened(key) => {
                self.dismiss_sidebar(cx);
                match key.as_ref() {
                    EMAIL => self.open_mail(cx),
                    WHATSAPP => self.open_whatsapp(cx),
                    SETTINGS => self.open_settings(cx),
                    key => {
                        if let Some(place) = place_of(key) {
                            self.go_to_row(place, cx);
                        }
                    }
                }
            }
            SidebarEvent::NotePressed => {
                self.dismiss_sidebar(cx);
                self.notice_pressed(cx);
            }
            SidebarEvent::Hidden | SidebarEvent::Shown => {
                let shown = *event == SidebarEvent::Shown;
                self.sidebar.goes = true;
                if self.sidebar.small {
                    self.sidebar.over = shown;
                } else {
                    self.sidebar.kept.hidden = !shown;
                    self.keep_sidebar(cx);
                }
            }
            SidebarEvent::Moved {
                what,
                group,
                before,
            } => self.move_row(what, group.as_ref(), before.as_ref(), cx),
            SidebarEvent::Folded(folded) => {
                self.sidebar.kept.folded = folded.clone();
                self.keep_sidebar(cx);
            }
        }
        cx.notify();
    }

    /// Lets the sidebar stand as this person left it in this workspace.
    pub(super) fn follow_sidebar(&mut self, cx: &mut Context<Self>) {
        let whose = self.store.as_ref().map(|store| store.read(cx).whose());
        if self.preview || whose == self.sidebar.whose {
            return;
        }
        let kept = whose.as_deref().map(Kept::read).unwrap_or_default();
        let folded = kept.folded.clone();
        self.sidebar
            .view
            .update(cx, |view, cx| view.set_folded(folded, cx));
        self.sidebar.kept = kept;
        self.sidebar.whose = whose;
        self.sidebar_snap = true;
    }

    fn keep_sidebar(&mut self, cx: &mut Context<Self>) {
        let Some(whose) = self.sidebar.whose.clone() else {
            return;
        };
        let kept = self.sidebar.kept.clone();
        let before = self.sidebar.writing.take();
        self.sidebar.writing = Some(cx.background_spawn(async move {
            if let Some(before) = before {
                before.await;
            }
            kept.write(whose);
        }));
    }

    /// Closes the sidebar that lies over the place. Returns whether it did.
    pub(super) fn dismiss_sidebar(&mut self, cx: &mut Context<Self>) -> bool {
        let was_over = std::mem::take(&mut self.sidebar.over);
        if was_over {
            self.sidebar.goes = true;
            cx.notify();
        }
        was_over
    }

    /// The one thing the window has to say: the most important, when there are several.
    fn notice(&self, cx: &App) -> Option<Notice> {
        if self.preview || self.settings.is_open() || self.file.is_some() {
            return None;
        }
        if let Some(notice) = self.cloud_notice(cx) {
            return Some(match notice {
                CloudNotice::Reconnecting => Notice::Reconnecting,
                CloudNotice::NoConnection => Notice::NoConnection,
            });
        }
        if let Some(plan) = self.cloud_plan(cx) {
            return Some(Notice::Plan(plan));
        }
        if self.notice_needed(cx) {
            return Some(Notice::ConnectAi);
        }
        let update = self.update_status(cx);
        let UpdatePhase::Ready { version } = update.phase else {
            return None;
        };
        Some(Notice::Update {
            version: version.to_string(),
            restarting: update.restarting,
        })
    }

    fn notice_pressed(&mut self, cx: &mut Context<Self>) {
        let Some(notice) = self.notice(cx) else {
            return;
        };
        match notice {
            Notice::Reconnecting => {}
            Notice::ConnectAi => self.open_settings_on(Some(SettingsPart::Ai), cx),
            Notice::Update { .. } => self.restart_into_update(cx),
            Notice::NoConnection => {
                if let Some(store) = &self.store {
                    store.update(cx, |store, _| store.try_line_now());
                }
            }
            Notice::Plan(plan) => {
                if let Some(store) = &self.store {
                    store.update(cx, |store, cx| match plan {
                        CloudPlan::NotMoved => store.start_move(cx),
                        CloudPlan::Moved => store.open_paid_cloud(cx),
                    });
                }
            }
        }
    }

    /// Opens a place pressed in the sidebar. Its screen comes from the side its row is on.
    fn go_to_row(&mut self, place: Place, cx: &mut Context<Self>) {
        let rows = self.sidebar_places();
        let at = |place: &Place| rows.iter().position(|row| row == place);
        let (from, to) = (at(&self.current_place()), at(&place));
        if to > from {
            self.screen_from(Side::Below, 8.0, OPEN);
        } else if to < from {
            self.screen_from(Side::Above, 8.0, OPEN);
        } else {
            self.screen_fade(QUICK);
        }
        self.go_to_place(place, cx);
    }

    /// The places in the order of their rows.
    fn sidebar_places(&self) -> Vec<Place> {
        let groups = sidebar_groups(&self.workspace.lists, &self.workspace.pages);
        [Place::Today, Place::Scheduled]
            .into_iter()
            .chain(groups.into_iter().flat_map(|group| group.places))
            .collect()
    }

    /// Moves a list or page that was dragged to another place in the sidebar.
    fn move_row(
        &mut self,
        what: &SharedString,
        group: Option<&SharedString>,
        before: Option<&SharedString>,
        cx: &mut Context<Self>,
    ) {
        let (Some(store), Some(what)) = (self.store.clone(), place_of(what)) else {
            return;
        };
        let asked = MoveInSidebar {
            what,
            group: group.map(SharedString::to_string),
            before: before.and_then(|before| place_of(before)),
        };
        let Some(answer) = store.update(cx, |store, cx| store.move_in_sidebar(asked, cx)) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Some(words) = answer.await {
                this.update(cx, |this, cx| {
                    this.show_toast(words, ToastTone::Bad, None, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// The row of a list or page, or nothing for a place that is not in the workspace.
    fn sidebar_row(&self, place: &Place) -> Option<SidebarRow> {
        let key = row_key(place);
        match place {
            Place::Page(id) => {
                let page = self.workspace.pages.iter().find(|page| &page.id == id)?;
                Some(SidebarRow::new(key, page.name.clone()))
            }
            Place::List(id) => {
                let list = self.workspace.lists.iter().find(|list| &list.id == id)?;
                let row = SidebarRow::new(key, list.name.clone());
                // A workspace that is only shown has no numbers of its own yet.
                Some(match list.count.filter(|_| !self.preview) {
                    Some(count) => row.count(grouped(count)),
                    None => row,
                })
            }
            Place::Today | Place::Scheduled => None,
        }
    }

    /// The row that is lit. Email, WhatsApp and Settings cover the place under them.
    fn lit_row(&self, cx: &App) -> SharedString {
        let (whatsapp, settings) = self.marks_at_the_end(cx);
        if settings {
            SETTINGS.into()
        } else if whatsapp {
            WHATSAPP.into()
        } else if self.mail.is_open() {
            EMAIL.into()
        } else {
            row_key(&self.current_place())
        }
    }

    fn sidebar_content(&self, cx: &App) -> SidebarContent {
        let waiting = |row: SidebarRow, count: u64| match count {
            0 => row,
            count => row.waiting(grouped(count)),
        };
        let today = SidebarRow::new(TODAY, "Today").icon(icons::SUN);
        let waits = u64::try_from(self.today.read(cx).waiting()).unwrap_or(u64::MAX);
        let store = self.store.as_ref().map(|store| store.read(cx));
        let places = if self.preview {
            vec![today]
        } else {
            let mail = store.map_or(0, |store| store.mail_unread());
            let chats = store.map_or(0, |store| store.whatsapp_counts().not_answered);
            let email = SidebarRow::new(EMAIL, "Email").icon(icons::MAIL);
            let whatsapp = SidebarRow::new(WHATSAPP, "WhatsApp").icon(icons::MESSAGE_CIRCLE);
            let scheduled = SidebarRow::new(SCHEDULED, "Scheduled").icon(icons::CLOCK);
            let scheduled = match store.map_or(0, |store| store.scheduled_count()) {
                0 => scheduled,
                count => scheduled.count(grouped(count)),
            };
            vec![
                waiting(today, waits),
                scheduled,
                waiting(email, mail),
                waiting(whatsapp, chats),
            ]
        };
        let groups = sidebar_groups(&self.workspace.lists, &self.workspace.pages);
        let groups = groups.into_iter().map(|group| SidebarGroup {
            name: group.name.map(SharedString::from),
            rows: group
                .places
                .iter()
                .filter_map(|place| self.sidebar_row(place))
                .collect(),
        });
        let settings = SidebarRow::new(SETTINGS, "Settings").icon(icons::SETTINGS);
        SidebarContent {
            places,
            groups: groups.collect(),
            movable: !self.preview && store.is_some_and(|store| store.may_arrange()),
            note: self.notice(cx).map(|notice| notice.note()),
            last: (!self.preview).then_some(settings),
            open: Some(self.lit_row(cx)),
            ..SidebarContent::default()
        }
    }

    /// The name of what is open, for the strip.
    fn lit_name(&self, cx: &App) -> SharedString {
        match self.lit_row(cx).as_ref() {
            EMAIL => "Email".into(),
            WHATSAPP => "WhatsApp".into(),
            SETTINGS => "Settings".into(),
            _ => self.place_title().into(),
        }
    }

    /// The sidebar with what there is to show now. It also finds out how wide the place is.
    pub(super) fn draw_sidebar(
        &mut self,
        still: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SidebarParts {
        let content = self.sidebar_content(cx);
        let view = self.sidebar.view.clone();
        view.update(cx, |view, cx| view.show(content, cx));
        let width = self.room.width(window);
        if self.preview {
            self.place_width = width - SIDEBAR_IN_PANE_WIDTH;
            return SidebarParts {
                beside: Some(view.into_any_element()),
                ..SidebarParts::default()
            };
        }
        // The tour speaks of rows, so they have to be there.
        let tour = self.tour.as_ref();
        let needed = tour.is_some_and(|tour| tour.read(cx).speaks_of_a_row());
        let sidebar = &mut self.sidebar;
        sidebar.small = width < SMALL_WINDOW;
        sidebar.over &= sidebar.small;
        let beside = !sidebar.small && (needed || !sidebar.kept.hidden);
        let over = sidebar.small && (needed || sidebar.over);
        self.place_width = if beside { width - SIDEBAR_WIDTH } else { width };

        let now = cx.background_executor().now();
        let still = still || cx.reduce_motion();
        let small = sidebar.small;
        let mut moving = false;
        let mut share = |which: usize, wanted: bool, still: bool| {
            let share = &mut sidebar.shares[which];
            moving |= share.set(if wanted { 1.0 } else { 0.0 }, now, still);
            share.value(now)
        };
        let beside = share(0, beside, still);
        let over = share(1, over, still || !small);
        if moving {
            window.request_animation_frame();
        } else if std::mem::take(&mut sidebar.goes) {
            // The keyboard doesn't go with a row: the window gets it, or the sidebar over it.
            cx.on_next_frame(window, |this, window, cx| {
                if this.focus_handle.contains_focused(window, cx) {
                    return;
                }
                if this.sidebar.over {
                    window.blur(cx);
                    window.focus_next(cx);
                } else {
                    this.focus_handle.focus(window, cx);
                }
            });
        }
        let strip = (beside < 1.0).then(|| {
            let name = self.lit_name(cx);
            let strip = view.update(cx, |view, cx| view.strip(name, over > 0.0, cx));
            let high = px(TOP_BAR_HEIGHT * (1.0 - beside));
            let strip = div().absolute().bottom_0().left_0().right_0().child(strip);
            let room = div().relative().flex_none().h(high).overflow_hidden();
            room.child(strip).into_any_element()
        });
        let beside = (beside > 0.0 && over <= 0.0).then(|| {
            let sidebar = div().absolute().top_0().bottom_0().right_0();
            let room = div().relative().flex_none().h_full().overflow_hidden();
            let room = room.w(px(SIDEBAR_WIDTH * beside));
            room.child(sidebar.child(view.clone())).into_any_element()
        });
        let over = (over > 0.0).then(|| self.sidebar_over(over, cx));
        SidebarParts {
            beside,
            strip,
            over,
        }
    }

    /// The sidebar over the place of a small window, as far as it is open.
    fn sidebar_over(&self, share: f32, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let veil = div().absolute().size_full().bg(colors.veil).opacity(share);
        let sidebar = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(SIDEBAR_WIDTH * (share - 1.0)))
            .occlude()
            .shadow(vec![
                BoxShadow::new(px(0.0), px(0.0), colors.shade).blur_radius(px(26.0)),
            ])
            .child(self.sidebar.view.clone());
        div()
            .id("sidebar-over")
            // The keyboard comes here before it goes to the place under it.
            .tab_group()
            .tab_index(-1)
            .tab_stop(false)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.dismiss_sidebar(cx);
            }))
            .child(veil)
            .child(sidebar)
            .into_any_element()
    }
}
