//! The sidebar of a window: what stands in it, and what a press there does.

use blank_core::Place;
use blank_ui::{
    Sidebar, SidebarContent, SidebarEvent, SidebarGroup, SidebarNote, SidebarRow, icons,
    motion::{OPEN, QUICK, Side},
};
use gpui::{AnyElement, App, Context, Entity, SharedString, Subscription, prelude::*};

use super::{BlankWindow, grouped};
use crate::{cloud::CloudNotice, plan::CloudPlan, settings::SettingsPart, update::UpdatePhase};

const TODAY: &str = "today";
const SCHEDULED: &str = "scheduled";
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
    _events: Subscription,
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
            _events: events,
        }
    }
}

impl BlankWindow {
    fn sidebar_event(&mut self, event: &SidebarEvent, cx: &mut Context<Self>) {
        match event {
            SidebarEvent::Opened(key) => match key.as_ref() {
                EMAIL => self.open_mail(cx),
                WHATSAPP => self.open_whatsapp(cx),
                SETTINGS => self.open_settings(cx),
                key => {
                    if let Some(place) = place_of(key) {
                        self.go_to_row(place, cx);
                    }
                }
            },
            SidebarEvent::NotePressed => self.notice_pressed(cx),
            SidebarEvent::Hidden | SidebarEvent::Shown | SidebarEvent::Folded(_) => {}
        }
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
        let pages = self.workspace.pages.iter();
        let lists = self.workspace.lists.iter();
        [Place::Today, Place::Scheduled]
            .into_iter()
            .chain(pages.map(|page| Place::Page(page.id.clone())))
            .chain(lists.map(|list| Place::List(list.id.clone())))
            .collect()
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
        let places = if self.preview {
            vec![today]
        } else {
            let store = self.store.as_ref().map(|store| store.read(cx));
            let mail = store.map_or(0, |store| store.mail_unread());
            let chats = store.map_or(0, |store| store.whatsapp_counts().not_answered);
            let email = SidebarRow::new(EMAIL, "Email").icon(icons::MAIL);
            let whatsapp = SidebarRow::new(WHATSAPP, "WhatsApp").icon(icons::MESSAGE_CIRCLE);
            vec![
                waiting(today, waits),
                SidebarRow::new(SCHEDULED, "Scheduled").icon(icons::CLOCK),
                waiting(email, mail),
                waiting(whatsapp, chats),
            ]
        };
        let rows = self.sidebar_places();
        let rows: Vec<SidebarRow> = rows
            .iter()
            .filter_map(|row| self.sidebar_row(row))
            .collect();
        let settings = SidebarRow::new(SETTINGS, "Settings").icon(icons::SETTINGS);
        SidebarContent {
            places,
            groups: vec![SidebarGroup { name: None, rows }],
            note: self.notice(cx).map(|notice| notice.note()),
            last: (!self.preview).then_some(settings),
            open: Some(self.lit_row(cx)),
            ..SidebarContent::default()
        }
    }

    /// The sidebar with what there is to show now.
    pub(super) fn draw_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let content = self.sidebar_content(cx);
        let view = self.sidebar.view.clone();
        view.update(cx, |view, cx| view.show(content, cx));
        view.into_any_element()
    }
}
