//! Putting the template of a panel into a group.

use blank_protocol::{Nothing, call, whatsapp::TemplateGroup};
use blank_whatsapp::SaveTemplateGroup;
use gpui::{ClickEvent, Context, Window};

use super::{TemplatePanel, actions::key_of};
use crate::whatsapp::{
    Place,
    parts::{MenuChoice, MenuLine},
};

/// The key of the choice for a new group. Every other key is a group with `IN` before it.
const NEW: &str = "new-group";
const IN: &str = "in:";

impl TemplatePanel {
    /// Offers the groups there are, in the place of the menu that asked for them.
    pub(super) fn offer_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(groups) = store
            .and_then(|store| store.whatsapp_ask::<call::WhatsAppTemplateGroups>(Nothing {}, cx))
        else {
            return;
        };
        self.offering = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(groups) = groups.await else {
                tracing::warn!("the groups of templates could not be read");
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let choice = |group: &TemplateGroup| {
                    let key = format!("{IN}{}", group.name);
                    MenuLine::from(MenuChoice::new(key, group.name.clone()))
                };
                let mut lines: Vec<MenuLine> = groups.iter().map(choice).collect();
                if !lines.is_empty() {
                    lines.push(MenuLine::Separator);
                }
                lines.push(MenuChoice::new(NEW, "New group").into());
                this.groups = groups;
                if let Some(menu) = &this.menu {
                    let click = ClickEvent::default();
                    menu.update(cx, |menu, cx| menu.toggle(lines, &click, window, cx));
                }
            })
            .ok();
        }));
    }

    /// Puts the template into the group that was taken, and shows that group.
    pub(super) fn add_to_group(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == NEW {
            let place = Place::TemplateGroupForm {
                group: None,
                templates: self.found.iter().map(key_of).collect(),
            };
            self.frame.open(place, cx);
            return;
        }
        let name = key.strip_prefix(IN);
        let mut groups = self.groups.iter();
        let group = groups.find(|group| Some(group.name.as_str()) == name);
        let (Some(group), Some(found)) = (group, &self.found) else {
            return;
        };
        let inside = group.templates.iter().map(|(of, _)| of.name.clone());
        let mut templates: Vec<String> = inside.collect();
        // Another language of it may be in there already.
        if !templates.contains(&found.template.name) {
            templates.push(found.template.name.clone());
        }
        let with = SaveTemplateGroup {
            name: group.name.clone(),
            note: group.about.clone(),
            templates,
            was: Some(group.name.clone()),
        };
        let name = group.name.clone();
        self.run::<SaveTemplateGroup>(with, cx, |this, cx| {
            this.frame.open(Place::TemplateGroup { name }, cx);
        });
    }
}
