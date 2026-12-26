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
    if body.iat < 0 || body.iat > now.saturating_add(MOST_AHEAD) || body.exp <= now {
        return None;
    }
    let life = body.exp.checked_sub(body.iat)?;
    if life <= 0 || life > MOST_LIFE {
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

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::{Value, json};

    const ISSUER: &str = "https://cloud.runblank.com";
    const WORKSPACE: &str = "w_0123456789abcdefghij";
    const NOW: i64 = 1200;

    fn signing(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn token(header: Value, body: Value, key: &SigningKey) -> String {
        let head = URL_SAFE_NO_PAD.encode(header.to_string());
        let body = URL_SAFE_NO_PAD.encode(body.to_string());
        let signed = format!("{head}.{body}");
        let signature = key.sign(signed.as_bytes());
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    fn keys(key: &SigningKey) -> HashMap<String, [u8; 32]> {
        let mut keys = HashMap::new();
        keys.insert("k1".to_string(), key.verifying_key().to_bytes());
        keys
    }

    fn good_body() -> Value {
        json!({
            "iss": ISSUER,
            "aud": WORKSPACE,
            "sub": "user_2abc",
            "email": "owner@example.com",
            "name": "Owner",
            "role": "admin",
            "iat": 1000,
            "exp": 1600,
            "jti": "j_1",
        })
    }

    fn head(alg: &str, kid: &str) -> Value {
        json!({"alg": alg, "typ": "JWT", "kid": kid})
    }

    fn checked(token: &str, keys: &HashMap<String, [u8; 32]>) -> Option<Claims> {
        check(token, keys, ISSUER, WORKSPACE, NOW)
    }

    #[test]
    fn a_good_pass_says_who_it_is_for_and_for_how_long() {
        let key = signing(1);
        let token = token(head("EdDSA", "k1"), good_body(), &key);
        let claims = checked(&token, &keys(&key)).expect("a good pass");
        assert_eq!(claims.sub, "user_2abc");
        assert_eq!(claims.email, "owner@example.com");
        assert_eq!(claims.name.as_deref(), Some("Owner"));
        assert_eq!(claims.role, Role::Admin);
        assert_eq!(claims.exp, 1600);
        assert_eq!(check(&token, &keys(&key), ISSUER, WORKSPACE, 1600), None);
    }

    #[test]
    fn a_pass_signed_by_another_key_or_naming_another_key_is_refused() {
        let key = signing(1);
        let other = signing(2);
        let plain = good_body();
        assert!(
            checked(
                &token(head("EdDSA", "k1"), plain.clone(), &other),
                &keys(&key)
            )
            .is_none()
        );
        assert!(checked(&token(head("EdDSA", "k2"), plain, &key), &keys(&key)).is_none());
    }

    #[test]
    fn a_pass_with_another_algorithm_is_refused() {
        let key = signing(1);
        let plain = good_body();
        assert!(checked(&token(head("none", "k1"), plain.clone(), &key), &keys(&key)).is_none());
        assert!(checked(&token(head("HS256", "k1"), plain, &key), &keys(&key)).is_none());
    }

    #[test]
    fn a_changed_byte_in_the_body_is_refused() {
        let key = signing(1);
        let token = token(head("EdDSA", "k1"), good_body(), &key);
        let mut changed = token.into_bytes();
        let at = changed.iter().position(|byte| *byte == b'.').unwrap() + 5;
        changed[at] = if changed[at] == b'A' { b'B' } else { b'A' };
        let changed = String::from_utf8(changed).unwrap();
        assert!(checked(&changed, &keys(&key)).is_none());
    }

    #[test]
    fn a_pass_for_another_issuer_or_workspace_is_refused() {
        let key = signing(1);
        let mut body = good_body();
        body["iss"] = json!("https://elsewhere.example");
        assert!(checked(&token(head("EdDSA", "k1"), body, &key), &keys(&key)).is_none());
        let mut body = good_body();
        body["aud"] = json!("w_11111111111111111111");
        assert!(checked(&token(head("EdDSA", "k1"), body, &key), &keys(&key)).is_none());
    }

    #[test]
    fn a_pass_that_ended_was_made_too_far_ahead_or_lasts_too_long_is_refused() {
        let key = signing(1);
        let signed = |body: Value| checked(&token(head("EdDSA", "k1"), body, &key), &keys(&key));
        let mut ended = good_body();
        ended["exp"] = json!(NOW);
        assert!(signed(ended).is_none());
        let mut ahead = good_body();
        ahead["iat"] = json!(NOW + 61);
        ahead["exp"] = json!(NOW + 61 + 600);
        assert!(signed(ahead).is_none());
        let mut long = good_body();
        long["exp"] = json!(1000 + 3601);
        assert!(signed(long).is_none());
        let mut long = good_body();
        long["exp"] = json!(1000 + 3600);
        assert!(signed(long).is_some());
        let mut huge = good_body();
        huge["iat"] = json!(i64::MIN);
        huge["exp"] = json!(i64::MAX);
        assert!(signed(huge).is_none());
    }

    #[test]
    fn a_pass_without_an_email_or_in_a_wrong_shape_is_refused() {
        let key = signing(1);
        let signed = |body: Value| checked(&token(head("EdDSA", "k1"), body, &key), &keys(&key));
        let mut no_email = good_body();
        no_email.as_object_mut().unwrap().remove("email");
        assert!(signed(no_email).is_none());
        let mut empty_email = good_body();
        empty_email["email"] = json!("");
        assert!(signed(empty_email).is_none());
        let good = token(head("EdDSA", "k1"), good_body(), &key);
        assert!(checked(&format!("{good}.extra"), &keys(&key)).is_none());
        assert!(checked(&"x".repeat(4097), &keys(&key)).is_none());
        let mut member = good_body();
        member["role"] = json!("member");
        assert!(signed(member).is_some());
    }
}
