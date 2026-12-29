//! The room a view has on screen.

use std::{cell::Cell, rc::Rc};

use gpui::{AnyElement, Bounds, Pixels, WeakEntity, Window, canvas, prelude::*};

/// The room a view has: its own width and height once drawn, or the window's before it is
/// drawn. A view inside a pane measures its own room, not the whole window's.
#[derive(Clone, Default)]
pub struct Room {
    size: Rc<Cell<Option<(f32, f32)>>>,
}

impl Room {
    /// A room that has not been measured yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `width` and `height` as the room, saying whether they changed.
    pub fn fit(&self, width: f32, height: f32) -> bool {
        if self.size.get() == Some((width, height)) {
            return false;
        }
        self.size.set(Some((width, height)));
        true
    }

    /// The width of the room, or the window's width before the first drawing.
    pub fn width(&self, window: &Window) -> f32 {
        self.size
            .get()
            .map(|(width, _)| width)
            .unwrap_or_else(|| f32::from(window.viewport_size().width))
    }

    /// The height of the room, or the window's height before the first drawing.
    pub fn height(&self, window: &Window) -> f32 {
        self.size
            .get()
            .map(|(_, height)| height)
            .unwrap_or_else(|| f32::from(window.viewport_size().height))
    }

    /// A transparent layer covering the view that records the room it is given and asks
    /// the view to draw again when the room changes.
    pub fn probe<E: 'static>(&self, entity: WeakEntity<E>) -> AnyElement {
        let room = self.clone();
        canvas(
            move |bounds: Bounds<Pixels>, _window, cx| {
                if room.fit(f32::from(bounds.size.width), f32::from(bounds.size.height)) {
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }
}
