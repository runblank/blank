//! The window that sends somebody's contact, and the people of the lists to choose one from.

use blank_core::ListQuery;
use blank_protocol::{
    call,
    whatsapp::{ListOf, MOST_ROWS, PersonFound},
};
use blank_ui::{Button, icons};
use blank_whatsapp::Content;
use gpui::{AnyElement, Context, Entity, EventEmitter, Render, Task, Window, div, prelude::*};

use super::{fields::LineLook, say::SayDialog};
use crate::{
    store::Store,
    whatsapp::parts::{Menu, MenuChoice, MenuEvent, MenuLine},
};

/// Somebody was chosen.
pub struct PersonChosen(pub PersonFound);

/// "Choose from your lists": a button with a menu of everybody who has a phone number.
pub struct PeopleMenu {
    store: Option<Entity<Store>>,
    menu: Entity<Menu>,
    found: Vec<PersonFound>,
    /// The search the people were found with.
    asked: String,
    reading: Option<Task<()>>,
}

impl EventEmitter<PersonChosen> for PeopleMenu {}

impl PeopleMenu {
    pub fn new(store: Option<Entity<Store>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| Menu::new(28.0, window, cx).asking());
        cx.subscribe(&menu, |this, _, MenuEvent::Taken(key), cx| {
            let place = key.parse::<usize>().ok();
            if let Some(person) = place.and_then(|place| this.found.get(place)) {
                cx.emit(PersonChosen(person.clone()));
            }
        })
        .detach();
        cx.observe(&menu, |this, menu, cx| {
            if menu.read(cx).typed(cx) != this.asked {
                this.asked = menu.read(cx).typed(cx).to_string();
                this.read(cx);
            }
        })
        .detach();
        let mut this = Self {
            store,
            menu,
            found: Vec::new(),
            asked: String::new(),
            reading: None,
        };
        this.read(cx);
        this
    }

    /// Finds the people whose name or number holds what is typed.
    fn read(&mut self, cx: &mut Context<Self>) {
        let typed = Some(self.asked.clone()).filter(|typed| !typed.is_empty());
        let asked = ListOf {
            find: ListQuery {
                search: typed,
                ..ListQuery::default()
            },
            from: 0,
            count: MOST_ROWS,
        };
        let store = self.store.as_ref().map(|store| store.read(cx));
        let Some(found) =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppPeople>(asked, cx))
        else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let Ok(found) = found.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.found = found.rows;
                let lines = this.lines();
                this.menu.update(cx, |menu, cx| menu.set_lines(lines, cx));
                cx.notify();
            })
            .ok();
        }));
    }

    fn lines(&self) -> Vec<MenuLine> {
        let people = self.found.iter().enumerate();
        let people = people.map(|(place, person)| {
            MenuChoice::new(place.to_string(), person.person.clone()).more(person.phone.clone())
        });
        people.map(MenuLine::from).collect()
    }
}

impl Render for PeopleMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = Button::new("choose-from-lists", "Choose from your lists")
            .plain()
            .icon(icons::SEARCH)
            .on_click(cx.listener(|this, click, window, cx| {
                let lines = this.lines();
                this.menu
                    .update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
            }));
        div().relative().flex().child(open).child(self.menu.clone())
    }
}

impl SayDialog {
    /// The fields of somebody's contact.
    pub(super) fn contact(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let people = match &self.people {
            Some(people) => people.clone(),
            None => {
                let store = self.store().cloned();
                let people = cx.new(|cx| PeopleMenu::new(store, window, cx));
                cx.subscribe(&people, Self::person_chosen).detach();
                self.people.insert(people).clone()
            }
        };
        let plain = LineLook::default();
        vec![
            people.into_any_element(),
            self.cell("Name", "name", plain, window, cx)
                .into_any_element(),
            self.cell("Phone", "phone", plain, window, cx)
                .into_any_element(),
            self.cell("Email", "email", plain, window, cx)
                .optional()
                .into_any_element(),
            self.cell("Company", "company", plain, window, cx)
                .optional()
                .into_any_element(),
        ]
    }

    fn person_chosen(
        &mut self,
        _: Entity<PeopleMenu>,
        chosen: &PersonChosen,
        cx: &mut Context<Self>,
    ) {
        if let Content::Contact(contact) = &mut self.written.content {
            contact.name = chosen.0.person.clone();
            contact.phone = chosen.0.phone.clone();
            contact.company.clear();
            self.fill_again(cx);
        }
    }
}
