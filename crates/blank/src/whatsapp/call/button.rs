//! Calling somebody, or asking them first whether they may be called.

use blank_protocol::{
    call::WhatsAppChat,
    whatsapp::{Chat, ChatOf, MayCall},
};
use blank_ui::{Button, icons};
use blank_whatsapp::{Clock, refusals::chats::asked_to_call};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, HighlightStyle, IntoElement,
    MouseDownEvent, Pixels, Point, Render, StyledText, Window, div, prelude::*, px,
};

use super::{name, stopped::stopped_from};
use crate::{
    cloud_file::now_secs,
    whatsapp::{
        Frame, Place, Somebody,
        call_sound::CallSound,
        parts::{When, amount::price, popup_frame, popup_under, pressed_at},
        write::{choose_template::ChooseTemplate, send::did_not_work},
    },
};

/// How high the button is.
const HEIGHT: f32 = 28.0;

/// Who the button calls.
#[derive(Clone, PartialEq)]
pub enum Whom {
    Chat(Box<Chat>),
    /// Somebody there is no chat with yet.
    New(Somebody),
}

/// What comes of it when somebody wants to call.
enum Next {
    /// Nobody can call now, and why.
    Wait(String),
    Call(Box<Chat>),
    /// They have to be asked first, with a message or with a template.
    Ask(Place),
    AskWithTemplate,
}

/// The button, with the small window under it.
pub struct CallButton {
    frame: Frame,
    whom: Option<Whom>,
    open: bool,
    /// Where the press was that closed the window.
    closed_by: Option<Point<Pixels>>,
}

impl CallButton {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        if let Some(sound) = CallSound::shared(cx) {
            cx.observe(&sound, |_, _, cx| cx.notify()).detach();
        }
        Self {
            frame,
            whom: None,
            open: false,
            closed_by: None,
        }
    }

    pub fn set_whom(&mut self, whom: Option<Whom>, cx: &mut Context<Self>) {
        if self.whom != whom {
            let id = |whom: &Option<Whom>| match whom {
                Some(Whom::Chat(chat)) => Some(chat.id.clone()),
                _ => None,
            };
            self.open &= id(&self.whom) == id(&whom);
            self.whom = whom;
            cx.notify();
        }
    }

    /// Closes the small window. Returns whether it was open.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        std::mem::take(&mut self.open)
    }

    /// Calls back. What keeps somebody from it stands under the button.
    pub fn call_back(&mut self, cx: &mut Context<Self>) {
        let whom = self.whom.as_ref();
        match whom.map(|whom| next(&self.frame, whom, cx)) {
            Some(Next::Call(chat)) => self.call(&chat, cx),
            Some(next) => self.go_on(next, cx),
            None => {}
        }
    }

    fn press(&mut self, click: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let closed = self.closed_by.take();
        if closed.is_some_and(|place| pressed_at(click) == Some(place)) {
            return;
        }
        let whom = self.whom.as_ref();
        if let Some(next) = whom.map(|whom| next(&self.frame, whom, cx)) {
            self.go_on(next, cx);
        }
    }

    fn go_on(&mut self, next: Next, cx: &mut Context<Self>) {
        self.open = !self.open && matches!(next, Next::Wait(_) | Next::Call(_));
        cx.notify();
        match (next, &self.whom) {
            (Next::Ask(place), _) => self.frame.open(place, cx),
            (Next::AskWithTemplate, Some(whom)) => choose_template(&self.frame, whom, cx),
            _ => {}
        }
    }

    fn call(&mut self, chat: &Chat, cx: &mut Context<Self>) {
        self.open = false;
        call(chat, cx);
        cx.notify();
    }

    /// What stands in the small window.
    fn window(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let words = match next(&self.frame, self.whom.as_ref()?, cx) {
            Next::Wait(why) => window_frame(cx).child(why),
            Next::Call(chat) => {
                let person = name(&chat.person, chat.phone.as_deref());
                let about = about(&chat);
                let call = Button::new("call-now", format!("Call {person}"))
                    .icon(icons::PHONE)
                    .full()
                    .on_click(cx.listener(move |this, _, _, cx| this.call(&chat, cx)));
                window_frame(cx).children(about).child(call)
            }
            Next::Ask(_) | Next::AskWithTemplate => return None,
        };
        let window = words.on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
            this.open = false;
            this.closed_by = Some(event.position);
            cx.notify();
        }));
        Some(window.into_any_element())
    }
}

/// Calls somebody back from where the button isn't, such as the list of calls. `told` hears what
/// keeps them from it, in words.
pub fn call_back(
    frame: &Frame,
    chat: String,
    told: impl FnOnce(String, &mut App) + 'static,
    cx: &mut App,
) {
    let store = frame.store().map(|store| store.read(cx));
    let asked = store.and_then(|store| store.whatsapp_ask::<WhatsAppChat>(ChatOf::Id(chat), cx));
    let Some(asked) = asked else { return };
    let frame = frame.clone();
    cx.spawn(async move |cx| {
        let chat = asked.await.ok().flatten();
        cx.update(|cx| {
            let Some(chat) = chat else {
                return told(did_not_work().why, cx);
            };
            let whom = Whom::Chat(Box::new(chat));
            match next(&frame, &whom, cx) {
                Next::Wait(why) => told(why, cx),
                Next::Call(chat) => call(&chat, cx),
                Next::Ask(place) => frame.open(place, cx),
                Next::AskWithTemplate => choose_template(&frame, &whom, cx),
            }
        });
    })
    .detach();
}

/// What comes of it when somebody wants to call `whom` now.
fn next(frame: &Frame, whom: &Whom, cx: &App) -> Next {
    let sound = CallSound::shared(cx);
    if sound.is_some_and(|sound| sound.read(cx).stage().is_some()) {
        return Next::Wait("You're on a call. End it first.".to_string());
    }
    let number = match whom {
        Whom::Chat(chat) => &chat.number,
        Whom::New(new) => &new.number,
    };
    let standing = frame.store().and_then(|store| store.read(cx).whatsapp());
    if let Some(why) = standing.and_then(|standing| stopped_from(standing, number)) {
        return Next::Wait(why);
    }
    let Whom::Chat(chat) = whom else {
        return Next::AskWithTemplate;
    };
    let mut numbers = standing.into_iter().flat_map(|standing| &standing.numbers);
    if numbers.any(|one| one.name == *number && !one.can_call) {
        // The server knows why, and says it when it is asked for the call.
        return Next::Call(chat.clone());
    }
    let now = now_secs() as i64;
    match chat.calls {
        MayCall::Always => return Next::Call(chat.clone()),
        MayCall::Until { until } if until > now => return Next::Call(chat.clone()),
        MayCall::Asked { at, again_at } if again_at > now => {
            return Next::Wait(asked_to_call(at, again_at, false, &Clock::of(None)).why);
        }
        MayCall::Until { .. } | MayCall::Asked { .. } | MayCall::No => {}
    }
    if chat.can_write_until.is_some_and(|until| until > now) {
        let chat = chat.id.clone();
        Next::Ask(Place::AskToCall { chat })
    } else {
        Next::AskWithTemplate
    }
}

fn call(chat: &Chat, cx: &mut App) {
    if let Some(sound) = CallSound::shared(cx) {
        sound.update(cx, |sound, cx| sound.make(chat.id.clone(), cx));
    }
}

/// Opens the templates that ask whether the business may call.
fn choose_template(frame: &Frame, whom: &Whom, cx: &mut App) {
    let (chat, new) = match whom {
        Whom::Chat(chat) => (chat.id.clone(), None),
        Whom::New(new) => (new.phone.clone(), Some(new.clone())),
    };
    let place = Place::ChooseTemplate { chat: chat.clone() };
    let here = frame.clone();
    let dialog = cx.new(|cx| {
        ChooseTemplate::new(chat, here, cx)
            .writing_to(new)
            .asking_to_call()
    });
    frame.open_dialog(place, dialog, cx);
}

fn window_frame(cx: &App) -> Div {
    popup_frame(cx)
        .flex()
        .flex_col()
        .w(px(252.0))
        .pt(px(8.0))
        .px(px(10.0))
        .pb(px(10.0))
        .line_height(px(19.0))
}

/// What to know before a call: what it costs, how long they allow it, and whether they
/// answer.
fn about(chat: &Chat) -> Vec<Div> {
    let number = &chat.number;
    let costs = chat.call_price.as_ref().filter(|costs| costs.amount > 0);
    let costs = costs.map(|costs| {
        let costs = price(costs.amount, &costs.currency);
        format!(" Meta charges about {costs} a minute.")
    });
    let from = format!("From {number}.{}", costs.unwrap_or_default());
    let strong = HighlightStyle {
        font_weight: Some(FontWeight::SEMIBOLD),
        ..HighlightStyle::default()
    };
    let at = "From ".len();
    let from = StyledText::new(from).with_highlights([(at..at + number.len(), strong)]);
    let until = match chat.calls {
        MayCall::Until { until } => Some(format!(
            "They allow calls until {}.",
            When::at(until).full_date()
        )),
        _ => None,
    };
    let unanswered = (chat.unanswered_calls > 1).then(|| {
        format!(
            "They didn't answer your last {} calls. After 4 in a row, you have to ask again.",
            chat.unanswered_calls
        )
    });
    let lines = [Some(from.into_any_element())]
        .into_iter()
        .chain([until, unanswered].map(|line| line.map(IntoElement::into_any_element)));
    lines
        .flatten()
        .map(|line| div().mb(px(9.0)).child(line))
        .collect()
}

impl Render for CallButton {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let window = self.open.then(|| self.window(cx)).flatten();
        let button = Button::new("call", "Call")
            .plain()
            .icon(icons::PHONE)
            .on_click(cx.listener(Self::press));
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(window.map(|window| popup_under(HEIGHT, window)))
    }
}
