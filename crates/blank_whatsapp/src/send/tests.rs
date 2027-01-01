//! What goes to Meta, beside the examples on Meta's own pages.

use super::*;

fn ids(files: &[(&str, &str)]) -> MetaIds {
    let files = files.iter();
    MetaIds {
        files: files
            .map(|(path, id)| (path.to_string(), id.to_string()))
            .collect(),
        ..MetaIds::default()
    }
}

fn file(path: &str) -> FileRef {
    FileRef {
        path: Some(path.to_string()),
        name: path.to_string(),
        ..FileRef::default()
    }
}

/// Reads a message as it is kept.
fn content(kept: Value) -> Content {
    serde_json::from_value(kept).unwrap()
}

#[test]
fn files_go_as_meta_shows_them() {
    let ids = ids(&[("order_abc123.pdf", "1376223850470843")]);
    let document = Content::Document {
        file: file("order_abc123.pdf"),
        text: "Your order confirmation (PDF)".into(),
    };
    let example = json!({
        "id": "1376223850470843",
        "filename": "order_abc123.pdf",
        "caption": "Your order confirmation (PDF)"
    });
    assert_eq!(document.for_meta(&ids), Some(("document", example)));

    let voice = |path| Content::Voice {
        file: file(path),
        seconds: 4,
    };
    let example = json!({ "id": "1376223850470843", "voice": true });
    let sent = voice("order_abc123.pdf").for_meta(&ids);
    assert_eq!(sent, Some(("audio", example)));
    assert_eq!(voice("not at Meta").for_meta(&ids), None);
}

#[test]
fn a_contact_can_be_written_to() {
    let sent = content(json!({
        "kind": "contact",
        "name": "Barbara J. Johnson",
        "phone": "+1 917 555 9999",
        "email": "bjohnson@luckyshrub.com",
        "company": "Lucky Shrub"
    }));
    let example = json!([{
        "name": {
            "formatted_name": "Barbara J. Johnson",
            "first_name": "Barbara",
            "last_name": "J. Johnson"
        },
        "phones": [{ "phone": "+1 917 555 9999", "wa_id": "19175559999" }],
        "emails": [{ "email": "bjohnson@luckyshrub.com" }],
        "org": { "company": "Lucky Shrub" }
    }]);
    assert_eq!(sent.for_meta(&ids(&[])), Some(("contacts", example)));
}

#[test]
fn a_list_goes_as_meta_shows_it() {
    let sent = content(json!({
        "kind": "list",
        "header": "Choose Shipping Option",
        "text": "Which shipping option do you prefer?",
        "footer": "Lucky Shrub: Your gateway to succulents™",
        "button": "Shipping Options",
        "sections": [{
            "title": "I want it ASAP!",
            "options": [
                { "name": "Priority Mail Express", "note": "Next Day to 2 Days" },
                { "name": "Priority Mail" }
            ]
        }]
    }));
    let example = json!({
        "type": "list",
        "header": { "type": "text", "text": "Choose Shipping Option" },
        "body": { "text": "Which shipping option do you prefer?" },
        "footer": { "text": "Lucky Shrub: Your gateway to succulents™" },
        "action": {
            "button": "Shipping Options",
            "sections": [{
                "title": "I want it ASAP!",
                "rows": [
                    {
                        "id": "0.0",
                        "title": "Priority Mail Express",
                        "description": "Next Day to 2 Days"
                    },
                    { "id": "0.1", "title": "Priority Mail" }
                ]
            }]
        }
    });
    let sent = sent.for_meta(&MetaIds::default());
    assert_eq!(sent, Some(("interactive", example)));
}

#[test]
fn cards_go_as_meta_shows_them() {
    let picture =
        |path: &str| json!({ "path": path, "name": path, "mime": "image/jpeg", "size": 1 });
    let sent = content(json!({
        "kind": "cards",
        "text": "Of course!",
        "cards": [
            {
                "file": picture("blue-echeveria.jpeg"),
                "text": "*Blue Echeveria*",
                "label": "Buy now",
                "address": "https://shop.luckyshrub.com/latest/blue-echeveria"
            },
            {
                "file": picture("zebra-haworthia.jpeg"),
                "text": "*Zebra Haworthia*",
                "answers": ["Learn more", "Add to favorites"]
            }
        ]
    }));
    let example = json!({
        "type": "carousel",
        "body": { "text": "Of course!" },
        "action": {
            "cards": [
                {
                    "card_index": 0,
                    "type": "cta_url",
                    "header": { "type": "image", "image": { "id": "1" } },
                    "body": { "text": "*Blue Echeveria*" },
                    "action": {
                        "name": "cta_url",
                        "parameters": {
                            "display_text": "Buy now",
                            "url": "https://shop.luckyshrub.com/latest/blue-echeveria"
                        }
                    }
                },
                {
                    "card_index": 1,
                    "type": "cta_url",
                    "header": { "type": "image", "image": { "id": "2" } },
                    "body": { "text": "*Zebra Haworthia*" },
                    "action": {
                        "buttons": [
                            {
                                "type": "quick_reply",
                                "quick_reply": { "id": "0", "title": "Learn more" }
                            },
                            {
                                "type": "quick_reply",
                                "quick_reply": { "id": "1", "title": "Add to favorites" }
                            }
                        ]
                    }
                }
            ]
        }
    });
    let ids = ids(&[("blue-echeveria.jpeg", "1"), ("zebra-haworthia.jpeg", "2")]);
    assert_eq!(sent.for_meta(&ids), Some(("interactive", example)));
}

#[test]
fn an_order_to_pay_goes_as_meta_shows_it() {
    let rupees = |amount: i64| json!({ "amount": amount, "currency": "INR" });
    let sent = content(json!({
        "kind": "payment",
        "order": "reference-id-value",
        "text": "your-text-body-content",
        "items": [{ "code": "1234567", "name": "Bread", "quantity": 2, "price": rupees(10000) }],
        "tax": 1000,
        "delivery": 1000,
        "discount": 1000,
        "total": rupees(21000),
        "through": "payment-config-id"
    }));
    let amount = |value: i64| json!({ "value": value, "offset": 100 });
    let mut parameters = json!({
        "reference_id": "reference-id-value",
        "type": "digital-goods",
        "payment_settings": [{
            "type": "payment_gateway",
            "payment_gateway": { "type": "billdesk", "configuration_name": "payment-config-id" }
        }],
        "currency": "INR",
        "total_amount": amount(21000),
        "order": {
            "status": "pending",
            "catalog_id": "the-catalog_id",
            "items": [{
                "retailer_id": "1234567",
                "name": "Bread",
                "amount": amount(10000),
                "quantity": 2
            }],
            "subtotal": amount(20000),
            "tax": amount(1000),
            "shipping": amount(1000),
            "discount": amount(1000)
        }
    });
    let example = |parameters: &Value| {
        json!({
            "type": "order_details",
            "body": { "text": "your-text-body-content" },
            "action": { "name": "review_and_pay", "parameters": parameters }
        })
    };
    let mut ids = MetaIds {
        catalog: Some("the-catalog_id".into()),
        paid_through: Some("billdesk".into()),
        ..MetaIds::default()
    };
    let wanted = Some(("interactive", example(&parameters)));
    assert_eq!(sent.for_meta(&ids), wanted);

    // A UPI ID is named in another way.
    ids.paid_through = None;
    parameters
        .as_object_mut()
        .unwrap()
        .remove("payment_settings");
    parameters["payment_type"] = "upi".into();
    parameters["payment_configuration"] = "payment-config-id".into();
    let wanted = Some(("interactive", example(&parameters)));
    assert_eq!(sent.for_meta(&ids), wanted);
}
