//! The place where a Gmail pass goes on from, kept in the account row.

use std::collections::BTreeMap;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};

use crate::Folder;

pub const VERSION: u8 = 1;

/// What Blank remembers about one email that is still in Gmail's All Mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub msgid: u64,
    pub read: bool,
    pub folder: Folder,
}

impl Known {
    fn bits(self) -> u8 {
        let folder = match self.folder {
            Folder::Inbox => 0,
            Folder::Sent => 1,
            Folder::Archive => 2,
        };
        u8::from(self.read) | (folder << 1)
    }

    fn from_bits(msgid: u64, bits: u8) -> Known {
        Known {
            msgid,
            read: bits & 1 != 0,
            folder: match (bits >> 1) & 3 {
                0 => Folder::Inbox,
                1 => Folder::Sent,
                _ => Folder::Archive,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct First {
    /// The next largest UID to read, newest first; zero when the pass is done.
    pub cursor: u32,
    /// The largest UID the first pass takes.
    pub high: u32,
    pub modseq: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    pub version: u8,
    pub uidvalidity: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<First>,
    /// Every UID below this one has been looked at.
    #[serde(default)]
    pub uidnext: u32,
    /// Every change up to this mod-sequence has been looked at.
    #[serde(default)]
    pub modseq: u64,
    #[serde(default)]
    pub known: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

impl State {
    pub fn encode_known(known: &BTreeMap<u32, Known>) -> String {
        let mut out = Vec::new();
        put_varint(&mut out, known.len() as u64);
        let mut prev_uid = 0u32;
        let mut prev_msgid = 0i64;
        for (&uid, entry) in known {
            put_varint(&mut out, u64::from(uid - prev_uid));
            let msgid = entry.msgid as i64;
            put_varint(&mut out, zigzag(msgid.wrapping_sub(prev_msgid)));
            out.push(entry.bits());
            prev_uid = uid;
            prev_msgid = msgid;
        }
        BASE64.encode(out)
    }

    pub fn decode_known(text: &str) -> Option<BTreeMap<u32, Known>> {
        if text.is_empty() {
            return Some(BTreeMap::new());
        }
        let bytes = BASE64.decode(text).ok()?;
        let mut at = 0;
        let count = get_varint(&bytes, &mut at)?;
        let mut known = BTreeMap::new();
        let mut uid = 0u32;
        let mut prev_msgid = 0i64;
        for _ in 0..count {
            let duid = u32::try_from(get_varint(&bytes, &mut at)?).ok()?;
            uid = uid.checked_add(duid)?;
            let msgid = prev_msgid.wrapping_add(unzigzag(get_varint(&bytes, &mut at)?));
            let bits = *bytes.get(at)?;
            at += 1;
            known.insert(uid, Known::from_bits(msgid as u64, bits));
            prev_msgid = msgid;
        }
        (at == bytes.len()).then_some(known)
    }
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn get_varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0;
    loop {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
}

fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn unzigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_map_survives_the_round_trip() {
        let mut known = BTreeMap::new();
        known.insert(
            4,
            Known {
                msgid: 1_278_455_344_230_334_865,
                read: true,
                folder: Folder::Inbox,
            },
        );
        known.insert(
            9,
            Known {
                msgid: 1_278_455_344_230_399_999,
                read: false,
                folder: Folder::Archive,
            },
        );
        let text = State::encode_known(&known);
        assert_eq!(State::decode_known(&text), Some(known));
        assert_eq!(State::decode_known(""), Some(BTreeMap::new()));
    }
}
