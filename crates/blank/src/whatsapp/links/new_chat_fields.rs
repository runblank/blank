//! The fields for what a new chat with a number shows.

use blank_protocol::whatsapp::NumberFound;
use blank_ui::{PickChoice, Segmented, whatsapp::Phone};
use blank_whatsapp::SetNewChat;
use gpui::{App, Div, Entity, FocusHandle, Window, prelude::*};

use super::{commands::Commands, questions::Questions};
use crate::whatsapp::parts::{FormCell, Mistakes, Switch, form_section, phone};

/// The fields by the names their mistakes go by.
pub const QUESTIONS: &str = "questions";
pub const COMMANDS: &str = "commands";

/// What the phone beside the form shows.
const NEW_CHAT: &str = "new";
const AFTER_SLASH: &str = "slash";

/// The fields for new chats with a number.
pub struct NewChatFields {
    pub questions: Entity<Questions>,
    pub commands: Entity<Commands>,
    /// Messages wait when a security code changes.
    pub holds: Entity<Switch>,
    /// The choice of what the phone shows.
    pub shows: Entity<Segmented>,
}

impl NewChatFields {
    pub fn new(number: &NumberFound, window: &mut Window, cx: &mut App) -> Self {
        let new_chat = &number.new_chat;
        Self {
            questions: cx.new(|cx| Questions::new(&new_chat.questions, window, cx)),
            commands: cx.new(|cx| Commands::new(&new_chat.commands, window, cx)),
            holds: cx.new(|cx| Switch::new(number.hold_on_new_code, cx)),
            shows: cx.new(|cx| {
                let choices = [(NEW_CHAT, "New chat"), (AFTER_SLASH, "After typing /")];
                let choices = choices.map(|(key, words)| PickChoice::new(key, words));
                let shows = Segmented::new(cx)
                    .like_field()
                    .with_choices(choices.to_vec());
                shows.with_chosen(NEW_CHAT).full().tall()
            }),
        }
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        match name {
            QUESTIONS => self.questions.read(cx).first(cx),
            COMMANDS => self.commands.read(cx).first(cx),
            _ => None,
        }
    }

    /// Marks the fields with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        let bad = mistakes.is_bad(QUESTIONS);
        self.questions.update(cx, |list, cx| list.set_bad(bad, cx));
        let bad = mistakes.is_bad(COMMANDS);
        self.commands.update(cx, |list, cx| list.set_bad(bad, cx));
    }

    /// What stands in the fields, for the number named `number`.
    pub fn filled(&self, number: String, cx: &App) -> SetNewChat {
        SetNewChat {
            number,
            questions: Some(self.questions.read(cx).written(cx)),
            commands: Some(self.commands.read(cx).written(cx)),
        }
    }

    /// The sections with the questions and the commands.
    pub fn sections(&self, mistakes: &Mistakes, cx: &App) -> [Div; 2] {
        let cell = |label, key| {
            let cell = FormCell::new(label).optional().columns(4);
            cell.mistakes(mistakes.at(key))
        };
        let questions = cell("Ready questions", QUESTIONS).child(self.questions.clone());
        let commands = cell("Commands", COMMANDS).child(self.commands.clone());
        [
            form_section(true, cx).child(questions),
            form_section(false, cx).child(commands),
        ]
    }

    /// What a customer sees who opens the chat, or who types a slash in it.
    pub fn phone(&self, business: &str, cx: &App) -> Phone {
        let phone = phone("new-chat-phone", business.to_string());
        if self.shows.read(cx).chosen() == Some(NEW_CHAT) {
            return phone.questions(self.questions.read(cx).written(cx));
        }
        let commands = self.commands.read(cx).written(cx).into_iter();
        let named = commands.filter(|command| !command.name.is_empty());
        phone.commands(named.map(|command| (command.name, command.does)))
    }
}
