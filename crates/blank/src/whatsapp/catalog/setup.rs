//! Where the products come from and where orders go.

use blank_protocol::{
    Nothing, call,
    whatsapp::{BusinessDetails, CatalogSetup as Setup, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::whatsapp::{Page, Phone};
use blank_whatsapp::{Product, Refusal, SetCatalog, rules::selling::check_columns};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, IntoElement, Render,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    choice::Chose,
    picture::{pictures_here, product_files},
    read_products::{is_sold_out, read_first, shown},
    setup_fields::{COLUMNS, NEEDED, SetupFields},
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    chats::Files,
    links::{
        form::{Form, Progress},
        one::read_shown_name,
    },
    parts::{FormCell, FormFieldEvent, Switched, ask, form_page, form_section, phone, phone_side},
};

/// The row of the business details, by the name its mistake goes by.
const DETAILS: &str = "business_details";

/// How many products the phone shows, and how large their pictures are in it.
const ON_PHONE: u64 = 12;
const PICTURE: f32 = 60.0;

/// The form of the catalog.
pub struct CatalogSetup {
    frame: Frame,
    /// How the catalog is set up, once that is read.
    setup: Option<Option<Setup>>,
    /// What the business says about itself, once that is read.
    details: Option<Option<BusinessDetails>>,
    progress: Progress,
    /// Made when the window first draws how the catalog is set up.
    fields: Option<(SetupFields, Vec<Subscription>)>,
    to_details: FocusHandle,
    /// What the phone shows.
    products: Vec<Product>,
    sold_out: Vec<String>,
    files: Entity<Files>,
    business: String,
    _reading: [Option<Task<()>>; 3],
    reading_details: Option<Task<()>>,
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
        let products = read_first(&frame, ON_PHONE, cx, |this: &mut Self, products, cx| {
            let gone = products.rows.iter().filter(|it| is_sold_out(it));
            this.sold_out = gone.map(|it| it.code.clone()).collect();
            this.products = products.rows.iter().map(shown).collect();
            cx.notify();
        });
        let name = read_shown_name(&frame, None, cx, |this: &mut Self, name, cx| {
            this.business = name;
            cx.notify();
        });
        let files = product_files(&frame, PICTURE, PICTURE, cx);
        cx.observe(&files, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            frame,
            setup: None,
            details: None,
            progress: Progress::default(),
            fields: None,
            to_details: cx.focus_handle(),
            products: Vec::new(),
            sold_out: Vec::new(),
            files,
            business: String::new(),
            _reading: [setup, products, name],
            reading_details: None,
            reading_columns: None,
        };
        this.read_details(cx);
        this
    }

    fn read_details(&mut self, cx: &mut Context<Self>) {
        let came = |this: &mut Self, details, cx: &mut Context<Self>| {
            this.details = Some(details);
            this.check(cx);
        };
        let asked = ask::<call::WhatsAppBusinessDetails, _>(&self.frame, Nothing {}, cx, came);
        self.reading_details = asked;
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

    /// Whether the law asks the business to say more about itself before it sells.
    fn needs_details(&self, cx: &App) -> bool {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        let mut numbers = standing.iter().flat_map(|standing| &standing.numbers);
        self.details == Some(None) && numbers.any(|number| number.phone.starts_with("+91"))
    }

    /// The row that leads to what the business says about itself.
    fn details_row(&self, cx: &App) -> Div {
        let details = self.details.as_ref();
        let named = details.and_then(|details| details.as_ref());
        let words = match details {
            Some(None) => "Fill in",
            _ => "Edit",
        };
        let legal_name = named.map(|details| {
            let name = div().truncate().child(details.legal_name.clone());
            name.text_color(cx.theme().colors.soft)
        });
        let title = div().font_weight(FontWeight::MEDIUM);
        let row = div()
            .track_focus(&self.to_details)
            .flex()
            .items_center()
            .min_h(px(30.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height(px(20.0))
                    .child(title.child("Business details"))
                    .children(legal_name),
            )
            .child(
                self.frame
                    .opens("business-details", words, Place::BusinessDetails)
                    .plain(),
            );
        let cell = FormCell::new("").columns(4);
        let cell = cell.mistakes(self.progress.mistakes.at(DETAILS));
        form_section(false, cx).child(cell.child(row))
    }

    /// The catalog as people see it.
    fn phone(&self, fields: &SetupFields, cx: &App) -> Phone {
        let pictures = pictures_here(&self.files, &self.products, cx);
        phone("catalog-phone", self.business.clone())
            .catalog(self.products.clone())
            .pictures(move |file| {
                let found = pictures.iter().find(|(other, _)| other == file);
                found.map(|(_, picture)| picture.clone())
            })
            .page(Page::Catalog {
                cart: fields.has_cart(cx),
                sold_out: self.sold_out.clone(),
            })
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
        let mut wrong = Vec::new();
        if !fields.is_at_meta(cx) {
            wrong = check_columns(&fields.filled(cx).columns);
        }
        if self.needs_details(cx) {
            let why = "Fill these in first. Indian law requires them if you sell online.";
            wrong.push(Refusal::empty(DETAILS, why));
        }
        wrong
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        if name == DETAILS {
            return Some(self.to_details.clone());
        }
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

    fn not_saved(&mut self, refused: &[Refusal], cx: &mut Context<Self>) {
        // All that is missing is what the business says about itself.
        let mut at = refused.iter().map(|one| one.at.as_deref());
        if at.all(|at| at == Some(DETAILS)) {
            self.frame.open(Place::BusinessDetails, cx);
        }
    }
}

impl PlaceView for CatalogSetup {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let off = self.fields.is_none();
        self.save_button("Save", off, cx)
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Catalog) {
            self.read_details(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let fields = self.fields.as_ref();
        fields.is_some_and(|(fields, _)| fields.close(cx))
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.progress.is_saving().then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.progress.why()
    }

    fn has_words(&self) -> bool {
        true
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
            .child(fields.numbers(cx))
            .child(self.details_row(cx));
        row.child(form)
            .child(phone_side(self.phone(fields, cx), cx))
    }
}
