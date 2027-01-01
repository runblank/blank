//! A place that has nothing to show yet.

use gpui::{Context, Empty, IntoElement, Render, Window};

use super::PlaceView;

/// Nothing under the name of the place.
pub(super) struct NoPlace;

impl PlaceView for NoPlace {}

impl Render for NoPlace {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
