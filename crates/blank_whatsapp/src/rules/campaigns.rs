//! What can be wrong with a campaign.

use crate::{
    ButtonKind, LooksFor, Money, Refusal, SaveCampaign, Template, TemplateKind, ValueFrom,
    rules::{EMPTY, text::thousands},
};

/// How many people Meta needs to choose from.
pub const FEWEST_PEOPLE: u64 = 100;
/// The most columns Meta learns from, without the name.
pub const MOST_COLUMNS: usize = 5;
/// A campaign where Meta chooses runs longer than this, in hours.
pub const LONGER_THAN: i64 = 48;

/// What is known beside the campaign itself. Times are in seconds since 1970 (UTC).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// Another campaign has this name.
    pub name_taken: bool,
    /// How many people get it, without those who are left out.
    pub people: u64,
    /// The columns of the list that hold somebody's name.
    pub name_columns: Vec<String>,
    /// Whether the template has a link to tap.
    pub has_link: bool,
    /// The most one delivery may cost, as the template has it.
    pub highest_price: Option<Money>,
    pub now: i64,
    /// When it goes out. Missing: now.
    pub starts: Option<i64>,
    /// When it ends, as far as it ends by itself.
    pub ends: Option<i64>,
}

/// Everything wrong with a campaign, as far as Blank can say without Meta.
pub fn check(campaign: &SaveCampaign, known: &Known) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    let name = campaign.name.trim();
    if known.name_taken {
        wrong.push(Refusal::at("name", format!("{name} already exists.")));
    }
    for (at, value, why) in [
        ("name", name, "Enter a name."),
        ("template", &campaign.template, "Choose a template"),
        ("audience", &campaign.audience.list, "Choose an audience"),
        ("from", &campaign.from, EMPTY),
    ] {
        if value.trim().is_empty() {
            wrong.push(Refusal::empty(at, why));
        }
    }
    if known.starts.is_some_and(|starts| starts <= known.now) {
        wrong.push(in_the_past());
    }
    wrong.extend(check_price(campaign, known.highest_price.as_ref()));
    let Some(meta) = &campaign.meta_chooses else {
        return wrong;
    };
    if !meta.budget.is_finite() || meta.budget <= 0.0 {
        let why = "Enter an amount, like 1,500.";
        wrong.push(Refusal::at("meta_chooses.budget", why));
    }
    if meta.looks_for == LooksFor::LinkTaps && !known.has_link {
        let why = "This template has no link to tap.";
        wrong.push(Refusal::at("meta_chooses.looks_for", why));
    }
    let starts = known.starts.unwrap_or(known.now);
    wrong.extend(too_short(starts, known.ends));
    wrong.extend(too_few(known.people));
    let is_own = |value: &&ValueFrom| match value {
        ValueFrom::Column(column) => !known.name_columns.contains(column),
        ValueFrom::Text(_) => false,
    };
    if campaign.values.values().filter(is_own).count() > MOST_COLUMNS {
        let why = format!("Meta allows up to {MOST_COLUMNS} columns besides the name.");
        wrong.push(Refusal::at("values", why));
    }
    wrong
}

/// A campaign where Meta chooses needs some time between these moments.
pub fn too_short(starts: i64, ends: Option<i64>) -> Option<Refusal> {
    let why = format!("It has to run for more than {LONGER_THAN} hours.");
    let short = ends? - starts <= LONGER_THAN * 3_600;
    short.then(|| Refusal::at("meta_chooses.ends", why))
}

/// Meta needs some people to choose from.
pub fn too_few(people: u64) -> Option<Refusal> {
    let few = thousands(people);
    let why = format!("Meta needs at least {FEWEST_PEOPLE} people, and this audience has {few}.");
    let next = "the same campaign without meta_chooses";
    (people < FEWEST_PEOPLE).then(|| Refusal::at("audience", why).next(next))
}

/// The price of one campaign can only be lower than the template's.
fn check_price(campaign: &SaveCampaign, highest: Option<&Money>) -> Option<Refusal> {
    let (price, highest) = (campaign.highest_price?, highest?);
    let why = match Money::of(price, &highest.currency) {
        Some(price) if price.amount > highest.amount => format!(
            "The template allows up to {}. Raise it there first.",
            highest.price()
        ),
        Some(price) if price.amount > 0 => return None,
        _ => "Enter an amount, like 0.95.".to_string(),
    };
    Some(Refusal::at("highest_price", why))
}

/// The time it should go out has passed.
pub fn in_the_past() -> Refusal {
    Refusal::at("at", "Choose a time in the future.")
}

/// Whether a template has a link that somebody can tap.
pub fn has_link(template: &Template) -> bool {
    let site = |kind: &ButtonKind| *kind == ButtonKind::Website;
    template.buttons.iter().any(|button| site(&button.kind))
        || match &template.kind {
            TemplateKind::OneProduct
            | TemplateKind::SeveralProducts
            | TemplateKind::Catalog
            | TemplateKind::ProductCarousel(_)
            | TemplateKind::CheckoutButton { .. }
            | TemplateKind::LimitedOffer(_) => true,
            TemplateKind::Carousel(cards) => cards.buttons.iter().flatten().any(site),
            _ => false,
        }
}
