//! The chooser of templates: a dialog with a search, filters and pages, the values of the
//! template that is chosen, and how it will look on a phone.

mod draw;
mod groups;
mod keys;
mod reading;
mod row;
mod slots;
mod source;

use std::rc::Rc;

use blank_core::Filter as Asked;
use blank_protocol::whatsapp::{TemplateLine, TemplateOf};
use blank_whatsapp::Template;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, Subscription, Task,
    Window, prelude::*,
};

use super::{Filter, FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent};

pub use slots::{greet, missing_values, template_slots, template_with};
pub use source::{Reading, TemplateSource};

/// What a template is chosen for.
#[derive(Clone, Default)]
pub struct ChooseFor {
    /// What a template has to be besides active. Nothing says that others were left out.
    pub only: Vec<Asked>,
    /// The template that is chosen at first. Without one it is the first of the list.
    pub chosen: Option<TemplateOf>,
}

/// What a [`TemplateChooser`] tells its owner.
#[derive(Clone)]
pub enum ChooserEvent {
    /// A template was taken. Close the chooser.
    Taken(Box<TakenTemplate>),
    /// It was closed without a template.
    Closed,
}

/// The template that was taken.
#[derive(Clone, Debug, PartialEq)]
pub struct TakenTemplate {
    pub template: Template,
}

/// The dialog "Choose a template". It reads the templates by itself.
pub struct TemplateChooser {
    source: Rc<dyn TemplateSource>,
    why: ChooseFor,
    focus: FocusHandle,
    list_focus: FocusHandle,
    find: Entity<FindField>,
    filters: Entity<FilterRow>,
    pages: Entity<Pages>,
    rows: Vec<TemplateLine>,
    /// The templates that were sent last, and how many active ones there are.
    recent: Vec<TemplateLine>,
    active: Option<u64>,
    /// How many the search and the filters leave. `None` until the first page is there.
    total: Option<u64>,
    chosen: Option<TemplateOf>,
    /// The chosen template as a whole, or the one before it until it is read.
    open: Option<Template>,
    /// The next page was reached with the keys: whether its first row is chosen, or its last.
    toward: Option<bool>,
    scroll: ScrollHandle,
    list_read: Option<Task<()>>,
    template_read: Option<Task<()>>,
    values_read: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl TemplateChooser {
    pub fn new(
        why: ChooseFor,
        source: impl TemplateSource + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let find = cx.new(|cx| FindField::new("Search name or message", window, cx).width(292.0));
        let filters = cx.new(|cx| FilterRow::new(filters_offered(), cx));
        let pages = cx.new(|_| Pages::narrow());
        let heard = vec![
            cx.subscribe_in(&find, window, |this, _, event, window, cx| match event {
                FindEvent::Changed => this.search(window, cx),
                FindEvent::Key(key) => this.key(*key, window, cx),
            }),
            cx.subscribe_in(&filters, window, |this, _, event, window, cx| match event {
                FilterEvent::Opened(key) => this.read_values(key, cx),
                FilterEvent::Changed => this.search(window, cx),
            }),
            cx.subscribe_in(&pages, window, |this, _, _: &PagesEvent, window, cx| {
                this.read_page(window, cx);
            }),
        ];
        let mut this = Self {
            source: Rc::new(source),
            why,
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            find,
            filters,
            pages,
            rows: Vec::new(),
            recent: Vec::new(),
            active: None,
            total: None,
            chosen: None,
            open: None,
            toward: None,
            scroll: ScrollHandle::new(),
            list_read: None,
            template_read: None,
            values_read: None,
            _heard: heard,
        };
        if let Some(chosen) = this.why.chosen.clone() {
            this.choose(chosen, window, cx);
        }
        this.read_again(window, cx);
        this
    }
}

fn filters_offered() -> Vec<Filter> {
    vec![
        Filter::values("category", "Category"),
        Filter::values("kind", "Type"),
        Filter::values("language", "Language"),
        Filter::days("edited_at", "Last edited"),
    ]
}

impl EventEmitter<ChooserEvent> for TemplateChooser {}

impl Focusable for TemplateChooser {
    /// The search field holds the keys at first.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}
