//! Which parts each kind of template has, and how the form starts it.

use crate::{ButtonKind, Carousel, Category, CodeApps, LimitedOffer, TemplateKind};

use super::FEWEST_CARDS;

/// What can stand at the top of a template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderKind {
    None,
    Text,
    Image,
    Video,
    Gif,
    Document,
    Location,
}

/// Which ordinary parts a kind of template has beside its message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keeps {
    /// What can stand at the top, the first of them when nobody has chosen.
    pub headers: &'static [HeaderKind],
    pub footer: bool,
    pub buttons: bool,
}

/// Which ordinary parts this kind has.
pub fn keeps(kind: &TemplateKind, category: Category) -> Keeps {
    use HeaderKind::{Document, Gif, Image, Location, None, Text, Video};
    let (headers, footer, buttons): (&'static [HeaderKind], bool, bool) = match kind {
        TemplateKind::Default if category == Category::Marketing => (
            &[None, Text, Image, Video, Gif, Document, Location],
            true,
            true,
        ),
        TemplateKind::Default => (&[None, Text, Image, Video, Document, Location], true, true),
        TemplateKind::LimitedOffer(_) => (&[None, Image, Video], false, false),
        TemplateKind::Booking(_) | TemplateKind::SeveralProducts => (&[Text], true, false),
        TemplateKind::CheckoutButton { .. } => (&[Image, Video], true, false),
        TemplateKind::OrderDetails => (&[None, Text, Image, Document], true, false),
        TemplateKind::Catalog | TemplateKind::OneProduct | TemplateKind::OrderStatus => {
            (&[None], true, false)
        }
        TemplateKind::Carousel(_)
        | TemplateKind::ProductCarousel(_)
        | TemplateKind::CopyCode
        | TemplateKind::OneTap(_)
        | TemplateKind::ZeroTap(_) => (&[None], false, false),
    };
    Keeps {
        headers,
        footer,
        buttons,
    }
}

impl TemplateKind {
    /// The kind as the form calls it.
    pub fn name(&self) -> &'static str {
        match self {
            TemplateKind::Default => "Default",
            TemplateKind::Carousel(_) => "Carousel",
            TemplateKind::LimitedOffer(_) => "Limited-time offer",
            TemplateKind::Booking(_) => "Booking",
            TemplateKind::CopyCode => "Copy code",
            TemplateKind::OneTap(_) => "One-tap autofill",
            TemplateKind::ZeroTap(_) => "Zero-tap autofill",
            TemplateKind::Catalog => "Catalog",
            TemplateKind::OneProduct => "One product",
            TemplateKind::SeveralProducts => "Several products",
            TemplateKind::ProductCarousel(_) => "Product carousel",
            TemplateKind::CheckoutButton { .. } => "Checkout button",
            TemplateKind::OrderDetails => "Order details",
            TemplateKind::OrderStatus => "Order status",
        }
    }
}

/// The kinds a category has, as the form starts them, the usual one first.
pub fn kinds_of(category: Category) -> Vec<TemplateKind> {
    let apps = || CodeApps {
        apps: vec![Default::default()],
        label: "Autofill".to_string(),
        accepted: false,
    };
    match category {
        Category::Marketing => vec![
            TemplateKind::Default,
            TemplateKind::Carousel(Carousel {
                video: false,
                has_text: true,
                buttons: [Some(ButtonKind::Website), None],
                cards: vec![Default::default(); FEWEST_CARDS],
            }),
            TemplateKind::LimitedOffer(LimitedOffer {
                shows_end: true,
                ..LimitedOffer::default()
            }),
            TemplateKind::Catalog,
            TemplateKind::OneProduct,
            TemplateKind::SeveralProducts,
            TemplateKind::ProductCarousel(Default::default()),
            TemplateKind::CheckoutButton {
                quick_replies: Vec::new(),
            },
        ],
        Category::Utility => vec![
            TemplateKind::Default,
            TemplateKind::Booking(Default::default()),
            TemplateKind::OrderDetails,
            TemplateKind::OrderStatus,
        ],
        Category::Authentication => vec![
            TemplateKind::CopyCode,
            TemplateKind::OneTap(apps()),
            TemplateKind::ZeroTap(apps()),
        ],
    }
}

/// How long Meta can keep trying to deliver, in seconds and in words.
pub type Delivery = (u32, &'static str);

/// What can be chosen in each category. The first is what Meta does by itself.
pub fn latest_delivery(category: Category) -> &'static [Delivery] {
    LATEST_DELIVERY[match category {
        Category::Marketing => 0,
        Category::Utility => 1,
        Category::Authentication => 2,
    }]
}

pub const LATEST_DELIVERY: [&[Delivery]; 3] = [
    &[
        (2_592_000, "30 days"),
        (43_200, "12 hours"),
        (86_400, "1 day"),
        (172_800, "2 days"),
        (259_200, "3 days"),
        (604_800, "7 days"),
        (1_209_600, "14 days"),
    ],
    &[
        (2_592_000, "30 days"),
        (30, "30 seconds"),
        (300, "5 minutes"),
        (900, "15 minutes"),
        (3_600, "1 hour"),
        (10_800, "3 hours"),
        (21_600, "6 hours"),
        (43_200, "12 hours"),
    ],
    &[
        (600, "10 minutes"),
        (30, "30 seconds"),
        (60, "1 minute"),
        (180, "3 minutes"),
        (300, "5 minutes"),
        (900, "15 minutes"),
    ],
];
