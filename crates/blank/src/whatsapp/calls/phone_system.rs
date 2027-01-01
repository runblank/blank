//! Leading a number's calls to the owner's phone system.

use std::time::Duration;

use blank_protocol::{
    call,
    whatsapp::{ByName, Part, PhoneSystem as Connected, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use blank_whatsapp::{PhoneSystemStands, Refusal, SetPhoneSystem, rules::numbers::is_phone_system};
use gpui::{
    App, ClipboardItem, Context, Div, Entity, IntoElement, Render, SharedString, Subscription,
    Task, Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame, PlaceView,
    parts::{FormFieldEvent, FormText, ask},
    settings::attempt::DID_NOT_WORK,
};

/// How wide the page is, its field for the port, and how high the fields are.
const WIDTH: f32 = 460.0;
const PORT_WIDTH: f32 = 96.0;
const FIELD: f32 = 32.0;

/// The port that phone systems mostly have for TLS.
const PORT: &str = "5061";

/// The server at Meta that calls the phone system.
const META: &str = "wa.meta.vc";

/// How long a button says that something was copied.
const COPIED: Duration = Duration::from_millis(1400);

/// What can be copied for the phone system.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Copy {
    Password,
    Server,
}

/// The phone system of one number. It has no `Debug`, because of the password.
pub struct PhoneSystem {
    frame: Frame,
    number: String,
    /// The phone system the calls go to now.
    now: Option<Connected>,
    /// The fields, once the server has said what stands in them.
    fields: Option<Fields>,
    was_read: bool,
    /// The password Meta made, which is asked for anew each time.
    password: Option<String>,
    /// It is copied as soon as it comes.
    copy_it: bool,
    copied: Option<(Copy, Task<()>)>,
    refused: Option<SharedString>,
    /// The server that was entered is being tried.
    checking: bool,
    leaving: bool,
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
            password: None,
            copy_it: false,
            copied: None,
            refused: None,
            checking: false,
            leaving: false,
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
                this.password = None;
                // What somebody else has connected stands in the fields too.
                this.fields = None;
                this.ask_password(cx);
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

    /// The phone system as it is entered.
    fn entered(&self, cx: &App) -> Option<SetPhoneSystem> {
        let fields = self.fields.as_ref()?;
        let text = |field: &Entity<FormText>| field.read(cx).text(cx).trim().to_string();
        Some(SetPhoneSystem {
            number: self.number.clone(),
            server: Some(text(&fields.server)),
            port: text(&fields.port).parse().ok(),
        })
    }

    /// Runs the function. `then` hears how the phone system stands, or what was in the way.
    fn set(
        &mut self,
        with: &SetPhoneSystem,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<PhoneSystemStands, Refusal>, &mut Context<Self>) + 'static,
    ) {
        let store = self.frame.store().map(|store| store.read(cx));
        let done = store.and_then(|store| store.whatsapp_do::<SetPhoneSystem>(with, cx));
        cx.spawn(async move |this, cx| {
            let done = match done {
                Some(done) => done.await.ok(),
                None => None,
            };
            let stands = match done {
                Some(done) => match done.gave {
                    Some(stands) => Ok(stands),
                    None => Err(done.refused.into_iter().next()),
                },
                None => Err(None),
            };
            let stands = stands.map_err(|no| no.unwrap_or_else(|| Refusal::new(DID_NOT_WORK)));
            this.update(cx, |this, cx| {
                then(this, stands, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks Meta for the password of the phone system that is connected.
    fn ask_password(&mut self, cx: &mut Context<Self>) {
        let Some(now) = &self.now else {
            return;
        };
        let with = SetPhoneSystem {
            number: self.number.clone(),
            server: Some(now.server.clone()),
            port: Some(now.port.into()),
        };
        self.set(&with, cx, |this, stands, cx| {
            let copy_it = std::mem::take(&mut this.copy_it);
            match stands {
                Ok(stands) => this.password = stands.password,
                Err(refused) if copy_it => this.refused = Some(refused.why.into()),
                Err(_) => {}
            }
            if copy_it && this.password.is_some() {
                this.copy(Copy::Password, cx);
            }
        });
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let Some(with) = self.entered(cx).filter(is_phone_system) else {
            return;
        };
        self.checking = true;
        self.refused = None;
        let entered = with.server.clone().zip(with.port);
        self.set(&with, cx, move |this, stands, _| {
            this.checking = false;
            match stands {
                Ok(stands) => {
                    this.password = stands.password;
                    let port = entered
                        .as_ref()
                        .and_then(|(_, port)| u16::try_from(*port).ok());
                    this.now = entered.zip(port).map(|((server, _), port)| Connected {
                        server: server.to_lowercase(),
                        port,
                    });
                }
                Err(refused) => this.refused = Some(refused.why.into()),
            }
        });
    }

    /// Lets the calls ring in Blank again.
    fn disconnect(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.leaving, true) {
            return;
        }
        let with = SetPhoneSystem {
            number: self.number.clone(),
            server: None,
            port: None,
        };
        self.set(&with, cx, |this, stands, cx| {
            this.leaving = false;
            match stands {
                Ok(_) => this.frame.back(cx),
                Err(refused) => this.refused = Some(refused.why.into()),
            }
        });
    }

    fn copy(&mut self, what: Copy, cx: &mut Context<Self>) {
        let text = match (what, &self.password) {
            (Copy::Server, _) => META.to_string(),
            (Copy::Password, Some(password)) => password.clone(),
            (Copy::Password, None) => {
                self.copy_it = true;
                self.ask_password(cx);
                return;
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let passes = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        });
        self.copied = Some((what, passes));
        cx.notify();
    }
}

/// The name of a server without what stands before it in an address.
fn without_start(server: &str) -> &str {
    let starts = ["sips:", "sip:", "https://", "http://"];
    let mut found = starts.iter().filter_map(|start| server.strip_prefix(start));
    found.next().unwrap_or(server)
}

/// A password of which only the first and the last letters are seen.
fn hidden(password: Option<&str>) -> String {
    let dots = "\u{b7}".repeat(23);
    let letters: Vec<char> = password.unwrap_or_default().chars().collect();
    // Too short a password would be seen nearly whole.
    if letters.len() < 12 {
        return dots;
    }
    let (first, last) = (&letters[..3], &letters[letters.len() - 2..]);
    format!(
        "{}{dots}{}",
        String::from_iter(first),
        String::from_iter(last)
    )
}

impl PlaceView for PhoneSystem {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) && !self.checking && !self.leaving {
            self.read(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        (self.checking || self.leaving).then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl PhoneSystem {
    /// Something to enter in the phone system, with the button that copies it.
    fn to_copy(&self, name: &'static str, shown: String, what: Copy, cx: &Context<Self>) -> Div {
        let copied = matches!(&self.copied, Some((copied, _)) if *copied == what);
        let (words, icon) = match copied {
            true => ("Copied", icons::CHECK),
            false => ("Copy", icons::COPY),
        };
        let button = Button::new(name, words)
            .plain()
            .icon(icon)
            .on_click(cx.listener(move |this, _, _, cx| this.copy(what, cx)));
        let named = div().flex_1().min_w_0().child(label(name).mb(px(2.0)));
        let named = named.child(
            div()
                .text_body()
                .line_height(px(20.0))
                .truncate()
                .child(shown),
        );
        let line = div().flex().items_center().gap(px(12.0)).mt(px(16.0));
        line.child(named).child(div().flex_none().child(button))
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
        let connected = self.now.is_some();
        let (words, possible) = match self.checking {
            true => ("Checking", true),
            false => {
                let possible = self
                    .entered(cx)
                    .is_some_and(|with| with.port.is_some() && is_phone_system(&with));
                (if connected { "Save" } else { "Connect" }, possible)
            }
        };
        let connect = Button::new("connect-phone-system", words)
            .working(self.checking)
            .disabled(!possible)
            .on_click(cx.listener(|this, _, _, cx| this.connect(cx)));
        let disconnect = connected.then(|| {
            Button::new("disconnect-phone-system", "Disconnect")
                .plain()
                .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx)))
        });
        let refused = self.refused.clone().map(|why| {
            let line = div().mt(px(8.0)).text_meta().text_color(colors.bad);
            line.child(why)
        });
        let to_copy = connected.then(|| {
            let password = hidden(self.password.as_deref());
            [
                self.to_copy("Password from Meta", password, Copy::Password, cx),
                self.to_copy("Meta's server", META.to_string(), Copy::Server, cx),
            ]
        });
        page.child(entry)
            .children(refused)
            .children(to_copy.into_iter().flatten())
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .mt(px(20.0))
                    .child(connect)
                    .children(disconnect),
            )
    }
}
