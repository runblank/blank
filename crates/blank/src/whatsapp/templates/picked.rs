//! What is done with the templates that are picked: archiving them, and deleting them after a
//! question.

use std::collections::BTreeMap;

use blank_protocol::whatsapp::TemplateState;
use blank_ui::Button;
use blank_whatsapp::{ChangeTemplate, DeleteTemplate, Refusal, TemplateAction};
use gpui::{
    AnyElement, ClickEvent, Context, KeyDownEvent, MouseDownEvent, Window, div, prelude::*, px,
};

use super::{list::TemplateList, rows::state_name};
use crate::whatsapp::{
    TemplateKey,
    parts::{FilterValue, Picked, popup_frame, pressed_at},
    write::send::run,
};

/// How many are archived at the same time.
const AT_ONCE: usize = 8;

impl TemplateList {
    /// Asks before the picked templates are deleted.
    pub(super) fn ask_to_delete(
        &mut self,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(picking) = &mut self.picking {
            let closed = picking.closed_by.take();
            let same_press = closed.is_some_and(|place| pressed_at(click) == Some(place));
            picking.asks = !picking.asks && !same_press;
            window.focus(&self.question_focus, cx);
            cx.notify();
        }
    }

    /// Closes the question before templates are deleted. Returns whether it was open.
    pub(super) fn close_question(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let picking = self.picking.as_mut();
        picking.is_some_and(|picking| std::mem::take(&mut picking.asks))
    }

    /// The question before templates are deleted.
    pub(super) fn question(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let words = match count {
            1 => "This deletes the template for good. You can't use its name again for 30 days."
                .to_string(),
            count => format!(
                "This deletes {count} templates for good. You can't use their names again for \
                 30 days."
            ),
        };
        let delete = Button::new("picked-delete-now", format!("Delete {count}"))
            .plain()
            .full();
        popup_frame(cx)
            .id("delete-question")
            .track_focus(&self.question_focus)
            .w(px(262.0))
            .pt(px(12.0))
            .px(px(14.0))
            .pb(px(14.0))
            .line_height(px(19.0))
            .child(div().mb(px(9.0)).child(words))
            .child(delete.on_click(cx.listener(|this, _, _, cx| this.delete_picked(cx))))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close_question(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.close_question(cx);
                if let Some(picking) = &mut this.picking {
                    picking.closed_by = Some(event.position);
                }
            }))
            .into_any_element()
    }

    /// Archives what is picked and shows what is archived.
    pub(super) fn archive_picked(&mut self, cx: &mut Context<Self>) {
        let (Some(picking), Some(store)) = (&mut self.picking, self.frame.store().cloned()) else {
            return;
        };
        let picked: Vec<TemplateKey> = picking.picked.keys().cloned().collect();
        picking.doing = Some(cx.spawn(async move |this, cx| {
            let mut refused = Vec::new();
            for some in picked.chunks(AT_ONCE) {
                let archive = |key: &TemplateKey| ChangeTemplate {
                    name: key.name.clone(),
                    language: Some(key.language.clone()),
                    action: TemplateAction::Archive,
                    others: Vec::new(),
                };
                let asked: Vec<_> = cx.update(|cx| {
                    let asked = some.iter().map(archive);
                    asked
                        .map(|with| run::<ChangeTemplate>(&store, &with, cx))
                        .collect()
                });
                for asked in asked {
                    refused.extend(asked.await);
                }
            }
            this.update(cx, |this, cx| {
                this.picked_done(refused, cx);
                this.show_archived(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Ends picking after something was done, and says what stood in its way.
    fn picked_done(&mut self, refused: Vec<Refusal>, cx: &mut Context<Self>) {
        self.stop_picking(cx);
        let first = refused.into_iter().next();
        self.refused = first.map(|refusal| refusal.why.into());
    }

    fn show_archived(&mut self, cx: &mut Context<Self>) {
        let state = TemplateState::Archived;
        let archived = FilterValue {
            key: state_name(state).to_lowercase().into(),
            words: state_name(state).into(),
            count: 0,
        };
        let picked = Some(Picked::Values(vec![archived]));
        self.filters
            .update(cx, |filters, cx| filters.pick("state", picked, cx));
    }

    fn delete_picked(&mut self, cx: &mut Context<Self>) {
        self.close_question(cx);
        let (Some(picking), Some(store)) = (&mut self.picking, self.frame.store()) else {
            return;
        };
        // The other languages of a name stay.
        let mut by_language: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for key in picking.picked.keys() {
            let names = by_language.entry(&key.language).or_default();
            names.push(key.name.clone());
        }
        let mut asked = Vec::new();
        for (language, names) in by_language {
            let with = DeleteTemplate {
                names,
                language: Some(language.to_string()),
                ..DeleteTemplate::default()
            };
            asked.push(run::<DeleteTemplate>(store, &with, cx));
        }
        picking.doing = Some(cx.spawn(async move |this, cx| {
            let mut refused = Vec::new();
            for asked in asked {
                refused.extend(asked.await);
            }
            this.update(cx, |this, cx| {
                this.picked_done(refused, cx);
                this.read(false, cx);
            })
            .ok();
        }));
    }
}
