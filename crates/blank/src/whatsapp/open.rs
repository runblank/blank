//! The view of each place.

use std::rc::Rc;

use gpui::{App, prelude::*};

use super::frame::AnyPlace;
use super::{Frame, Place, empty::NoPlace};

/// Makes the view of a place.
pub(super) fn view_of(_place: &Place, _frame: Frame, cx: &mut App) -> Rc<dyn AnyPlace> {
    Rc::new(cx.new(|_| NoPlace))
}
