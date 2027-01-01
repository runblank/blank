//! What a place of WhatsApp tells the frame around it.

use gpui::Render;

/// A place of WhatsApp as its frame sees it. Every method has an answer that suits a place
/// with nothing of its own to say.
pub trait PlaceView: Render + Sized {}
