//! The calendar with a time under it, in which an action gets another time.

use blank_theme::ActiveTheme;
use blank_ui::{
    Button, Calendar, CalendarEvent, TextInput, TextInputEvent, date_picker, field_box,
};
use gpui::{
    BoxShadow, Context, Entity, EventEmitter, Focusable, MouseDownEvent, Pixels, Point, Render,
    Subscription, Window, div, prelude::*, px,
};

use crate::{
    action_time::{ActionClock, typed_time},
    actions::Dismiss,
    cloud_time::LocalDay,
    whatsapp::parts::popup_frame,
};

/// What the person did with the calendar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChangeTimeEvent {
    /// Save was pressed. Carries the new time, in seconds since 1970.
    Saved(i64),
    /// It was left without saving, by a press at this place or with a key.
    Left(Option<Point<Pixels>>),
}

/// The day and the time of an action while they are changed.
pub struct ChangeTime {
    zone: Option<String>,
    calendar: Entity<Calendar>,
    time: Entity<TextInput>,
    _heard: [Subscription; 2],
}

impl ChangeTime {
    /// Opens on the time the action has now, with the keyboard on its day.
    pub fn new(at: i64, zone: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let clock = ActionClock::now(zone);
        let parts = |day: LocalDay| (day.year, day.month, day.day);
        let (day, today) = (parts(clock.day(at)), parts(clock.today()));
        let calendar = cx.new(|cx| Calendar::new(day, today, cx));
        let time = cx.new(|cx| {
            TextInput::new(window, cx)
                .with_max_length(12)
                .with_tab_stop()
        });
        time.update(cx, |time, cx| time.set_text(clock.time(at), cx));
        let keys = calendar.focus_handle(cx);
        window.focus(&keys, cx);
        let heard = [
            cx.subscribe(&calendar, |this, _, event, cx| match event {
                CalendarEvent::Picked => cx.notify(),
                CalendarEvent::Entered => this.save(cx),
            }),
            cx.subscribe(&time, |this, _, event, cx| match event {
                TextInputEvent::Changed => cx.notify(),
                TextInputEvent::Submitted(_) => this.save(cx),
            }),
        ];
        Self {
            zone: zone.map(str::to_string),
            calendar,
            time,
            _heard: heard,
        }
    }

    /// The moment that is chosen. `None` while the time can't be read or has passed.
    fn chosen(&self, cx: &Context<Self>) -> Option<i64> {
        let time = typed_time(self.time.read(cx).text())?;
        let (year, month, day) = self.calendar.read(cx).day();
        let day = LocalDay { year, month, day };
        let clock = ActionClock::now(self.zone.as_deref());
        let at = clock.moment(day, time)?;
        (!clock.has_passed(at)).then_some(at)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.chosen(cx) {
            cx.emit(ChangeTimeEvent::Saved(at));
        }
    }
}

impl EventEmitter<ChangeTimeEvent> for ChangeTime {}

impl Render for ChangeTime {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let held = self.time.focus_handle(cx).is_focused(window);
        let unread = typed_time(self.time.read(cx).text()).is_none();
        let time = field_box(cx)
            .flex_1()
            .min_w_0()
            .when(held, |this| {
                this.border_color(colors.focus).shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ])
            })
            .when(unread, |this| this.border_color(colors.bad))
            .child(self.time.clone());
        let save = Button::new("change-time-save", "Save")
            .disabled(self.chosen(cx).is_none())
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        popup_frame(cx)
            .id("change-time")
            .w(px(232.0))
            .pt(px(8.0))
            .px(px(10.0))
            .pb(px(10.0))
            .on_mouse_down_out(cx.listener(|_, event: &MouseDownEvent, _, cx| {
                cx.emit(ChangeTimeEvent::Left(Some(event.position)));
            }))
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| {
                cx.emit(ChangeTimeEvent::Left(None));
            }))
            .on_action(cx.listener(|_, _: &date_picker::Dismiss, _, cx| {
                cx.emit(ChangeTimeEvent::Left(None));
            }))
            .child(self.calendar.clone())
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .mt(px(8.0))
                    .child(time)
                    .child(save),
            )
    }
}
