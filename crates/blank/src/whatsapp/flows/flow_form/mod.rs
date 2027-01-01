//! Making and changing a flow: its screens, what stands on each of them, and where the
//! answers go. A phone beside it plays the whole flow.

mod add;
mod choice;
mod columns;
mod draft;
mod fields;
mod finish;
mod merge;
mod part;
mod parts;
mod picture;
mod screens;
mod words;

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, WhatsAppNews},
};
use blank_ui::{Button, TextInput};
use blank_whatsapp::{Content, Flow, FlowScreen, Refusal, rules::flow as rules};
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, IntoElement, Pixels, Render,
    ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px,
};

use self::{
    columns::Columns,
    draft::Draft,
    finish::{Finishing, Wanted},
    parts::Dragged,
    picture::FlowPictures,
    words::{of_screen, place_of},
};
use super::can_publish;
use crate::whatsapp::{
    Frame, PlaceView,
    frame::first_why,
    parts::{
        FormText, Help, Menu, Mistakes, Notice, form_page, form_section, phone, phone_side,
        pictures_of,
    },
    template_form::{asking::ask, beside::business_name, fields::Field, to_fix::to_fix},
};

/// What the first screen's button and the last one's say until somebody writes something else.
const GOES_ON: &str = "Continue";
const SENDS: &str = "Send";

const NOT_VERIFIED: &str = "You can publish a flow once Meta has verified your business. \
     Until then, you can make one and save it as a draft.";
const LOST: &str = "Blank couldn't keep this draft. Trying again.";

/// What a form begins with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlowStart {
    New,
    /// The flow of this name, to change it.
    Edit(String),
    /// A copy of the flow of this name.
    Copy(String),
}

/// The form of a flow.
///
/// Every change goes into `flow` first. What the fields, the mistakes and the phone show
/// follows from it.
pub struct FlowForm {
    frame: Frame,
    start: FlowStart,
    flow: Flow,
    draft: Draft,
    /// The name customers see above a chat.
    business: String,
    /// The screen whose parts are shown, and the part of it that is open.
    screen: usize,
    part: Option<usize>,
    /// The phone shows the screen, and not the chat.
    playing: bool,
    columns: Columns,
    pictures: FlowPictures,
    mistakes: Mistakes,
    /// What only warns. It shows at once.
    warned: Vec<Refusal>,
    /// What stood in the way of publishing it, when that belongs to no field.
    refused: Vec<Refusal>,
    finishing: Option<Finishing>,
    /// The field that is to be held once it is drawn.
    wanted: Option<Wanted>,
    /// The fields drawn so far, by what the rules call them.
    fields: HashMap<String, (Field, Subscription)>,
    menus: HashMap<String, (Entity<Menu>, Subscription)>,
    dragged: Option<Dragged>,
    /// What holds the keyboard while a part is moved with the keys.
    handles: Vec<FocusHandle>,
    scroll: ScrollHandle,
    /// Where the fields and the parts stand in the window, by what the rules call them.
    places: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    _heard: Vec<Subscription>,
}

fn new_screen(button: &str) -> FlowScreen {
    FlowScreen {
        button: button.to_string(),
        ..FlowScreen::default()
    }
}

impl FlowForm {
    pub fn new(start: FlowStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let lists = store.as_ref().map(|store| store.read(cx).lists());
        let first = lists.and_then(|lists| Some(lists.first()?.name.clone()));
        let flow = Flow {
            answers_go_to: first,
            screens: vec![new_screen(GOES_ON)],
            ..Flow::default()
        };
        // The lists, their columns and how WhatsApp stands come from there.
        let heard = store.as_ref().map(|store| {
            cx.observe(store, |this, _, cx| {
                this.read_columns(cx);
                cx.notify();
            })
        });
        let mut this = Self {
            draft: Draft::new(flow.clone()),
            flow,
            business: String::new(),
            screen: 0,
            part: None,
            playing: true,
            columns: Columns::default(),
            pictures: FlowPictures::new(store, cx),
            mistakes: Mistakes::default(),
            warned: Vec::new(),
            refused: Vec::new(),
            finishing: None,
            wanted: None,
            fields: HashMap::new(),
            menus: HashMap::new(),
            dragged: None,
            handles: Vec::new(),
            scroll: ScrollHandle::new(),
            places: Rc::default(),
            _heard: heard
                .into_iter()
                .chain([cx.on_release(Self::left)])
                .collect(),
            start,
            frame,
        };
        this.check();
        this.read_columns(cx);
        this.read_business(cx);
        this.begin(cx);
        this
    }

    fn read_business(&mut self, cx: &mut Context<Self>) {
        ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, found, cx| {
            this.business = found.as_ref().map(business_name).unwrap_or_default();
            cx.notify();
        });
    }

    /// Somebody changed the flow: looks again at what is wrong, shows it on the phone, and
    /// keeps the draft.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.playing = true;
        self.check();
        self.keep_soon(cx);
        cx.notify();
    }

    /// Looks at what is wrong: by the rules, and by what Meta said.
    fn check(&mut self) {
        let wrong = rules::check(&self.flow, self.draft.is_taken(&self.flow.name));
        let (mut warned, mut wrong): (Vec<_>, Vec<_>) =
            wrong.into_iter().partition(|one| one.warns);
        for found in self.draft.found_wrong(&self.flow) {
            let list = if found.warns { &mut warned } else { &mut wrong };
            if !list
                .iter()
                .any(|known| known.why == found.why && known.at == found.at)
            {
                list.push(found.clone());
            }
        }
        // What a part is can't be changed, only which parts stand on the screen.
        for one in &mut wrong {
            let kind = one.at.as_deref().filter(|at| at.ends_with(".kind"));
            if let Some((screen, _)) = kind.and_then(place_of) {
                one.at = Some(of_screen(screen, "parts"));
            }
        }
        self.warned = warned;
        self.mistakes.set(wrong);
    }

    /// Shows a screen of the flow in the form and on the phone, with all its parts closed.
    fn show_screen(&mut self, screen: usize, cx: &mut Context<Self>) {
        self.screen = screen;
        self.part = None;
        self.playing = true;
        cx.notify();
    }

    /// The flow on a phone. A tap there goes to the same screen in the form.
    fn phone(&self, cx: &mut Context<Self>) -> Div {
        let or = |words: &String, other: &str| match words.is_empty() {
            true => other.to_string(),
            false => words.clone(),
        };
        let flow = &self.flow;
        let message = Content::Flow {
            text: or(&flow.text, "Fill in this form"),
            label: or(&flow.label, &or(&flow.name, "Open")),
            flow: flow.name.clone(),
        };
        let this = cx.weak_entity();
        let go = move |screen: Option<usize>, _: &mut Window, cx: &mut App| {
            let went = this.update(cx, |this, cx| match screen {
                Some(screen) => this.show_screen(screen, cx),
                None => {
                    this.playing = false;
                    cx.notify();
                }
            });
            went.ok();
        };
        let phone = phone("flow-phone", self.business.clone())
            .pictures(pictures_of(flow, &self.pictures.shown(), cx))
            .flow(flow.clone())
            .screen(self.playing.then_some(self.screen), go)
            .says([message]);
        phone_side(phone, cx)
    }

    /// Its name, and where the answers go.
    fn about(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let most = rules::LONGEST_NAME;
        let set_up = |input: TextInput| input.with_max_length(most);
        let name = self.line(
            "name",
            |window, cx| FormText::with_input(window, cx, set_up),
            window,
            cx,
        );
        form_section(true, cx)
            .child(self.cell("Flow name", "name").child(name))
            .child(self.save_in(window, cx))
    }

    /// What stands over the fields: that it can't be published yet, that the draft couldn't
    /// be kept, and what stood in the way.
    fn notices(&self, cx: &App) -> impl Iterator<Item = Div> + use<> {
        let verify = (!can_publish(&self.frame, cx))
            .then(|| Notice::new(NOT_VERIFIED).button(Help::Verify.button(&self.frame)));
        let lost = self.draft.is_lost().then(|| Notice::new(LOST));
        let refused = self.refused.iter().map(|one| Notice::new(one.why.clone()));
        let notices: Vec<Notice> = verify.into_iter().chain(lost).chain(refused).collect();
        let over = |notice| div().flex_none().pt(px(16.0)).child(notice);
        notices.into_iter().map(over)
    }
}

impl PlaceView for FlowForm {
    fn title(&self, _cx: &App) -> Option<SharedString> {
        Some(match self.draft.was_out? {
            true => "Edit flow".into(),
            false => "Create flow".into(),
        })
    }

    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let show = cx.listener(|this, _, _, cx| this.show_first(cx));
        let to_fix = to_fix(self.mistakes.to_fix(), show, cx);
        let busy = self.finishing.is_some();
        let publishing = self.finishing.as_ref().is_some_and(|doing| doing.publish);
        let save = Button::new("save-flow", "Save draft")
            .quiet()
            .working(busy && !publishing)
            .on_click(cx.listener(|this, _, _, cx| this.finish(false, cx)));
        let publish = Button::new("publish-flow", "Publish")
            .disabled(!can_publish(&self.frame, cx))
            .working(publishing)
            .on_click(cx.listener(|this, _, _, cx| this.publish(cx)));
        let rest = [save.into_any_element(), publish.into_any_element()];
        to_fix.into_iter().chain(rest).collect()
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Flows) {
            self.read_again(cx);
        }
        if news.parts.contains(&Part::Number) {
            self.read_business(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let mut menus = self.menus.values();
        let open = menus.find(|(menu, _)| menu.read(cx).is_open());
        let Some((menu, _)) = open else {
            return false;
        };
        menu.update(cx, |menu, cx| menu.close(cx));
        true
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.finishing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        let wrong = self.mistakes.first().map(|first| first.why.clone().into());
        first_why(&self.refused).or(wrong)
    }

    fn called(&self) -> Option<SharedString> {
        Some(self.flow.name.clone().into())
    }
}

impl Render for FlowForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let about = self.about(window, cx);
        let screens = self.screens(window, cx);
        self.follow_wanted(window, cx);
        let form = div().flex().flex_1().min_h_0();
        self.takes_drags(form, cx)
            .child(
                form_page()
                    .track_scroll(&self.scroll)
                    .children(self.notices(cx))
                    .child(about)
                    .child(screens),
            )
            .child(self.phone(cx))
    }
}
