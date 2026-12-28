//! Reading one email's MIME structure without downloading its attachments.

use std::borrow::Cow;

use async_imap::imap_proto::{BodyContentCommon, BodyStructure, ContentEncoding};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use super::read::unquote;

/// One leaf of Gmail's MIME structure: its part number, type, encoding,
/// name and decoded-size figure from the server's structure answer.
#[derive(Clone, Debug)]
pub(super) struct Leaf {
    pub section: String,
    pub mime_type: String,
    pub encoding: String,
    pub charset: Option<String>,
    pub filename: Option<String>,
    pub octets: u64,
    /// `Some(true)` for plain text, `Some(false)` for HTML, `None` otherwise.
    pub text: Option<bool>,
    pub attachment: bool,
}

/// What one email's structure says to fetch and what to list as attachments.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub bodies: Vec<Leaf>,
    pub attachments: Vec<Leaf>,
}

/// Reads the server's BODYSTRUCTURE into the leaf parts of the email.
pub(super) fn leaves(structure: &BodyStructure<'_>) -> Vec<Leaf> {
    let mut out = Vec::new();
    walk(structure, "", &mut out);
    out
}

fn walk(structure: &BodyStructure<'_>, prefix: &str, out: &mut Vec<Leaf>) {
    match structure {
        BodyStructure::Multipart { bodies, .. } => {
            for (index, body) in bodies.iter().enumerate() {
                let section = if prefix.is_empty() {
                    (index + 1).to_string()
                } else {
                    format!("{prefix}.{}", index + 1)
                };
                walk(body, &section, out);
            }
        }
        BodyStructure::Basic { common, other, .. } | BodyStructure::Text { common, other, .. } => {
            let section = if prefix.is_empty() {
                "1".to_string()
            } else {
                prefix.to_string()
            };
            out.push(leaf_of(
                section,
                common,
                other.octets,
                &other.transfer_encoding,
            ));
        }
        BodyStructure::Message { common, other, .. } => {
            let section = if prefix.is_empty() {
                "1".to_string()
            } else {
                prefix.to_string()
            };
            out.push(leaf_of(
                section,
                common,
                other.octets,
                &other.transfer_encoding,
            ));
        }
    }
}

fn leaf_of(
    section: String,
    common: &BodyContentCommon<'_>,
    octets: u32,
    encoding: &ContentEncoding<'_>,
) -> Leaf {
    let ty = unquote(&common.ty.ty).to_ascii_lowercase();
    let subtype = unquote(&common.ty.subtype).to_ascii_lowercase();
    let disposition = common
        .disposition
        .as_ref()
        .map(|disposition| unquote(&disposition.ty).to_ascii_lowercase())
        .unwrap_or_default();
    let filename = common
        .disposition
        .as_ref()
        .and_then(|disposition| parameter(disposition.params.as_deref(), "filename"))
        .or_else(|| parameter(common.ty.params.as_deref(), "name"));
    let charset = parameter(common.ty.params.as_deref(), "charset");
    let encoding = match encoding {
        ContentEncoding::SevenBit => "7bit".to_string(),
        ContentEncoding::EightBit => "8bit".to_string(),
        ContentEncoding::Binary => "binary".to_string(),
        ContentEncoding::Base64 => "base64".to_string(),
        ContentEncoding::QuotedPrintable => "quoted-printable".to_string(),
        ContentEncoding::Other(value) => unquote(value),
    };
    let text = if ty == "text" && subtype == "plain" {
        Some(true)
    } else if ty == "text" && subtype == "html" {
        Some(false)
    } else {
        None
    };
    let attachment = disposition == "attachment" || filename.is_some() || text.is_none();
    Leaf {
        section,
        mime_type: format!("{ty}/{subtype}"),
        encoding,
        charset,
        filename,
        octets: u64::from(octets),
        text,
        attachment,
    }
}

fn parameter(params: Option<&[(Cow<'_, str>, Cow<'_, str>)]>, name: &str) -> Option<String> {
    params?.iter().find_map(|(key, value)| {
        unquote(key)
            .eq_ignore_ascii_case(name)
            .then(|| unquote(value))
    })
}

/// Chooses the text body to fetch and the attachments to list.
pub(super) fn plan(structure: &BodyStructure<'_>) -> Plan {
    let mut plain = Vec::new();
    let mut html = Vec::new();
    let mut attachments = Vec::new();
    for leaf in leaves(structure) {
        if leaf.attachment {
            attachments.push(leaf);
        } else if leaf.text == Some(true) {
            plain.push(leaf);
        } else {
            html.push(leaf);
        }
    }
    let bodies = if plain.is_empty() { html } else { plain };
    Plan {
        bodies,
        attachments,
    }
}

/// Decodes one fetched part's transfer encoding.
pub(super) fn decode_part(bytes: &[u8], encoding: &str) -> Vec<u8> {
    match encoding.to_ascii_lowercase().as_str() {
        "base64" => {
            let mut clean: Vec<u8> = bytes
                .iter()
                .copied()
                .filter(|byte| !byte.is_ascii_whitespace())
                .collect();
            while !clean.len().is_multiple_of(4) {
                clean.push(b'=');
            }
            BASE64.decode(clean).unwrap_or_default()
        }
        "quoted-printable" => decode_quoted_printable(bytes),
        _ => bytes.to_vec(),
    }
}

fn decode_quoted_printable(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'=' {
            if bytes.get(at + 1) == Some(&b'\r') && bytes.get(at + 2) == Some(&b'\n') {
                at += 3;
                continue;
            }
            if bytes.get(at + 1) == Some(&b'\n') {
                at += 2;
                continue;
            }
            if let (Some(high), Some(low)) = (
                bytes.get(at + 1).and_then(|byte| hex(*byte)),
                bytes.get(at + 2).and_then(|byte| hex(*byte)),
            ) {
                out.push(high * 16 + low);
                at += 3;
                continue;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    out
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Wraps one fetched text part as a small message so mail-parser can decode its
/// charset and turn HTML into text the same way it does for a whole email.
pub(super) fn text_message(leaf: &Leaf, raw: &[u8]) -> Vec<u8> {
    let content_type = match &leaf.charset {
        Some(charset) => format!(
            "{}; charset=\"{}\"",
            leaf.mime_type,
            charset.replace(['\r', '\n', '"'], "")
        ),
        None => leaf.mime_type.clone(),
    };
    let header = format!(
        "MIME-Version: 1.0\r\nContent-Type: {content_type}\r\nContent-Transfer-Encoding: {}\r\n\r\n",
        leaf.encoding.replace(['\r', '\n'], "")
    );
    let mut out = header.into_bytes();
    out.extend_from_slice(raw);
    out
}
