//! What a new chat with a number shows, and whose messages wait or don't come through.

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound, Part, WhatsAppNews},
};
use blank_ui::{Button, SegmentedEvent, TextStyles};
use blank_whatsapp::{ChatCommand, Refusal, SaveNumber, SetNewChat, rules::links::check_new_chat};
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, IntoElement, Render, SharedString, Subscription,
    Task, Window, div, prelude::*, px,
};

use super::{
    form::{Form, Progress},
    new_chat_fields::{COMMANDS, NewChatFields, QUESTIONS},
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{ask, form_page, form_section, phone_side_over},
};

/// What is offered in a new chat with one number.
pub struct NewChats {
    frame: Frame,
    number: String,
    /// How the number stands, once it is read.
    was: Option<NumberFound>,
    progress: Progress,
    /// Made when the window first draws what the number has.
    fields: Option<(NewChatFields, [Subscription; 3])>,
    reading: Option<Task<()>>,
}

impl NewChats {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            number,
            was: None,
            progress: Progress::default(),
            fields: None,
            reading: None,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let name = self.number.clone();
        let came = |this: &mut Self, found: Option<NumberFound>, cx: &mut Context<Self>| {
            if found.is_some() {
                this.was = found;
                cx.notify();
            }
        };
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppNumber, _>(&frame, ByName { name }, cx, came);
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(was) = &self.was else {
            return;
        };
        let fields = NewChatFields::new(was, window, cx);
        let heard = [
            cx.subscribe(&fields.questions, |this, questions, event, cx| {
                let filled = !questions.read(cx).written(cx).is_empty();
                this.touched(QUESTIONS, filled, *event, cx);
            }),
            cx.subscribe(&fields.commands, |this, commands, event, cx| {
                let filled = !commands.read(cx).written(cx).is_empty();
                this.touched(COMMANDS, filled, *event, cx);
            }),
            cx.subscribe(&fields.shows, |_, _, _: &SegmentedEvent, cx| cx.notify()),
        ];
        self.fields = Some((fields, heard));
        self.check(cx);
        // Nothing here has to be filled in, so a mistake counts from the start.
        self.progress.mistakes.submit();
    }
}

impl Form for NewChats {
    type Saves = SetNewChat;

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
        check_new_chat(&self.filled(cx))
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SetNewChat {
        let fields = self.fields.as_ref();
        fields.map_or_else(SetNewChat::default, |(fields, _)| {
            fields.filled(self.number.clone(), cx)
        })
    }

    fn changes(&self, cx: &App) -> Option<SetNewChat> {
        let (now, was) = (self.filled(cx), &self.was.as_ref()?.new_chat);
        let commands = was.commands.iter().map(|command| ChatCommand {
            name: command.name.clone(),
            does: command.does.clone(),
        });
        let commands: Vec<_> = commands.collect();
        let changed = SetNewChat {
            questions: now.questions.filter(|now| *now != was.questions),
            commands: now.commands.filter(|now| *now != commands),
            ..now
        };
        (changed.questions.is_some() || changed.commands.is_some()).then_some(changed)
    }

    /// The questions and commands are saved. The switch is a setting of the number.
    fn saved(&mut self, cx: &mut Context<Self>) {
        let fields = self.fields.as_ref();
        let now = fields.map(|(fields, _)| fields.holds.read(cx).is_on());
        let was = self.was.as_ref().map(|was| was.hold_on_new_code);
        if now == was {
            return self.frame.back(cx);
        }
        let with = SaveNumber {
            number: self.number.clone(),
            hold_on_new_code: now,
            ..SaveNumber::default()
        };
        self.run::<SaveNumber>(&with, |this, cx| this.frame.back(cx), cx);
    }
}

impl PlaceView for NewChats {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let off = self.fields.is_none() || self.progress.mistakes.first().is_some();
        self.save_button("Save", off, cx)
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        // Somebody may have been blocked. What stands in the fields stays.
        if news.parts.contains(&Part::Number) {
            self.read(cx);
        }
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

impl NewChats {
    /// A row with what can be turned on or opened at its right.
    fn row(words: &'static str, at_right: AnyElement) -> Div {
        div()
            .col_span(4)
            .flex()
            .items_center()
            .min_h(px(30.0))
            .child(div().flex_1().text_strong().child(words))
            .child(at_right)
    }
}

impl Render for NewChats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let Some(((fields, _), was)) = self.fields.as_ref().zip(self.was.as_ref()) else {
            return row;
        };
        let blocked = Place::Blocked {
            number: self.number.clone(),
        };
        let frame = self.frame.clone();
        let blocked = Button::new("blocked-people", was.blocked.to_string())
            .plain()
            .on_click(move |_, _, cx| frame.open(blocked.clone(), cx));
        let holds = fields.holds.clone().into_any_element();
        let others = form_section(false, cx)
            .child(Self::row(
                "Hold messages when a security code changes",
                holds,
            ))
            .child(Self::row("Blocked people", blocked.into_any_element()));
        let sections = fields.sections(&self.progress.mistakes, cx);
        let phone = fields.phone(&was.profile.name, cx);
        row.child(form_page().children(sections).child(others))
            .child(phone_side_over(phone, fields.shows.clone(), cx))
    }
}
