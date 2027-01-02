pub mod change_time;
pub mod opened;
pub mod parts;

use gpui::{Context, IntoElement, Render, Window, div, prelude::*};

/// The page of the actions that run at a time of their own.
pub struct ScheduledView;

impl ScheduledView {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for ScheduledView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_1().min_h_0().size_full()
    }
}
