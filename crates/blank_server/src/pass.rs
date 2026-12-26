//! Checking a pass a machine was given by the sign-in service.
//!
//! The check is plain logic: the caller gives the time, and the keys are the machine's own.

use std::collections::HashMap;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

/// The most bytes a pass may have.
const MOST_BYTES: usize = 4096;

/// How far ahead of the machine's clock a pass may say it was made.
const MOST_AHEAD: i64 = 60;

/// The longest a pass may last.
const MOST_LIFE: i64 = 3600;

/// Who the person with a pass is to the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    Member,
}

/// What a good pass says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claims {
    pub sub: String,
    pub email: String,
    pub name: Option<String>,
    pub role: Role,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Deserialize)]
struct Head {
    alg: String,
    kid: String,
}

#[derive(Deserialize)]
struct Body {
    iss: String,
    aud: String,
    sub: String,
    email: String,
    #[serde(default)]
    name: Option<String>,
    role: Role,
    iat: i64,
    exp: i64,
    jti: String,
}

/// Reads and checks a pass for `issuer` and `workspace` at `now`, in seconds since 1970.
/// A pass that is good gives what it says; any other gives `None`.
pub fn check(
    pass: &str,
    keys: &HashMap<String, [u8; 32]>,
    issuer: &str,
    workspace: &str,
    now: i64,
) -> Option<Claims> {
    if pass.len() > MOST_BYTES {
        return None;
    }
    let mut parts = pass.split('.');
    let head = parts.next()?;
    let body = parts.next()?;
    let signature = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let header: Head = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(head).ok()?).ok()?;
    if header.alg != "EdDSA" {
        return None;
    }
    let key = VerifyingKey::from_bytes(keys.get(&header.kid)?).ok()?;
    let signature: [u8; 64] = URL_SAFE_NO_PAD.decode(signature).ok()?.try_into().ok()?;
    let signed = &pass.as_bytes()[..head.len() + 1 + body.len()];
    if key
        .verify_strict(signed, &Signature::from_bytes(&signature))
        .is_err()
    {
        return None;
    }
    let body: Body = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).ok()?).ok()?;
    if body.iss != issuer || body.aud != workspace {
        return None;
    }
    if body.iat > now.saturating_add(MOST_AHEAD) {
        return None;
    }
    if body.exp <= now || body.exp <= body.iat || body.exp - body.iat > MOST_LIFE {
        return None;
    }
    if body.sub.is_empty() || body.email.is_empty() || body.jti.is_empty() {
        return None;
    }
    Some(Claims {
        sub: body.sub,
        email: body.email,
        name: body.name,
        role: body.role,
        iat: body.iat,
        exp: body.exp,
    })
}
