//! What can be done with the template of a panel: its buttons and the menu under the dots.

use blank_protocol::whatsapp::{TemplateFound, TemplateState};
use blank_ui::{Button, icons, sizes::CONTROL_HEIGHT};
use blank_whatsapp::{ChangeTemplate, DeleteTemplate, Function, TemplateAction};
use gpui::{App, ClickEvent, Context, Entity, Window, div, prelude::*};

use super::TemplatePanel;
use crate::whatsapp::{
    CampaignStart, Place, TemplateKey, TemplateStart,
    parts::{Menu, MenuChoice, MenuEvent, MenuLine, SidePanel, Trouble},
    templates::picking::can_archive,
    write::send::run,
};

/// The name and the language of a template.
pub(super) fn key_of(found: &TemplateFound) -> TemplateKey {
    TemplateKey {
        name: found.template.name.clone(),
        language: found.template.language.clone(),
    }
}

impl TemplatePanel {
    /// Adds the buttons to the panel, with the menu after the last one.
    pub(super) fn actions(
        &self,
        found: &TemplateFound,
        mut panel: SidePanel,
        menu: Entity<Menu>,
        cx: &mut Context<Self>,
    ) -> SidePanel {
        let key = key_of(found);
        let busy = self.doing.is_some();
        let opens = |id, words, place| self.frame.opens(id, words, place).plain();
        if found.state == TemplateState::Active {
            let start = CampaignStart::Template(key.clone());
            let campaign = opens(
                "template-campaign",
                "New campaign",
                Place::CampaignForm { start },
            );
            panel = panel.action(campaign.disabled(self.is_stopped(cx)));
        }
        match found.state {
            TemplateState::Archived => {
                let back = Button::new("template-unarchive", "Unarchive").plain();
                let back = back.working(busy).on_click(cx.listener(|this, _, _, cx| {
                    this.change(TemplateAction::Unarchive, cx);
                }));
                panel = panel.action(back);
            }
            TemplateState::InReview | TemplateState::Disabled => {}
            _ => {
                let start = TemplateStart::Edit(key.clone());
                let edit = opens("template-edit", "Edit", Place::TemplateForm { start });
                panel = panel.action(edit.disabled(found.edit_lock.is_some()));
            }
        }
        let start = TemplateStart::Copy(key);
        let copy = opens("template-copy", "Duplicate", Place::TemplateForm { start });
        let more = Button::new("template-more", "")
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .disabled(busy)
            .on_click(cx.listener(|this, click, window, cx| this.open_menu(click, window, cx)));
        panel
            .action(copy.disabled(self.is_full))
            .action(div().relative().child(more).child(menu))
    }

    /// Whether Meta lets no campaign go out now.
    fn is_stopped(&self, cx: &App) -> bool {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        standing.and_then(Trouble::of_account).is_some()
    }

    /// The menu under the dots. It needs a window, so it is made when it is first drawn.
    pub(super) fn menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Menu> {
        if let Some(menu) = &self.menu {
            return menu.clone();
        }
        let menu = cx.new(|cx| Menu::new(CONTROL_HEIGHT, window, cx));
        self._heard = Some(
            cx.subscribe_in(&menu, window, |this, _, event, window, cx| {
                let MenuEvent::Taken(key) = event;
                this.taken(key, window, cx);
            }),
        );
        self.menu = Some(menu.clone());
        menu
    }

    fn open_menu(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(menu), Some(found)) = (&self.menu, &self.found) else {
            return;
        };
        let group = match &found.group {
            Some(group) => MenuChoice::new("open-group", format!("Open {group}")),
            None => MenuChoice::new("add-to-group", "Add to a group"),
        };
        let mut lines: Vec<MenuLine> = vec![
            MenuChoice::new("compare", "Compare").into(),
            group.into(),
            MenuLine::Separator,
        ];
        let disabled = found.state == TemplateState::Disabled;
        if !disabled && found.state != TemplateState::Archived {
            let archive = MenuChoice::new("archive", "Archive");
            lines.push(archive.disabled(!can_archive(found.state)).into());
        }
        let delete = MenuChoice::new("delete", "Delete").dangerous();
        lines.push(delete.disabled(disabled).into());
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
    }

    fn taken(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = &self.found else {
            return;
        };
        let template = key_of(found);
        match key {
            "compare" => {
                let first = Some(template);
                let place = Place::CompareTemplates {
                    first,
                    second: None,
                };
                self.frame.open(place, cx);
            }
            "open-group" => {
                if let Some(name) = found.group.clone() {
                    self.frame.open(Place::TemplateGroup { name }, cx);
                }
            }
            "add-to-group" => self.offer_groups(window, cx),
            "archive" => self.change(TemplateAction::Archive, cx),
            "delete" => self.delete(template, cx),
            group => self.add_to_group(group, cx),
        }
    }

    /// Changes how the template stands at Meta.
    fn change(&mut self, action: TemplateAction, cx: &mut Context<Self>) {
        let Some(found) = &self.found else {
            return;
        };
        let with = ChangeTemplate {
            name: found.template.name.clone(),
            language: Some(found.template.language.clone()),
            action,
            others: Vec::new(),
        };
        self.run::<ChangeTemplate>(with, cx, |_, _| {});
    }

    fn delete(&mut self, template: TemplateKey, cx: &mut Context<Self>) {
        // The other languages of the name stay.
        let with = DeleteTemplate {
            names: vec![template.name],
            language: Some(template.language),
            ..DeleteTemplate::default()
        };
        self.run::<DeleteTemplate>(with, cx, |this, cx| {
            this.frame.close_side(cx);
        });
    }

    /// Runs a function, and shows what stood in its way when it wasn't done.
    pub(super) fn run<F: Function>(
        &mut self,
        with: F::With,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) where
        F::Gives: Send + 'static,
    {
        let Some(store) = self.frame.store() else {
            return;
        };
        let run = run::<F>(store, &with, cx);
        let asked = self.template.clone();
        self.refused = None;
        self.doing = Some(cx.spawn(async move |this, cx| {
            let refused = run.await;
            this.update(cx, |this, cx| {
                this.doing = None;
                cx.notify();
                // Another template may show by now.
                if this.template != asked {
                    return;
                }
                match refused.into_iter().next() {
                    None => done(this, cx),
                    Some(refusal) => this.refused = Some(refusal.why.into()),
                }
            })
            .ok();
        }));
        cx.notify();
    }
}
