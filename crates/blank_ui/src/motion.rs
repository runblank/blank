//! Shared motion for Blank: short, calm moves that show what changed.
//!
//! Every piece here follows [`App::reduce_motion`](gpui::App::reduce_motion).
//! The speeds below are the only times a piece uses, and every moving thing
//! follows the same curve, [`ease`].

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Styled, Window, point, px,
};

/// Time for menus, choices and small things that appear.
pub const QUICK: Duration = Duration::from_millis(120);
/// Time for a record, Settings, or a window part that opens.
pub const OPEN: Duration = Duration::from_millis(180);
/// Time for anything that goes away.
pub const CLOSE: Duration = Duration::from_millis(120);
/// Time for a row, card or marker going to a new place, or room made or closed.
pub const GLIDE: Duration = Duration::from_millis(220);
/// Time for numbers counting and charts growing.
pub const COUNT: Duration = Duration::from_millis(280);
/// Time for the soft colour that marks a new row.
pub const LIT: Duration = Duration::from_millis(900);

/// The one curve every motion follows: quick at the start, soft at the end.
///
/// It matches the CSS curve `cubic-bezier(0.23, 1, 0.32, 1)`.
pub fn ease(progress: f32) -> f32 {
    let target = progress.clamp(0.0, 1.0);
    if target <= 0.0 {
        return 0.0;
    }
    if target >= 1.0 {
        return 1.0;
    }

    // Solve the curve's x coordinate for `target`, then read its y.
    let mut low = 0.0_f32;
    let mut high = 1.0_f32;
    let mut t = target;
    for _ in 0..20 {
        t = (low + high) * 0.5;
        let x = bezier(t, 0.23, 0.32);
        if x < target {
            low = t;
        } else {
            high = t;
        }
    }
    bezier(t, 1.0, 1.0)
}

/// One coordinate of a cubic Bezier curve at `t`, with fixed end points 0 and 1.
fn bezier(t: f32, first_handle: f32, second_handle: f32) -> f32 {
    let from_end = 1.0 - t;
    3.0 * from_end * from_end * t * first_handle
        + 3.0 * from_end * t * t * second_handle
        + t * t * t
}

/// How far a small slide moves, in points.
const SLIDE_DISTANCE: f32 = 8.0;

/// Which side an element slides from when it appears, or toward when it leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    /// Fade only, with no slide.
    #[default]
    None,
    /// From or toward the right.
    Right,
    /// From or toward the left.
    Left,
    /// From or toward the top.
    Above,
    /// From or toward the bottom.
    Below,
}

impl Side {
    /// The offset toward this side by `amount` points.
    pub(crate) fn offset(self, amount: f32) -> Point<Pixels> {
        match self {
            Side::None => point(px(0.0), px(0.0)),
            Side::Right => point(px(amount), px(0.0)),
            Side::Left => point(px(-amount), px(0.0)),
            Side::Above => point(px(0.0), px(-amount)),
            Side::Below => point(px(0.0), px(amount)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_has_exact_ends_and_rises_fast_then_slows() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert!(ease(0.2) > 0.6);
        let mut previous = 0.0;
        for step in 1..=100 {
            let value = ease(step as f32 / 100.0);
            assert!(value >= previous, "ease must not fall back at {step}");
            previous = value;
        }
    }
}
