//! The Insights tab: messages, cost and calls in figures.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, InsightsPart, PlaceView};

/// The figures of all numbers.
pub struct InsightsView;

impl InsightsView {
    pub fn new(_part: InsightsPart, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for InsightsView {}

impl Render for InsightsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
