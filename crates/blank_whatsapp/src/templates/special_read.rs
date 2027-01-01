//! The special kinds of template as Meta lists them. Meta doesn't name the kind, so it is known
//! by the parts.

use serde_json::Value;

use crate::{Booking, Category, CodeApp, CodeApps, LimitedOffer, TemplateKind};

use super::{
    from_meta::button,
    special::{BUY, ORDER_STATUS, PAY},
};

/// A template of Meta's list.
struct Said<'a> {
    parts: &'a [Value],
    buttons: Vec<&'a Value>,
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value) -> String {
    let one = value.as_array().and_then(|all| all.first());
    one.unwrap_or(value)
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn part<'a>(parts: &'a [Value], kind: &str) -> Option<&'a Value> {
    parts.iter().find(|part| part["type"] == kind)
}

fn buttons(parts: &[Value]) -> Vec<&Value> {
    let of_parts = parts.iter().map(|part| list(&part["buttons"]));
    of_parts.flatten().collect()
}

impl<'a> Said<'a> {
    fn of(said: &'a Value) -> Said<'a> {
        let parts = list(&said["components"]);
        Said {
            parts,
            buttons: buttons(parts),
        }
    }

    fn button(&self, kind: &str) -> Option<&'a Value> {
        let mut buttons = self.buttons.iter();
        buttons.find(|button| button["type"] == kind).copied()
    }

    /// The button of a login code that an app takes in this way.
    fn opens(&self, how: &str) -> Option<&'a Value> {
        let in_address = format!("otp_type={how}");
        let mut buttons = self.buttons.iter().copied();
        buttons.find(|button| {
            button["otp_type"] == how
                || button["url"]
                    .as_str()
                    .is_some_and(|url| url.contains(&in_address))
        })
    }
}

/// Which special kind a template of Meta's list is, with its fields. Nothing for an ordinary one.
pub(super) fn read(category: Category, whole: &Value) -> Option<TemplateKind> {
    let said = Said::of(whole);
    if let Some(offer) = part(said.parts, "LIMITED_TIME_OFFER") {
        return Some(TemplateKind::LimitedOffer(limited_offer(offer, &said)));
    }
    if let Some(details) = said.button("BOOKING_STATUS") {
        return Some(TemplateKind::Booking(Booking {
            join: text(&details["booking_url"]["url"]),
            change: text(&details["booking_management_url"]["url"]),
            notes: text(&details["notes"]["text"]),
        }));
    }
    if let Some(pays) = said.button("ORDER_DETAILS") {
        // Meta may have moved it out of the category that has this kind, but not its words.
        let buys = match text(&pays["text"]) {
            words if words.eq_ignore_ascii_case(BUY) => true,
            words if words.eq_ignore_ascii_case(PAY) => false,
            _ => category == Category::Marketing,
        };
        let replies = said
            .buttons
            .iter()
            .filter(|one| one["type"] == "QUICK_REPLY");
        let quick_replies = replies.map(|reply| text(&reply["text"])).collect();
        return Some(match buys {
            true => TemplateKind::CheckoutButton { quick_replies },
            false => TemplateKind::OrderDetails,
        });
    }
    let has = |kind: &str| said.button(kind).is_some();
    let on_top = part(said.parts, "HEADER").map(|head| &head["format"]);
    if has("CATALOG") {
        Some(TemplateKind::Catalog)
    } else if has("MPM") {
        Some(TemplateKind::SeveralProducts)
    } else if has("SPM") || on_top.is_some_and(|format| format == "PRODUCT") {
        Some(TemplateKind::OneProduct)
    } else if whole["sub_category"] == ORDER_STATUS {
        Some(TemplateKind::OrderStatus)
    } else if let Some(button) = said.opens("ONE_TAP") {
        Some(TemplateKind::OneTap(apps(button)))
    } else {
        let button = said.opens("ZERO_TAP")?;
        // Meta takes it only from a business that accepted its terms.
        let accepted = true;
        Some(TemplateKind::ZeroTap(CodeApps {
            accepted,
            ..apps(button)
        }))
    }
}

fn limited_offer(offer: &Value, said: &Said) -> LimitedOffer {
    let offer = &offer["limited_time_offer"];
    let mut whole = LimitedOffer {
        offer: text(&offer["text"]),
        shows_end: offer["has_expiration"] == true,
        code: said
            .button("COPY_CODE")
            .map(|code| text(&code["example"]))
            .unwrap_or_default(),
        ..LimitedOffer::default()
    };
    if let Some(website) = said.button("URL").and_then(button) {
        whole.label = website.text;
        whole.address = website.value;
        whole.dynamic = website.dynamic;
        whole.sample = website.sample;
    }
    whole
}

/// The apps that take a code. Older templates have one, beside the words of the button.
fn apps(button: &Value) -> CodeApps {
    let app = |said: &Value| CodeApp {
        package: text(&said["package_name"]),
        hash: text(&said["signature_hash"]),
    };
    let mut apps: Vec<CodeApp> = list(&button["supported_apps"]).iter().map(app).collect();
    if apps.is_empty() && button["package_name"].is_string() {
        apps.push(app(button));
    }
    CodeApps {
        apps,
        label: text(&button["autofill_text"]),
        accepted: false,
    }
}
