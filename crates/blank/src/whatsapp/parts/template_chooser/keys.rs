//! Choosing and taking a template, with the mouse or the keys.

use blank_protocol::whatsapp::{TemplateLine, TemplateOf};
use gpui::{Context, Window};

use super::{ChooserEvent, TakenTemplate, TemplateChooser};
use crate::whatsapp::parts::FindKey;

impl TemplateChooser {
    /// Chooses `template` and reads the rest of it.
    pub(super) fn choose(
        &mut self,
        template: TemplateOf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chosen.as_ref() != Some(&template) {
            self.chosen = Some(template.clone());
            self.read_template(template, window, cx);
            cx.notify();
        }
    }

    /// Whether the chosen template can be taken as it is.
    pub(super) fn is_ready(&self) -> bool {
        let open = self.open.as_ref().map(|open| (&open.name, &open.language));
        let chosen = self.chosen.as_ref();
        open.is_some()
            && open == chosen.map(|chosen| (&chosen.name, &chosen.language))
            && self.refused.iter().all(|refusal| refusal.warns)
    }

    pub(super) fn take(&mut self, cx: &mut Context<Self>) {
        if self.is_ready()
            && let Some(template) = self.open.clone()
        {
            let from = self.from.as_ref().and_then(|from| from.read(cx).chosen());
            cx.emit(ChooserEvent::Taken(Box::new(TakenTemplate {
                template,
                values: self.values.read(cx).values(cx),
                from: from.map(str::to_string),
            })));
        }
    }

    /// Takes a key pressed in the search field or in the list.
    pub(super) fn key(&mut self, key: FindKey, window: &mut Window, cx: &mut Context<Self>) {
        let down = match key {
            // While the list is read, another template may be about to be chosen.
            FindKey::Enter if self.list_read.is_some() => return,
            FindKey::Enter => return self.take(cx),
            FindKey::Down => true,
            FindKey::Up => false,
        };
        let rows = self.rows_shown(cx);
        let here = self.chosen.as_ref();
        let here = here.and_then(|chosen| rows.iter().position(|line| is(line, chosen)));
        let next = match here {
            Some(at) if down => Some(at + 1),
            Some(at) => at.checked_sub(1),
            None => Some(0),
        };
        if let Some((at, template)) = next.and_then(|at| Some((at, named(rows.get(at)?)))) {
            self.show_row(at, cx);
            self.choose(template, window, cx);
            return;
        }
        let before = self.pages.read(cx).offset();
        self.pages.update(cx, |pages, cx| pages.turn(down, cx));
        if self.pages.read(cx).offset() != before {
            self.toward = Some(down);
        }
    }
}

/// The name of the template on a row.
pub(super) fn named(line: &TemplateLine) -> TemplateOf {
    TemplateOf {
        name: line.name.clone(),
        language: line.language.clone(),
    }
}

/// Whether the row is this template.
pub(super) fn is(line: &TemplateLine, template: &TemplateOf) -> bool {
    line.name == template.name && line.language == template.language
}
