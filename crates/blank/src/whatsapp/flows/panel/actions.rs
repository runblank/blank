//! What can be done with the flow of a panel: its buttons and the menu under the dots.

use blank_protocol::whatsapp::{FlowFound, FlowState};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons, sizes::CONTROL_HEIGHT};
use blank_whatsapp::{Function, PublishFlow, RemoveFlow};
use gpui::{App, ClickEvent, Context, Div, Entity, Window, div, prelude::*, px};

use super::FlowPanel;
use crate::whatsapp::{
    Place, TemplateStart,
    flows::can_publish,
    parts::{Menu, MenuChoice, MenuEvent, SidePanel},
    write::send::run,
};

/// Whether the flow is published from its panel: the form, where the others are, can't open it.
fn publishes_here(found: &FlowFound) -> bool {
    found.state == FlowState::Draft && found.fixed
}

impl FlowPanel {
    /// Why `Publish` is greyed, under the buttons.
    pub(super) fn why_not_yet(&self, found: &FlowFound, cx: &App) -> Option<Div> {
        let waits = publishes_here(found) && !can_publish(&self.frame, cx);
        waits.then(|| {
            div()
                .flex_none()
                .pt(px(8.0))
                .px(px(20.0))
                .text_meta()
                .text_color(cx.theme().colors.soft)
                .child("Meta has to verify your business first.")
        })
    }

    /// Adds the buttons to the panel, with the menu after the last one.
    pub(super) fn actions(
        &self,
        found: &FlowFound,
        mut panel: SidePanel,
        menu: Entity<Menu>,
        cx: &mut Context<Self>,
    ) -> SidePanel {
        let name = &found.flow.name;
        let opens = |id, words, place| self.frame.opens(id, words, place).plain();
        if found.state == FlowState::Published {
            let start = TemplateStart::Flow(name.clone());
            let template = Place::TemplateForm { start };
            panel = panel.action(opens("flow-template", "Create template", template));
        }
        let deprecated = found.state == FlowState::Deprecated;
        // One that was made elsewhere can have more in it than Blank knows.
        if !deprecated && !found.fixed && found.state != FlowState::Stopped {
            let flow = Some(name.clone());
            panel = panel.action(opens("flow-edit", "Edit", Place::FlowForm { flow }));
        }
        if publishes_here(found) {
            let publish = Button::new("flow-publish", "Publish")
                .plain()
                .disabled(self.doing.is_some() || !can_publish(&self.frame, cx))
                .on_click(cx.listener(|this, _, _, cx| this.publish(cx)));
            panel = panel.action(publish);
        }
        let copy = Place::CopyFlow { flow: name.clone() };
        panel = panel.action(opens("flow-copy", "Duplicate", copy));
        if deprecated {
            return panel;
        }
        let more = Button::new("flow-more", "")
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .disabled(self.doing.is_some())
            .on_click(cx.listener(|this, click, window, cx| this.open_menu(click, window, cx)));
        // It stands in one line with the others, a little into the room at their right.
        let more = div().relative().mr(px(-6.0)).child(more);
        panel.action(more.child(menu))
    }

    /// The menu under the dots. It needs a window, so it is made when it is first drawn.
    pub(super) fn menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Menu> {
        if let Some(menu) = &self.menu {
            return menu.clone();
        }
        let menu = cx.new(|cx| Menu::new(CONTROL_HEIGHT, window, cx));
        self._heard = Some(cx.subscribe(&menu, |this, _, _: &MenuEvent, cx| this.remove(cx)));
        self.menu = Some(menu.clone());
        menu
    }

    fn open_menu(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(menu), Some(found)) = (&self.menu, &self.found) else {
            return;
        };
        let remove = match found.state {
            FlowState::Draft => "Delete",
            _ => "Deprecate",
        };
        let lines = vec![MenuChoice::new("remove", remove).dangerous().into()];
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
    }

    /// Publishes it the way it stands at Meta.
    fn publish(&mut self, cx: &mut Context<Self>) {
        let Some(found) = &self.found else {
            return;
        };
        let name = found.flow.name.clone();
        self.run::<PublishFlow>(&PublishFlow { name }, false, cx);
    }

    /// Deletes a draft, and lets nobody open a published flow anymore.
    fn remove(&mut self, cx: &mut Context<Self>) {
        let Some(found) = &self.found else {
            return;
        };
        let name = found.flow.name.clone();
        let goes = found.state == FlowState::Draft;
        self.run::<RemoveFlow>(&RemoveFlow { name }, goes, cx);
    }

    /// Does something with the flow. The panel closes after it when the flow `goes`.
    fn run<F: Function>(&mut self, with: &F::With, goes: bool, cx: &mut Context<Self>)
    where
        F::Gives: Send + 'static,
    {
        let (Some(store), Some(found)) = (self.frame.store(), &self.found) else {
            return;
        };
        let name = found.flow.name.clone();
        let run = run::<F>(store, with, cx);
        self.refused = None;
        self.doing = Some(cx.spawn(async move |this, cx| {
            let refused = run.await;
            this.update(cx, |this, cx| {
                this.doing = None;
                cx.notify();
                // Another flow may show by now.
                if this.flow != name {
                    return;
                }
                match refused.into_iter().next() {
                    Some(refusal) => this.refused = Some(refusal.why.into()),
                    None if goes => this.frame.close_side(cx),
                    None => this.read(cx),
                }
            })
            .ok();
        }));
        cx.notify();
    }
}
