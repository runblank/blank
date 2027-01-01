//! The draft of a template. It is read again when somebody else changed it, such as an AI that
//! fills it in.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{ListOf, TemplateFound, TemplateOf, TemplateState},
};
use blank_whatsapp::Template;
use gpui::Context;

use super::{TemplateForm, asking::ask, merge::merge};
use crate::whatsapp::{TemplateKey, TemplateStart};

/// The template as the workspace has it.
pub struct Draft {
    /// Its name and language there. `None` while it isn't there.
    pub key: Option<TemplateKey>,
    pub kept: Template,
}

impl Draft {
    /// A draft that is nowhere yet.
    pub fn new(kept: Template) -> Self {
        Self { key: None, kept }
    }
}

fn template_of(key: &TemplateKey) -> TemplateOf {
    TemplateOf {
        name: key.name.clone(),
        language: key.language.clone(),
    }
}

/// The first templates with this value in a column of their list.
fn only(column: &str, value: &str, count: u64) -> ListOf {
    let filter = Filter {
        column: column.to_string(),
        keep: vec![value.to_string()],
        from: None,
        to: None,
    };
    ListOf {
        find: ListQuery {
            filters: vec![filter],
            ..ListQuery::default()
        },
        from: 0,
        count,
    }
}

impl TemplateForm {
    /// Reads what the form begins with.
    pub(super) fn begin(&mut self, start: &TemplateStart, cx: &mut Context<Self>) {
        match start {
            TemplateStart::New => self.find_left(cx),
            TemplateStart::Edit(key) => self.read_draft(key.clone(), cx),
            _ => {}
        }
    }

    /// Opens the draft that was left, when there is one.
    fn find_left(&mut self, cx: &mut Context<Self>) {
        let newest = only("state", "draft", 1);
        ask::<call::WhatsAppTemplates, _>(&self.frame, newest, cx, |this, page, cx| {
            if let Some(line) = page.list.rows.into_iter().next()
                && this.draft.key.is_none()
            {
                let key = TemplateKey {
                    name: line.name,
                    language: line.language,
                };
                this.read_draft(key, cx);
            }
        });
    }

    fn read_draft(&mut self, key: TemplateKey, cx: &mut Context<Self>) {
        let asked = template_of(&key);
        ask::<call::WhatsAppTemplate, _>(&self.frame, asked, cx, |this, found, cx| {
            if let Some(found) = found {
                this.take(key, found, cx);
            }
        });
    }

    fn take(&mut self, key: TemplateKey, found: TemplateFound, cx: &mut Context<Self>) {
        self.active = found.state == TemplateState::Active;
        let begun = self.draft.key.is_none() && self.draft.kept != self.finished();
        if begun && self.start == TemplateStart::New {
            // Somebody began to write something of their own.
            return;
        }
        self.draft.key = Some(key);
        self.take_over(found.template, cx);
    }

    /// The workspace says this now. What was changed here since then stays.
    fn take_over(&mut self, theirs: Template, cx: &mut Context<Self>) {
        let buttons = self.template.buttons.clone();
        merge(&mut self.template, &self.draft.kept, &theirs);
        self.draft.kept = theirs;
        if self.template.buttons != buttons {
            self.forget_button_fields();
        }
        self.check();
        cx.notify();
    }

    /// Something about templates changed in the workspace.
    pub(super) fn read_again(&mut self, cx: &mut Context<Self>) {
        match self.draft.key.clone() {
            Some(key) => self.read_draft(key, cx),
            None if self.start == TemplateStart::New => self.find_left(cx),
            None => {}
        }
    }
}
