//! Making and changing a template.

mod about;
mod apps;
pub mod asking;
pub mod beside;
mod booking;
mod button_kinds;
mod button_row;
mod buttons;
pub mod by_meta;
mod carousel;
pub mod choice_box;
pub mod draft;
pub mod fields;
mod kind_words;
pub mod library;
mod limited_offer;
mod login;
mod merge;
mod message;
pub mod ready;
mod sample_files;
mod selling;
mod special;
pub mod submit;
pub mod to_fix;
pub mod use_ready;
mod words;

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
};

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use blank_theme::ActiveTheme;
use blank_ui::{Button, Segmented};
use blank_whatsapp::{
    Category, Fix, Header, Refusal, Template,
    rules::template::{Known, check, fix, keeps, settle},
};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Pixels, Point, Render, ScrollHandle,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use self::{
    beside::Beside,
    draft::Draft,
    fields::{Field, Pick},
    to_fix::to_fix,
};
use crate::whatsapp::{
    Frame, PlaceView, TemplateStart,
    chats::files::Files,
    flows::behind_button::FlowBehindButton,
    frame::first_why,
    parts::{Menu, Mistakes, Notice, ValueFields, form_page, template_phone},
    write::upload::Uploads,
};

/// The width of the band with the phone.
const PHONE_BAND: f32 = 334.0;

/// What stands for the code in the sample of a login code.
const SAMPLE_CODE: &str = "123456";

const NOT_KEPT: &str = "Blank couldn't keep this draft. Trying again.";

/// The form of a template.
///
/// Every change goes into `template` first. What the fields, the mistakes and the phone show
/// follows from it.
pub struct TemplateForm {
    frame: Frame,
    start: TemplateStart,
    template: Template,
    draft: Draft,
    /// What it is again when the changes are thrown away: what Meta has, or the draft that the
    /// form was opened with to change it.
    opened: Option<Template>,
    /// Meta has approved the template, so its category stays.
    active: bool,
    /// The text at the top, for when somebody chooses a text there again.
    header_text: String,
    /// The footer that comes back once no button brings its own.
    own_footer: Option<String>,
    beside: Beside,
    mistakes: Mistakes,
    /// What stood in the way of submitting it, when that belongs to no field.
    refused: Vec<Refusal>,
    submitting: Option<Task<()>>,
    /// It is submitted as soon as its files are in the workspace.
    submit_due: bool,
    /// The first field that has to be put right is brought into sight with the next picture.
    first_wanted: bool,
    /// The person is choosing a file.
    choosing: Option<Task<()>>,
    /// Where the files lie on this computer that the workspace doesn't have yet.
    on_its_way: BTreeSet<String>,
    uploads: Option<(Entity<Uploads>, Subscription)>,
    /// The pictures of the files the workspace has.
    files: Entity<Files>,
    /// The flow its button opens.
    flow: Entity<FlowBehindButton>,
    /// The fields drawn so far, by what the rules call them.
    fields: HashMap<String, (Field, Subscription)>,
    picks: HashMap<String, Pick>,
    menus: HashMap<String, (Entity<Menu>, Subscription)>,
    category: Option<(Entity<Segmented>, Subscription)>,
    samples: Option<(Entity<ValueFields>, Subscription)>,
    /// The card of a carousel whose fields are shown.
    card: usize,
    changes_open: bool,
    /// Where the press was that closed the list of changes.
    changes_closed: Option<Point<Pixels>>,
    /// Hears which highest price somebody chose.
    price_chosen: Option<Subscription>,
    scroll: ScrollHandle,
    /// How far down in the window the fields stand, by what the rules call them.
    places: Rc<RefCell<HashMap<String, Pixels>>>,
    _heard: [Subscription; 3],
}

impl TemplateForm {
    pub fn new(start: TemplateStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let template = Template {
            language: "English".to_string(),
            ..Template::default()
        };
        let store = frame.store().cloned();
        let files = cx.new(|_| Files::new(store));
        let drawn = cx.observe(&files, |_, _, cx| cx.notify());
        let flow = cx.new(|cx| FlowBehindButton::new(frame.clone(), cx));
        let played = cx.observe(&flow, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            start: start.clone(),
            draft: Draft::new(template.clone()),
            template,
            opened: None,
            active: false,
            header_text: String::new(),
            own_footer: None,
            beside: Beside::default(),
            mistakes: Mistakes::default(),
            refused: Vec::new(),
            submitting: None,
            submit_due: false,
            first_wanted: false,
            choosing: None,
            on_its_way: BTreeSet::new(),
            uploads: None,
            files,
            flow,
            fields: HashMap::new(),
            picks: HashMap::new(),
            menus: HashMap::new(),
            category: None,
            samples: None,
            card: 0,
            changes_open: false,
            changes_closed: None,
            price_chosen: None,
            scroll: ScrollHandle::new(),
            places: Rc::default(),
            _heard: [drawn, played, cx.on_release(Self::left)],
        };
        this.check();
        this.read_business(cx);
        this.read_offers(cx);
        this.read_flows(cx);
        this.begin(&start, cx);
        this
    }

    /// Somebody changed the template: looks again at what is wrong, and keeps the draft.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.check();
        self.keep_soon(cx);
        cx.notify();
    }

    /// Looks at what is wrong: by the rules, and by what the workspace said.
    fn check(&mut self) {
        let known = Known {
            name_taken: self.draft.is_taken(&self.template),
            flows: self.beside.flows.as_deref(),
            stopped_flows: &self.beside.stopped_flows,
            country: &self.beside.country,
            ..Known::default()
        };
        let mut wrong = check(&self.template, &known);
        for found in self.draft.found_wrong(&self.template) {
            if wrong.iter().any(|known| known.why == found.why) {
                continue;
            }
            let after = wrong.iter().rposition(|known| known.at == found.at);
            let start = if found.at.as_deref() == Some("name") {
                0
            } else {
                let above = ["name", "header"];
                let is_above = |known: &Refusal| {
                    let at = known.at.as_deref().unwrap_or_default();
                    above.iter().any(|start| at.starts_with(start))
                };
                wrong.iter().take_while(|known| is_above(known)).count()
            };
            wrong.insert(after.map_or(start, |after| after + 1), found.clone());
        }
        self.mistakes.set(wrong);
    }

    /// Puts one mistake right for the person.
    fn put_right(&mut self, at: &str, put: Fix, cx: &mut Context<Self>) {
        fix(&mut self.template, at, put);
        self.changed(cx);
    }

    /// The template as Meta would get it: a kind has only the parts it can have.
    fn finished(&self) -> Template {
        let mut template = self.template.clone();
        if template.category == Category::Authentication {
            template.header = Header::None;
            template.samples = BTreeMap::from([("1".to_string(), SAMPLE_CODE.to_string())]);
        }
        settle(&mut template);
        template
    }

    /// The template as the workspace can keep it.
    fn to_send(&self) -> Template {
        let mut template = self.finished();
        self.without_uploads(&mut template);
        template
    }

    fn phone(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let template = self.finished();
        self.flow.update(cx, |flow, cx| flow.follow(&template, cx));
        let business = self.beside.business.clone();
        let pictures = Some(&self.pictures());
        let phone = template_phone("template-phone", business, &template, pictures, cx);
        phone_band(self.flow.read(cx).play_on(phone.card(self.card), cx), cx)
    }
}

/// The band at the right of a form, with the phone in it.
fn phone_band(phone: impl IntoElement, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .w(px(PHONE_BAND))
        .h_full()
        .py(px(14.0))
        .overflow_hidden()
        .border_l_1()
        .border_color(colors.line)
        .bg(colors.band)
        .child(phone)
}

/// What stood in the way and belongs to no field, over the fields.
fn notices(refused: &[Refusal]) -> impl Iterator<Item = Div> + use<'_> {
    refused.iter().map(|refusal| notice(&refusal.why))
}

fn notice(words: &str) -> Div {
    div().pt(px(16.0)).child(Notice::new(words.to_string()))
}

impl PlaceView for TemplateForm {
    fn title(&self, _cx: &App) -> Option<SharedString> {
        Some(match self.draft.at_meta? {
            true => "Edit template".into(),
            false => "Create template".into(),
        })
    }

    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let show = cx.listener(|this, _, _, cx| this.show_first(cx));
        let to_fix = to_fix(self.mistakes.to_fix(), show, cx);
        let discard = Button::new("discard-template", "Discard")
            .quiet()
            .on_click(cx.listener(|this, _, _, cx| this.discard(cx)));
        let submit = Button::new("submit-template", "Submit for review")
            .working(self.submitting.is_some() || self.submit_due)
            .on_click(cx.listener(|this, _, _, cx| this.submit(cx)));
        let rest = [discard.into_any_element(), submit.into_any_element()];
        to_fix.into_iter().chain(rest).collect()
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        for part in &news.parts {
            match part {
                Part::Templates => self.read_again(cx),
                Part::Offers => self.read_offers(cx),
                Part::Flows => self.read_flows(cx),
                Part::Number => self.read_business(cx),
                _ => {}
            }
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self
            .menus
            .values()
            .find(|(menu, _)| menu.read(cx).is_open());
        if let Some((menu, _)) = open {
            menu.update(cx, |menu, cx| menu.close(cx));
            return true;
        }
        std::mem::take(&mut self.changes_open)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        (self.submitting.is_some() || self.submit_due).then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        let wrong = self.mistakes.first().map(|first| first.why.clone().into());
        first_why(&self.refused).or(wrong)
    }

    fn called(&self) -> Option<SharedString> {
        Some(self.template.name.clone().into())
    }
}

impl Render for TemplateForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_first(window, cx);
        let about = self.about(window, cx);
        let has_buttons = keeps(&self.template.kind, self.template.category).buttons;
        let rest = match self.template.category {
            Category::Authentication => vec![self.login(window, cx)],
            _ if has_buttons => vec![self.message(window, cx), self.buttons_section(window, cx)],
            _ => vec![self.message(window, cx)],
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                form_page()
                    .track_scroll(&self.scroll)
                    .children(self.draft.failed.then(|| notice(NOT_KEPT)))
                    .children(notices(&self.refused))
                    .child(about)
                    .children(rest)
                    .children(self.special(window, cx)),
            )
            .child(self.phone(cx))
    }
}
