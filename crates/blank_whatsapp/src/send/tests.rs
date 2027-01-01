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
