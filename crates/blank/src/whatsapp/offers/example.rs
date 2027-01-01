//! The phone beside the settings of offers: the newest offer of the business, with what Meta
//! may change in it.

use std::sync::Arc;

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::{
    call,
    whatsapp::{ListOf, TemplateOf},
};
use blank_ui::whatsapp::{Said, with_samples};
use blank_whatsapp::{Category, Header, OfferChanges, SentTemplate, Template};
use gpui::{
    Context, Entity, ImageSource, IntoElement, Render, RenderImage, Subscription, Task, Window,
    prelude::*,
};
use image::{Frame as Dots, RgbaImage};

use super::changed::changed;
use crate::whatsapp::{
    Frame,
    chats::Files,
    links::one::read_shown_name,
    parts::{phone, phone_side},
};

/// Among how many of the newest offers Blank looks for one with a picture.
const LOOKED_AT: u64 = 10;

/// The most of a message that is shown, when it has more than one paragraph.
const LONGEST: usize = 120;

/// How strong the colors of the picture are, how light it is, and how far its darks and lights
/// stand apart, as it is and after Meta's filter. The first one is drawn a little dull, so that
/// the difference can be seen.
const AS_IT_IS: [f32; 3] = [0.72, 0.94, 1.0];
const FILTERED: [f32; 3] = [1.15, 1.05, 1.04];

/// The phone with an offer in it.
pub struct Example {
    files: Entity<Files>,
    business: String,
    website: Option<String>,
    changes: OfferChanges,
    offer: Option<SentTemplate>,
    /// Its picture as it is and after Meta's filter.
    pictures: Option<[Arc<RenderImage>; 2]>,
    _reading: [Option<Task<()>>; 2],
    _heard: [Subscription; 2],
}

impl Example {
    pub fn new(frame: &Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let naming = read_shown_name(frame, None, cx, |this: &mut Self, business, cx| {
            this.business = business;
            cx.notify();
        });
        let fetched = cx.observe(&files, |this, _, cx| this.color(cx));
        let left = cx.on_release(|this, cx| {
            for picture in this.pictures.take().into_iter().flatten() {
                cx.drop_image(picture, None);
            }
        });
        Self {
            files,
            business: String::new(),
            website: None,
            changes: OfferChanges::default(),
            offer: None,
            pictures: None,
            _reading: [naming, read_newest(frame, cx)],
            _heard: [fetched, left],
        }
    }

    /// Takes what Meta may change, and the website of the business.
    pub fn show(&mut self, changes: OfferChanges, website: Option<String>, cx: &mut Context<Self>) {
        if self.changes != changes || self.website != website {
            (self.changes, self.website) = (changes, website);
            cx.notify();
        }
    }

    /// Colors the picture both ways, once it is here.
    fn color(&mut self, cx: &mut Context<Self>) {
        let file = self.offer.as_ref().and_then(|offer| offer.header.file());
        let picture = file.and_then(|file| Files::picture(&self.files, file, cx));
        if let (None, Some(ImageSource::Render(picture))) = (&self.pictures, picture) {
            let colored = |how| Some(Arc::new(colored(&picture, how)?));
            self.pictures = colored(AS_IT_IS).zip(colored(FILTERED)).map(Into::into);
            cx.notify();
        }
    }
}

/// Reads the newest offer that has a picture, or else the newest one.
fn read_newest(frame: &Frame, cx: &mut Context<Example>) -> Option<Task<()>> {
    let store = frame.store()?.clone();
    let only = |column: &str, value: &str| Filter {
        column: column.to_string(),
        keep: vec![value.to_string()],
        from: None,
        to: None,
    };
    let newest = ListOf {
        find: ListQuery {
            sort: Some(SortBy {
                column: "edited_at".to_string(),
                descending: true,
            }),
            search: None,
            filters: vec![
                only("category", Category::Marketing.name()),
                only("state", "active"),
            ],
        },
        from: 0,
        count: LOOKED_AT,
    };
    let asked = store
        .read(cx)
        .whatsapp_ask::<call::WhatsAppTemplates>(newest, cx)?;
    Some(cx.spawn(async move |this, cx| {
        let mut shown: Option<Template> = None;
        for line in asked.await.map(|page| page.list.rows).unwrap_or_default() {
            let of = TemplateOf {
                name: line.name,
                language: line.language,
            };
            let asked = store.read_with(cx, |store, cx| {
                store.whatsapp_ask::<call::WhatsAppTemplate>(of, cx)
            });
            let Some(asked) = asked else {
                break;
            };
            let Ok(Some(found)) = asked.await else {
                continue;
            };
            let has_picture = matches!(found.template.header, Header::Image { .. });
            if has_picture || shown.is_none() {
                shown = Some(found.template);
            }
            if has_picture {
                break;
            }
        }
        this.update(cx, |this, cx| {
            this.offer = shown.as_ref().map(with_samples).map(shortened);
            this.color(cx);
            cx.notify();
        })
        .ok();
    }))
}

/// An offer with only its first paragraphs, so that there is room on the phone for everything
/// Meta adds.
fn shortened(mut offer: SentTemplate) -> SentTemplate {
    let ends = offer.body.match_indices("\n\n").map(|(at, _)| at);
    if let Some(end) = ends.take_while(|end| *end <= LONGEST).last() {
        offer.body.truncate(end);
    }
    offer
}

/// A picture with other colors.
fn colored(picture: &RenderImage, [strong, light, apart]: [f32; 3]) -> Option<RenderImage> {
    let size = picture.size(0);
    let mut dots = picture.as_bytes(0)?.to_vec();
    for dot in dots.as_chunks_mut::<4>().0 {
        // GPUI has blue first.
        let [blue, green, red] = [dot[0], dot[1], dot[2]].map(f32::from);
        let grey = 0.213 * red + 0.715 * green + 0.072 * blue;
        for part in &mut dot[..3] {
            let color = (grey + (f32::from(*part) - grey) * strong) * light;
            *part = ((color - 127.5) * apart + 127.5).round() as u8;
        }
    }
    let (width, height) = (u32::from(size.width), u32::from(size.height));
    let dots = RgbaImage::from_raw(width, height, dots)?;
    Some(RenderImage::new(vec![Dots::new(dots)]))
}

impl Render for Example {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let offer = self.offer.as_ref();
        let offer = offer.map(|offer| changed(offer, self.website.as_deref(), self.changes));
        let picture = self.pictures.clone().map(|[as_it_is, filtered]| {
            let filters = self.changes.image_filtering;
            ImageSource::Render(if filters { filtered } else { as_it_is })
        });
        let phone = phone("offer-phone", self.business.clone())
            .pictures(move |_| picture.clone())
            .says(offer.map(|offer| Said::Offer(Box::new(offer))));
        phone_side(phone, cx)
    }
}
