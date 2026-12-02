//! Access tokens: HS256 JWTs carrying the reserved session claims and the host's own.

use crate::keys::KeyRing;
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, decode_header, encode,
};
use secrecy::{ExposeSecret as _, SecretString};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The token format this crate mints and accepts. Anything else is refused.
pub const TOKEN_VERSION: u8 = 2;

/// Claim names this crate owns or the JWT library acts on; a host's claims must use none of them.
///
/// `aud`, `iss` and `nbf` are in the list because the decoder validates them when present: a host
/// claim named `aud` would mint tokens that no verifier accepts.
pub const RESERVED_CLAIMS: [&str; 11] = [
    "ver", "sub", "sid", "uep", "cnf", "iat", "exp", "jti", "aud", "iss", "nbf",
];

/// The key a token is bound to (RFC 9449 §6): only proofs signed by it may present the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirmation {
    /// The RFC 7638 thumbprint of the proof key.
    pub jkt: String,
}

/// An access token's claims: the reserved ones, and the host's `C` flattened beside them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessClaims<C> {
    /// The format version, [`TOKEN_VERSION`].
    pub ver: u8,
    /// The subject's ref.
    pub sub: String,
    /// The session the token was minted under.
    pub sid: Uuid,
    /// The subject's epoch at mint time; a token below the current epoch is stale.
    pub uep: i64,
    /// The proof key the token is bound to; absent on a bearer token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cnf: Option<Confirmation>,
    /// Issued at, in unix seconds.
    pub iat: i64,
    /// Expires at, in unix seconds.
    pub exp: i64,
    /// The token id, for tracing and audit.
    pub jti: String,
    /// The host's claims.
    #[serde(flatten)]
    pub host: C,
}

/// Why a token could not be minted or was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TokenError {
    /// Encoding failed.
    #[error("the access token could not be encoded")]
    Encode,
    /// The host's claims use a reserved name ([`RESERVED_CLAIMS`]).
    #[error("the host claims use the reserved claim name `{0}`")]
    ReservedClaim(&'static str),
    /// Not a token this ring signed in this format: bad signature, unknown or missing `kid`,
    /// another algorithm, another version, or unparseable claims.
    #[error("the access token is invalid")]
    Invalid,
}

/// A token whose signature verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verified<C> {
    /// Within its lifetime.
    Current(AccessClaims<C>),
    /// Genuine but past `exp` and the leeway. Distinct from [`TokenError::Invalid`] so the
    /// client is told to refresh, not that its credential is forged.
    Stale(AccessClaims<C>),
}

/// Mints a token for `subject_ref` in `session` at `epoch`, valid for `ttl` from `now`, bound to
/// the proof key with thumbprint `jkt` when one is given.
///
/// # Errors
/// [`TokenError::ReservedClaim`] if `host` uses a reserved claim name, [`TokenError::Encode`] if
/// encoding fails.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a distinct claim input; a builder would only rename them"
)]
pub fn mint<C: Serialize>(
    keys: &KeyRing,
    subject_ref: &str,
    session: Uuid,
    epoch: i64,
    jkt: Option<&str>,
    host: &C,
    ttl: Duration,
    now: OffsetDateTime,
) -> Result<SecretString, TokenError> {
    if let Some(name) = reserved_claim_collision(host) {
        return Err(TokenError::ReservedClaim(name));
    }
    let claims = AccessClaims {
        ver: TOKEN_VERSION,
        sub: subject_ref.to_owned(),
        sid: session,
        uep: epoch,
        cnf: jkt.map(|jkt| Confirmation {
            jkt: jkt.to_owned(),
        }),
        iat: now.unix_timestamp(),
        exp: (now + ttl).unix_timestamp(),
        jti: Uuid::now_v7().to_string(),
        host,
    };
    let (kid, secret) = keys.signing();
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some(kid.to_owned());
    encode(
        &header,
        &claims,
        &EncodingKey::from_secret(secret.expose_secret()),
    )
    .map(SecretString::from)
    .map_err(|_| TokenError::Encode)
}

/// Verifies `token` against `keys`, classifying a genuine but expired token as stale.
///
/// HS256 is pinned and the key is chosen by `kid` among the ring's own keys only: trusting the
/// header's `alg` is the JWT confusion attack (`none`, or an asymmetric algorithm keyed with the
/// shared secret).
///
/// # Errors
/// [`TokenError::Invalid`] for anything but a well-formed version-[`TOKEN_VERSION`] token signed
/// by a key in `keys`.
pub fn verify<C: DeserializeOwned>(
    keys: &KeyRing,
    token: &str,
    leeway: Duration,
    now: OffsetDateTime,
) -> Result<Verified<C>, TokenError> {
    let header = decode_header(token).map_err(|_| TokenError::Invalid)?;
    let secret = header
        .kid
        .as_deref()
        .and_then(|kid| keys.verifying(kid))
        .ok_or(TokenError::Invalid)?;
    let mut validation = Validation::new(Algorithm::HS256);
    // Checked below instead, so an expired token can be told apart from a forged one.
    validation.validate_exp = false;
    let claims = decode::<AccessClaims<C>>(
        token,
        &DecodingKey::from_secret(secret.expose_secret()),
        &validation,
    )
    .map_err(|_| TokenError::Invalid)?
    .claims;
    if claims.ver != TOKEN_VERSION {
        return Err(TokenError::Invalid);
    }
    // Exclusive (RFC 7519 §4.1.4): at `exp` itself the token has expired.
    if claims.exp.saturating_add(leeway.whole_seconds()) <= now.unix_timestamp() {
        Ok(Verified::Stale(claims))
    } else {
        Ok(Verified::Current(claims))
    }
}

/// The first reserved claim name `sample` serialises, if any.
///
/// For a host's own test: a claim sharing a reserved name would be silently overwritten by, or
/// overwrite, the session's own.
#[must_use]
pub fn reserved_claim_collision<C: Serialize>(sample: &C) -> Option<&'static str> {
    let value = serde_json::to_value(sample).ok()?;
    let object = value.as_object()?;
    RESERVED_CLAIMS
        .into_iter()
        .find(|name| object.contains_key(*name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use secrecy::SecretSlice;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Claims {
        name: String,
        perms: Vec<String>,
    }

    fn ring(key: &[u8]) -> KeyRing {
        KeyRing::new(SecretSlice::from(key.to_vec()), None).expect("ring")
    }

    fn claims() -> Claims {
        Claims {
            name: "reader".to_owned(),
            perms: vec!["library.read".to_owned()],
        }
    }

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp")
    }

    fn minted(keys: &KeyRing, ttl: Duration) -> SecretString {
        let sid = Uuid::nil();
        mint(
            keys,
            "subject-1",
            sid,
            7,
            Some("thumbprint"),
            &claims(),
            ttl,
            now(),
        )
        .expect("mint")
    }

    #[test]
    fn claims_round_trip_with_the_host_claims_flattened() {
        let keys = ring(b"key-one-0123456789abcdefghijklmn");
        let token = minted(&keys, Duration::minutes(30));
        let Verified::Current(read) =
            verify::<Claims>(&keys, token.expose_secret(), Duration::seconds(30), now())
                .expect("verifies")
        else {
            panic!("a fresh token is current");
        };
        assert_eq!(
            (read.sub.as_str(), read.uep, read.ver),
            ("subject-1", 7, TOKEN_VERSION)
        );
        assert_eq!(read.host, claims());
        assert_eq!(read.cnf.map(|cnf| cnf.jkt).as_deref(), Some("thumbprint"));
        assert_eq!(read.exp - read.iat, 1_800);
    }

    #[test]
    fn an_expired_but_genuine_token_is_stale_not_invalid() {
        let keys = ring(b"key-one-0123456789abcdefghijklmn");
        let token = minted(&keys, Duration::minutes(30));
        let later = now() + Duration::minutes(31);
        assert!(matches!(
            verify::<Claims>(&keys, token.expose_secret(), Duration::seconds(30), later),
            Ok(Verified::Stale(_))
        ));
        let within_leeway = now() + Duration::minutes(30) + Duration::seconds(29);
        assert!(matches!(
            verify::<Claims>(
                &keys,
                token.expose_secret(),
                Duration::seconds(30),
                within_leeway
            ),
            Ok(Verified::Current(_))
        ));
    }

    #[test]
    fn a_token_from_another_key_is_invalid_and_the_previous_key_still_verifies() {
        let old = ring(b"old-key-0123456789abcdefghijklmn");
        let token = minted(&old, Duration::minutes(30));
        assert_eq!(
            verify::<Claims>(
                &ring(b"new-key-0123456789abcdefghijklmn"),
                token.expose_secret(),
                Duration::ZERO,
                now()
            ),
            Err(TokenError::Invalid)
        );
        let rotated = KeyRing::new(
            SecretSlice::from(b"new-key-0123456789abcdefghijklmn".to_vec()),
            Some(SecretSlice::from(
                b"old-key-0123456789abcdefghijklmn".to_vec(),
            )),
        )
        .expect("ring");
        assert!(verify::<Claims>(&rotated, token.expose_secret(), Duration::ZERO, now()).is_ok());
    }

    /// The header's `alg` must never choose the algorithm: `none` would accept an unsigned token.
    #[test]
    fn a_header_naming_another_algorithm_or_no_kid_is_invalid() {
        let keys = ring(b"key-one-0123456789abcdefghijklmn");
        let token = minted(&keys, Duration::minutes(30));
        let parts: Vec<&str> = token.expose_secret().split('.').collect();
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let kid = keys.signing().0;
        for header in [
            format!(r#"{{"alg":"none","kid":"{kid}"}}"#),
            format!(r#"{{"alg":"RS256","kid":"{kid}"}}"#),
            r#"{"alg":"HS256"}"#.to_owned(),
        ] {
            let forged = format!("{}.{}.{}", b64.encode(&header), parts[1], parts[2]);
            assert_eq!(
                verify::<Claims>(&keys, &forged, Duration::ZERO, now()),
                Err(TokenError::Invalid),
                "{header}"
            );
        }
        let unsigned = format!(
            "{}.{}.",
            b64.encode(format!(r#"{{"alg":"none","kid":"{kid}"}}"#)),
            parts[1]
        );
        assert_eq!(
            verify::<Claims>(&keys, &unsigned, Duration::ZERO, now()),
            Err(TokenError::Invalid)
        );
    }

    #[test]
    fn another_token_version_is_invalid() {
        #[derive(Serialize)]
        struct Legacy {
            sub: String,
            exp: i64,
        }
        let keys = ring(b"key-one-0123456789abcdefghijklmn");
        let (kid, secret) = keys.signing();
        let mut header = Header::new(Algorithm::HS256);
        header.kid = Some(kid.to_owned());
        let token = encode(
            &header,
            &Legacy {
                sub: "x".to_owned(),
                exp: now().unix_timestamp() + 600,
            },
            &EncodingKey::from_secret(secret.expose_secret()),
        )
        .expect("encode");
        assert_eq!(
            verify::<Claims>(&keys, &token, Duration::ZERO, now()),
            Err(TokenError::Invalid)
        );
    }

    /// The review caught it: a host claim named `aud` minted tokens the decoder then refused,
    /// because it validates an audience whenever one is present.
    #[test]
    fn a_host_claim_named_like_a_validated_claim_is_refused_at_mint() {
        #[derive(Serialize)]
        struct WithAudience {
            aud: String,
        }
        let keys = ring(b"key-one-0123456789abcdefghijklmn");
        let host = WithAudience {
            aud: "elsewhere".to_owned(),
        };
        assert_eq!(
            mint(
                &keys,
                "s",
                Uuid::nil(),
                1,
                None,
                &host,
                Duration::minutes(5),
                now()
            )
            .err(),
            Some(TokenError::ReservedClaim("aud"))
        );
    }

    #[test]
    fn host_claims_must_not_reuse_a_reserved_name() {
        #[derive(Serialize)]
        struct Clashing {
            exp: i64,
        }
        assert_eq!(reserved_claim_collision(&claims()), None);
        assert_eq!(reserved_claim_collision(&Clashing { exp: 1 }), Some("exp"));
    }
}
