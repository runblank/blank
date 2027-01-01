//! Starting a chat with somebody from the lists or by number.

use std::rc::Rc;

use blank_core::ListQuery;
use blank_protocol::{call, whatsapp::ListOf};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription, Task, Window,
    div, prelude::*, px,
};

use super::{People, PeopleEvent, Person};
use crate::{
    store::Store,
    whatsapp::{Frame, Place, PlaceView, parts::dialog::over_window},
};

/// The window that starts a chat.
pub struct NewChat {
    frame: Frame,
    /// Everyone to choose from. It needs a window, so it is made when it is first drawn.
    people: Option<(Entity<People>, Vec<Subscription>)>,
    reading: Option<Task<()>>,
}

impl NewChat {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            people: None,
            reading: None,
        }
    }

    fn make(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<People>, Vec<Subscription>) {
        let people = cx.new(|cx| People::new(window, cx));
        window.focus(&people.focus_handle(cx), cx);
        let chosen = cx.subscribe(&people, |this, _, event, cx| match event {
            PeopleEvent::Changed => this.read(cx),
            PeopleEvent::Chosen(somebody) => {
                this.frame.open(Place::ChatWith(somebody.clone()), cx);
            }
            PeopleEvent::NewGroup => this.frame.open(Place::GroupForm { group: None }, cx),
            PeopleEvent::Close => this.frame.close_dialog(cx),
        });
        let mut heard = vec![chosen];
        if let Some(store) = self.frame.store().cloned() {
            take_numbers(&people, &store, cx);
            let people = people.clone();
            heard.push(cx.observe(&store, move |_, store, cx| {
                take_numbers(&people, &store, cx);
            }));
        }
        (people, heard)
    }

    /// Reads the page of people that shows.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (Some((people, _)), Some(store)) = (&self.people, self.frame.store()) else {
            return;
        };
        let people = people.clone();
        let words = people.read(cx).words(cx);
        let (from, count) = people.read(cx).shown(cx);
        let find = ListQuery {
            search: (!words.is_empty()).then_some(words),
            ..ListQuery::default()
        };
        let asked = ListOf { find, from, count };
        let Some(asked) = store
            .read(cx)
            .whatsapp_ask::<call::WhatsAppPeople>(asked, cx)
        else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let Ok(found) = asked.await else {
                return;
            };
            let rows = found.rows.into_iter().map(|one| Person {
                name: one.person.into(),
                phone: one.phone.into(),
                lists: one.lists,
            });
            let rows = rows.collect();
            this.update(cx, |this, cx| {
                let gone = people.update(cx, |people, cx| {
                    people.set_people(rows, found.total, found.all, cx)
                });
                if gone {
                    this.read(cx);
                }
            })
            .ok();
        }));
    }
}

/// Hands on the numbers of the business, which may come later than the window.
fn take_numbers(people: &Entity<People>, store: &Entity<Store>, cx: &mut App) {
    let standing = store.read(cx).whatsapp().into_iter();
    let numbers = standing.flat_map(|standing| &standing.numbers);
    let numbers = numbers.map(|number| number.name.clone()).collect();
    people.update(cx, |people, cx| people.set_numbers(numbers, cx));
}

impl PlaceView for NewChat {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let (people, _) = self.people.as_ref()?;
        Some(people.focus_handle(cx))
    }
}

impl Render for NewChat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.people.is_none() {
            self.people = Some(self.make(window, cx));
            self.read(cx);
        }
        let people = self.people.as_ref().map(|(people, _)| people.clone());
        let frame = self.frame.clone();
        let close = Rc::new(move |_: &mut Window, cx: &mut App| frame.close_dialog(cx));
        let high = window.viewport_size().height - px(16.0);
        let held = div()
            .id("new-chat")
            .occlude()
            .flex()
            .max_h(high)
            .children(people);
        over_window(held, close, window, cx)
    }
}
