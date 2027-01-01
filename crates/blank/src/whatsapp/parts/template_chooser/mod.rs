//! The chooser of templates: a dialog with a search, filters and pages, the values of the
//! template that is chosen, and how it will look on a phone.

mod draw;
mod groups;
mod keys;
mod reading;
mod row;
mod sending;
mod slots;
mod source;

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use blank_core::Filter as Asked;
use blank_protocol::whatsapp::{TemplateLine, TemplateOf};
use blank_ui::{PickChoice, PickList};
use blank_whatsapp::{Refusal, Template};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, SharedString,
    Subscription, Task, Window, prelude::*,
};

use super::{
    Filter, FilterEvent, FilterRow, FindEvent, FindField, FormFieldEvent, Pages, PagesEvent,
    Pictures, ValueEvent, ValueFields,
};
use crate::whatsapp::PlaceView;

pub use sending::{Judge, SendingTo};
pub use slots::{greet, greeted_slots, template_slots, template_with, wrong_values};
pub use source::{Reading, TemplateSource};

/// What a template is chosen for.
#[derive(Clone, Default)]
pub struct ChooseFor {
    /// The name at the top of the phone, and where the pictures in it come from.
    pub business: SharedString,
    pub pictures: Option<Pictures>,
    /// What a template has to be besides active. Nothing says that others were left out.
    pub only: Vec<Asked>,
    /// The template that is chosen at first. Without one it is the first of the list.
    pub chosen: Option<TemplateOf>,
    /// It is sent to one person right away, with values. Otherwise it is only chosen.
    pub sending: Option<SendingTo>,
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
    /// The value for each of its [`template_slots`]. Empty when it was only chosen.
    pub values: BTreeMap<String, String>,
    /// The name of the number it goes out from.
    pub from: Option<String>,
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
    from: Option<Entity<PickList>>,
    rows: Vec<TemplateLine>,
    /// The templates that were sent last, and how many active ones there are.
    recent: Vec<TemplateLine>,
    active: Option<u64>,
    /// How many the search and the filters leave. `None` until the first page is there.
    total: Option<u64>,
    chosen: Option<TemplateOf>,
    /// The chosen template as a whole, or the one before it until it is read.
    open: Option<Template>,
    values: Entity<ValueFields>,
    /// The values somebody has changed. Only these say what is wrong with them.
    touched: BTreeSet<String>,
    refused: Vec<Refusal>,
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
        let values = cx.new(|_| ValueFields::one_column());
        let from = why.sending.as_ref().map(|sending| {
            let numbers = sending.numbers.iter();
            let numbers = numbers.map(|name| PickChoice::new(name.clone(), name.clone()));
            cx.new(|cx| {
                PickList::new(window, cx)
                    .with_no_none()
                    .with_choices(numbers.collect())
                    .with_chosen(sending.from.clone())
            })
        });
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
            cx.subscribe(&values, |this, _, event: &ValueEvent, cx| {
                if event.what == FormFieldEvent::Changed {
                    this.touched.insert(event.key.clone());
                    this.check(cx);
                }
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
            from,
            rows: Vec::new(),
            recent: Vec::new(),
            active: None,
            total: None,
            chosen: None,
            open: None,
            values,
            touched: BTreeSet::new(),
            refused: Vec::new(),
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

impl PlaceView for TemplateChooser {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.focus_handle(cx))
    }
}

impl Focusable for TemplateChooser {
    /// The search field holds the keys at first.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}
