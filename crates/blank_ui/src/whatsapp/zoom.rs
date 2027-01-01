use gpui::{Pixels, px};

/// The height of the phone at its full size.
pub(super) const PHONE_HEIGHT: f32 = 500.0;

/// How large the phone is drawn: 1 at its full size, less where there is less room. Every
/// size on the phone goes through it, so the whole phone gets smaller and nothing is cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom(f32);

impl Zoom {
    /// The phone at its full size.
    pub const FULL: Zoom = Zoom(1.0);

    /// The largest zoom, up to the full size, at which the phone fits into `height`.
    pub fn to_fit(height: Pixels) -> Self {
        Self((height / px(PHONE_HEIGHT)).clamp(0.1, 1.0))
    }

    /// A size of the phone at this zoom.
    pub fn px(self, size: f32) -> Pixels {
        px(size * self.0)
    }
}
