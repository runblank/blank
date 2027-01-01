//! What is done with the templates that are picked: archiving them, and deleting them after a
//! question.

use blank_protocol::whatsapp::TemplateState;
use blank_ui::Button;
use blank_whatsapp::{
    ChangeTemplate, DeleteTemplate, Function, Refusal, TemplateAction, TemplatePicked, stops,
};
use gpui::{
    AnyElement, ClickEvent, Context, KeyDownEvent, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};

use super::{list::TemplateList, rows::state_name};
use crate::whatsapp::{
    parts::{FilterValue, Picked, popup_frame, pressed_at},
    write::send::did_not_work,
};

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
        let picked = self.all_picked();
        let Some((first, others)) = picked.split_first() else {
            return;
        };
        let with = ChangeTemplate {
            name: first.name.clone(),
            language: Some(first.language.clone()),
            action: TemplateAction::Archive,
            others: others.to_vec(),
        };
        self.do_with_picked::<ChangeTemplate>(&with, picked, Self::show_archived, cx);
    }

    fn all_picked(&self) -> Vec<TemplatePicked> {
        let picking = self.picking.iter();
        let picked = picking.flat_map(|picking| picking.picked.keys());
        picked
            .map(|key| TemplatePicked {
                name: key.name.clone(),
                language: key.language.clone(),
            })
            .collect()
    }

    /// Does something with all that are `picked` and ends picking. When something stands in the
    /// way, nothing was done: it says what, and they stay picked.
    fn do_with_picked<F: Function>(
        &mut self,
        with: &F::With,
        picked: Vec<TemplatePicked>,
        then: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) where
        F::Gives: Send + 'static,
    {
        let (Some(picking), Some(store)) = (&mut self.picking, self.frame.store()) else {
            return;
        };
        let Some(asked) = store.read(cx).whatsapp_do::<F>(with, cx) else {
            return;
        };
        self.refused = None;
        picking.doing = Some(cx.spawn(async move |this, cx| {
            let (done, refused) = match asked.await {
                Ok(done) if done.gave.is_some() => (true, done.refused),
                Ok(done) if stops(&done.refused) => (false, done.refused),
                _ => (false, vec![did_not_work()]),
            };
            this.update(cx, |this, cx| {
                // When it was done, this is what Meta left as it was.
                this.refused = refused.first().map(|refusal| said(refusal, &picked));
                if done {
                    this.stop_picking(cx);
                    then(this, cx);
                } else if let Some(picking) = &mut this.picking {
                    picking.doing = None;
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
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

    /// Deletes them only in the languages that are picked. The others of a name stay.
    fn delete_picked(&mut self, cx: &mut Context<Self>) {
        self.close_question(cx);
        let picked = self.all_picked();
        let with = DeleteTemplate {
            names: Vec::new(),
            language: None,
            picked: picked.clone(),
        };
        let then = |this: &mut Self, cx: &mut Context<Self>| this.read(false, cx);
        self.do_with_picked::<DeleteTemplate>(&with, picked, then, cx);
    }
}

/// What stands in the way, after the name of the template it is about when several are picked.
fn said(refusal: &Refusal, picked: &[TemplatePicked]) -> SharedString {
    let about = match refusal.at.as_deref() {
        Some("name") => Some(0),
        Some(at) => at.split_once('.').and_then(|(list, place)| {
            let place: usize = place.parse().ok()?;
            Some(if list == "others" { place + 1 } else { place })
        }),
        None => None,
    };
    match about.and_then(|place| picked.get(place)) {
        Some(about) if picked.len() > 1 => format!("{}: {}", about.name, refusal.why).into(),
        _ => refusal.why.clone().into(),
    }
}
