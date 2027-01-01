//! Leading a number's calls to the owner's phone system.

use blank_protocol::{
    call,
    whatsapp::{ByName, Part, PhoneSystem as Connected, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    Context, Div, Entity, IntoElement, Render, Subscription, Task, Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame, PlaceView,
    parts::{FormFieldEvent, FormText, ask},
};

/// How wide the page is, its field for the port, and how high the fields are.
const WIDTH: f32 = 460.0;
const PORT_WIDTH: f32 = 96.0;
const FIELD: f32 = 32.0;

/// The port that phone systems mostly have for TLS.
const PORT: &str = "5061";

/// The phone system of one number.
pub struct PhoneSystem {
    frame: Frame,
    number: String,
    /// The phone system the calls go to now.
    now: Option<Connected>,
    /// The fields, once the server has said what stands in them.
    fields: Option<Fields>,
    was_read: bool,
    _reading: Option<Task<()>>,
}

struct Fields {
    server: Entity<FormText>,
    port: Entity<FormText>,
    _heard: [Subscription; 2],
}

impl PhoneSystem {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            number,
            now: None,
            fields: None,
            was_read: false,
            _reading: None,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = ByName {
            name: self.number.clone(),
        };
        let frame = self.frame.clone();
        self._reading = ask::<call::WhatsAppNumber, _>(&frame, asked, cx, |this, found, cx| {
            let Some(found) = found else {
                return;
            };
            let first = !std::mem::replace(&mut this.was_read, true);
            let now = found.calls.phone_system;
            if first || this.now != now {
                this.now = now;
                // What somebody else has connected stands in the fields too.
                this.fields = None;
            }
            cx.notify();
        });
    }

    /// Makes the fields with the phone system that is connected.
    fn make_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Fields {
        let (server, port) = match &self.now {
            Some(now) => (now.server.clone(), now.port.to_string()),
            None => (String::new(), PORT.to_string()),
        };
        let mut field = |text: &str, hint: &'static str, most: usize| {
            cx.new(|cx| {
                let set_up =
                    |input: blank_ui::TextInput| input.with_placeholder(hint).with_max_length(most);
                let mut field = FormText::with_input(window, cx, set_up).high(FIELD);
                field.set_text(text, cx);
                field
            })
        };
        let server = field(&server, "calls.yourcompany.com", 253);
        let port = field(&port, "", 5);
        let heard = [
            cx.subscribe(&server, |_, server, event, cx| {
                if *event == FormFieldEvent::Changed {
                    // Only the name of the server counts, also when a whole address is pasted.
                    let text = server.read(cx).text(cx).to_string();
                    let name = without_start(&text);
                    if name != text {
                        server.update(cx, |server, cx| server.set_text(name, cx));
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(&port, |_, _, _: &FormFieldEvent, cx| cx.notify()),
        ];
        Fields {
            server,
            port,
            _heard: heard,
        }
    }
}

/// The name of a server without what stands before it in an address.
fn without_start(server: &str) -> &str {
    let starts = ["sips:", "sip:", "https://", "http://"];
    let mut found = starts.iter().filter_map(|start| server.strip_prefix(start));
    found.next().unwrap_or(server)
}

impl PlaceView for PhoneSystem {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) {
            self.read(cx);
        }
    }
}

/// The name over a field.
fn label(name: &'static str) -> Div {
    div().text_strong().child(name)
}

impl Render for PhoneSystem {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let page = div()
            .flex()
            .flex_col()
            .max_w(px(WIDTH))
            .pt(px(14.0))
            .border_t_1()
            .border_color(colors.line);
        if !self.was_read {
            return page;
        }
        let fields = match self.fields.take() {
            Some(fields) => fields,
            None => self.make_fields(window, cx),
        };
        let cell = |name, field: &Entity<FormText>| {
            div().child(label(name).mb(px(6.0))).child(field.clone())
        };
        let entry = div()
            .flex()
            .gap(px(12.0))
            .child(cell("Server", &fields.server).flex_1().min_w_0())
            .child(cell("Port", &fields.port).flex_none().w(px(PORT_WIDTH)));
        self.fields = Some(fields);
        page.child(entry)
    }
}
