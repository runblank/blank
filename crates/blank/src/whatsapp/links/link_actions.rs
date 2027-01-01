//! What can be done with the link of a side panel: its buttons and the menu under the dots.

use blank_protocol::whatsapp::Opens;
use blank_ui::{Button, icons, sizes::CONTROL_HEIGHT};
use blank_whatsapp::{LinkKind, RemoveLink};
use gpui::{ClickEvent, Context, Entity, Window, div, prelude::*};

use super::{
    code::{SavedAs, save_code},
    link::LinkPanel,
};
use crate::whatsapp::{
    Place,
    parts::{Menu, MenuChoice, MenuEvent, SidePanel},
    write::send::{did_not_work, run},
};

impl LinkPanel {
    fn save(&mut self, kind: SavedAs, cx: &mut Context<Self>) {
        let Some((link, Some(code))) = &self.link else {
            return;
        };
        let saved = save_code(code.clone(), &link.name, kind, cx);
        self.refused = None;
        self.doing = Some(cx.spawn(async move |this, cx| {
            let saved = saved.await;
            this.update(cx, |this, cx| {
                this.doing = None;
                this.refused = (!saved).then(|| did_not_work().why.into());
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(super) fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let asked = self.name.clone();
        let with = RemoveLink {
            kind: LinkKind::Link,
            name: asked.clone(),
        };
        let run = run::<RemoveLink>(store, &with, cx);
        self.refused = None;
        self.doing = Some(cx.spawn(async move |this, cx| {
            let refused = run.await.into_iter().next();
            this.update(cx, |this, cx| {
                this.doing = None;
                cx.notify();
                // Another link may show by now.
                if this.name == asked {
                    match refused {
                        None => this.frame.close_side(cx),
                        Some(refusal) => this.refused = Some(refusal.why.into()),
                    }
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// The menu under the dots.
    fn menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Menu> {
        if let Some((menu, _)) = &self.menu {
            return menu.clone();
        }
        let menu = cx.new(|cx| Menu::new(CONTROL_HEIGHT, window, cx));
        let taken = cx.subscribe_in(&menu, window, |this, _, _: &MenuEvent, window, cx| {
            this.ask_to_delete(window, cx);
        });
        self.menu = Some((menu.clone(), taken));
        menu
    }

    fn open_menu(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((menu, _)) = &self.menu {
            let lines = vec![MenuChoice::new("delete", "Delete").dangerous().into()];
            menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
        }
    }

    /// Says what becomes of the link, because it stands on paper that can't be called back.
    fn ask_to_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = match &self.link {
            Some((link, _)) if link.opens == Opens::Call => {
                "The link leaves your list, but it keeps working. Anyone who has it can still \
                 call the number."
            }
            _ => "Anyone who opens this link or scans its code will see that it has expired.",
        };
        self.question.update(cx, |question, cx| {
            question.ask(words, "Delete link", window, cx);
        });
    }

    /// Adds the buttons to the panel.
    pub(super) fn actions(
        &mut self,
        panel: SidePanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SidePanel {
        let menu = self.menu(window, cx);
        let busy = self.doing.is_some();
        let has_code = self.link.as_ref().is_some_and(|(_, code)| code.is_some());
        let link = Some(self.name.clone());
        let edit = self
            .frame
            .opens("link-edit", "Edit", Place::LinkForm { link });
        let save = |id, words, kind| {
            let button = Button::new(id, words).plain().icon(icons::DOWNLOAD);
            let button = button.disabled(busy || !has_code);
            button.on_click(cx.listener(move |this: &mut Self, _, _, cx| this.save(kind, cx)))
        };
        let more = Button::new("link-more", "")
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .disabled(busy)
            .on_click(cx.listener(|this, click, window, cx| this.open_menu(click, window, cx)));
        let more = div().relative().child(more).child(menu);
        panel
            .action(edit.plain().disabled(busy))
            .action(save("link-svg", "SVG", SavedAs::Svg))
            .action(save("link-png", "PNG", SavedAs::Png))
            .action(more.child(self.question.clone()))
    }
}
