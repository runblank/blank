//! Where the products come from and where orders go.

use blank_protocol::{Nothing, call, whatsapp::CatalogSetup as Setup};
use blank_whatsapp::{Refusal, SetCatalog, rules::selling::check_columns};
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, Render, Subscription, Task, Window, div,
    prelude::*,
};

use super::{
    choice::Chose,
    setup_fields::{COLUMNS, NEEDED, SetupFields},
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    links::form::{Form, Progress},
    parts::{FormFieldEvent, Switched, ask, form_page},
};

/// The form of the catalog.
pub struct CatalogSetup {
    frame: Frame,
    /// How the catalog is set up, once that is read.
    setup: Option<Option<Setup>>,
    progress: Progress,
    /// Made when the window first draws how the catalog is set up.
    fields: Option<(SetupFields, Vec<Subscription>)>,
    _reading: Option<Task<()>>,
    reading_columns: Option<Task<()>>,
}

impl CatalogSetup {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let setup = ask::<call::WhatsAppCatalogSetup, _>(
            &frame,
            Nothing {},
            cx,
            |this: &mut Self, setup, cx| {
                this.setup = Some(setup);
                cx.notify();
            },
        );
        Self {
            frame,
            setup: None,
            progress: Progress::default(),
            fields: None,
            _reading: setup,
            reading_columns: None,
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.frame.store().map(|store| store.read(cx));
        let (Some(setup), Some(store)) = (&self.setup, store) else {
            return;
        };
        let Some(standing) = store.whatsapp() else {
            return;
        };
        let numbers = standing.numbers.iter().map(|number| number.name.clone());
        let (numbers, lists) = (numbers.collect::<Vec<_>>(), store.lists().to_vec());
        let is_new = setup.is_none();
        let fields = SetupFields::new(setup.as_ref(), &lists, &numbers, window, cx);
        let mut heard = vec![cx.subscribe(&fields.list, |this, _, _: &Chose, cx| {
            this.turn_to_list(true, cx);
        })];
        for ((name, _), field) in COLUMNS.into_iter().zip(&fields.columns) {
            heard.push(cx.subscribe(field, move |this, _, _: &Chose, cx| {
                this.touched(name, true, FormFieldEvent::Changed, cx);
                this.touched(name, true, FormFieldEvent::Left, cx);
            }));
        }
        for number in &fields.numbers {
            for switch in [&number.shows, &number.cart] {
                heard.push(cx.subscribe(switch, |_, _, _: &Switched, cx| cx.notify()));
            }
        }
        self.fields = Some((fields, heard));
        self.turn_to_list(is_new, cx);
    }

    /// Reads the columns of the chosen list. With `find` the fields take those that are called
    /// like them.
    fn turn_to_list(&mut self, find: bool, cx: &mut Context<Self>) {
        let (Some((fields, _)), Some(store)) = (&self.fields, self.frame.store()) else {
            return;
        };
        let (store, list) = (store.read(cx), fields.list.read(cx).chosen().to_string());
        let lists = store.lists().to_vec();
        let asked = match list.is_empty() {
            true => None,
            false => store.list_page(&list, None, 1, 0, cx),
        };
        fields.offer_lists(&lists, cx);
        self.reading_columns = asked.map(|asked| {
            cx.spawn(async move |this, cx| {
                let Ok(page) = asked.await else { return };
                let columns = page.columns.into_iter().map(|column| column.name);
                let columns: Vec<String> = columns.collect();
                this.update(cx, |this, cx| this.offer_columns(&columns, find, cx))
                    .ok();
            })
        });
        self.check(cx);
    }

    fn offer_columns(&mut self, columns: &[String], find: bool, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.offer_columns(columns, find, cx);
        }
        // What the list doesn't have is said at once.
        for (name, _) in &COLUMNS[..NEEDED] {
            self.progress.mistakes.reached(name);
        }
        self.check(cx);
    }
}

impl Form for CatalogSetup {
    type Saves = SetCatalog;

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn progress(&mut self) -> &mut Progress {
        &mut self.progress
    }

    fn made(&self) -> &Progress {
        &self.progress
    }

    fn wrong(&self, cx: &App) -> Vec<Refusal> {
        let Some((fields, _)) = &self.fields else {
            return Vec::new();
        };
        if fields.is_at_meta(cx) {
            return Vec::new();
        }
        check_columns(&fields.filled(cx).columns)
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SetCatalog {
        let fields = self.fields.as_ref();
        fields.map_or_else(SetCatalog::default, |(fields, _)| fields.filled(cx))
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.frame.open(Place::Catalog, cx);
    }
}

impl PlaceView for CatalogSetup {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let off = self.fields.is_none();
        self.save_button("Save", off, cx)
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let fields = self.fields.as_ref();
        fields.is_some_and(|(fields, _)| fields.close(cx))
    }
}

impl Render for CatalogSetup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let Some((fields, _)) = &self.fields else {
            return row;
        };
        let columns = (!fields.is_at_meta(cx)).then(|| fields.columns(&self.progress.mistakes, cx));
        let form = form_page()
            .child(fields.lists(cx))
            .children(columns)
            .child(fields.numbers(cx));
        row.child(form)
    }
}
