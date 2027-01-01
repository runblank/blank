//! Making and changing a campaign.

pub mod audience;
pub mod chosen;
pub mod columns;
pub mod moment;
pub mod people_words;
pub mod value_field;
pub mod values;
pub mod written;

use blank_protocol::whatsapp::Number;
use gpui::{App, Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{CampaignStart, Frame, PlaceView};

/// The form of a campaign.
pub struct CampaignForm;

impl CampaignForm {
    pub fn new(_start: CampaignStart, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

/// The numbers of the business.
fn numbers<'a>(frame: &Frame, cx: &'a App) -> &'a [Number] {
    let store = frame.store().map(|store| store.read(cx));
    let standing = store.and_then(|store| store.whatsapp());
    standing.map_or(&[], |standing| standing.numbers.as_slice())
}

/// The name of the number a campaign goes out from until somebody chooses another.
fn first_number(frame: &Frame, cx: &App) -> String {
    let first = numbers(frame, cx).first();
    first.map_or_else(String::new, |number| number.name.clone())
}

impl PlaceView for CampaignForm {}

impl Render for CampaignForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
