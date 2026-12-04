//! Access tokens: JWTs typed `at+jwt`, signed by a [`TokenSigner`], carrying the reserved session
//! claims and the host's own, issued by and for the parties a [`TokenProfile`] names.

use crate::token_keys::{SignError, TokenKeys, TokenProfile, TokenSigner};
use base64::Engine as _;
use jsonwebtoken::{Validation, decode, decode_header};
use secrecy::SecretString;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The token format this crate mints and accepts. Anything else is refused.
pub const TOKEN_VERSION: u8 = 2;

/// The header `typ` every access token carries (RFC 9068 §2.1). Required on verify, so a JWT
/// minted for another purpose under the same key cannot be passed off as an access token.
pub const TOKEN_TYPE: &str = "at+jwt";

/// Earlier token formats [`verify`] reports as [`Verified::Outdated`] instead of invalid; any
/// other version but [`TOKEN_VERSION`] is refused.
const REFRESHABLE_TOKEN_VERSIONS: &[u8] = &[];

/// Claim names this crate owns or the JWT library acts on; a host's claims must use none of them.
pub const RESERVED_CLAIMS: [&str; 12] = [
    "ver", "hv", "sub", "sid", "uep", "cnf", "iat", "exp", "jti", "aud", "iss", "nbf",
];

/// The host claims version a token without `hv` is read at: tokens minted before the claim
/// existed carry the first version's shape.
const FIRST_CLAIMS_VERSION: u16 = 1;

/// What [`verify`] does with a genuine token whose host claims are at a version other than the
/// current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionPolicy {
    /// Parse it with the current claims type: the old shape still deserialises.
    Accept,
    /// Do not parse it: report [`Verified::Outdated`], so the client refreshes into the current
    /// format.
    Refresh,
    /// Refuse it as invalid.
    Reject,
}

/// A host claims type and the format version it mints, written into every token as `hv`.
///
/// Bump [`VersionedClaims::VERSION`] for any change an older token would not deserialise into
/// or would be misread under; an additive field with a serde default needs no bump.
pub trait VersionedClaims {
    /// The version [`mint`] writes. Starts at 1.
    const VERSION: u16;

    /// The policy for a genuine token at `version`. Never asked about
    /// [`VersionedClaims::VERSION`] itself, so a release cannot send its own tokens to refresh.
    ///
    /// The default refreshes older versions and rejects newer ones; a release that must read a
    /// newer version during a rolling deploy returns [`VersionPolicy::Accept`] for it.
    #[must_use]
    fn policy(version: u16) -> VersionPolicy {
        if version < Self::VERSION {
            VersionPolicy::Refresh
        } else {
            VersionPolicy::Reject
        }
    }
}

/// Introspection: every version parses as a plain JSON value.
impl VersionedClaims for serde_json::Value {
    const VERSION: u16 = FIRST_CLAIMS_VERSION;

    fn policy(_version: u16) -> VersionPolicy {
        VersionPolicy::Accept
    }
}

/// A genuine token in a format this release does not read: the client refreshes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outdated {
    /// Its token format version.
    pub ver: u8,
    /// Its host claims version.
    pub hv: u16,
    /// Expires at, in unix seconds.
    pub exp: i64,
}

/// The claims every token format carries, read before the format is known.
///
/// Must stay stable across every token and host claims version: [`verify`] reads them to decide
/// how to read the rest.
#[derive(Deserialize)]
struct Envelope {
    ver: u8,
    #[serde(default = "first_claims_version")]
    hv: u16,
    exp: i64,
}

const fn first_claims_version() -> u16 {
    FIRST_CLAIMS_VERSION
}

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
    /// The host claims version, [`VersionedClaims::VERSION`] at mint time.
    #[serde(default = "first_claims_version")]
    pub hv: u16,
    /// The issuing deployment, [`TokenProfile::issuer`].
    pub iss: String,
    /// The service the token is for, [`TokenProfile::audience`].
    pub aud: String,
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
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    /// Encoding failed.
    #[error("the access token could not be encoded")]
    Encode,
    /// The signer failed.
    #[error("the access token could not be signed")]
    Sign(#[source] SignError),
    /// The keys only verify.
    #[error("these token keys hold no signing key")]
    NoSigningKey,
    /// The host's claims use a reserved name ([`RESERVED_CLAIMS`]).
    #[error("the host claims use the reserved claim name `{0}`")]
    ReservedClaim(&'static str),
    /// Not a token these keys signed in this format: bad signature, unknown or missing `kid`,
    /// another algorithm or `typ`, another issuer or audience, another version, or unparseable
    /// claims.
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
    /// Genuine but in a token or host claims format this release refreshes; its claims are not
    /// read.
    Outdated(Outdated),
}

/// What one access token is minted for. Named fields, so a session id and an epoch, or two
/// optional strings, cannot be passed in each other's place.
#[derive(Debug, Clone, Copy)]
pub struct MintRequest<'a, C> {
    /// The subject's ref ([`crate::Subject::to_ref`]).
    pub subject: &'a str,
    /// The session the token is minted under.
    pub session: Uuid,
    /// The subject's epoch at mint time.
    pub epoch: i64,
    /// The thumbprint of the proof key the token is bound to; `None` for a bearer token.
    pub jkt: Option<&'a str>,
    /// The host's claims.
    pub claims: &'a C,
    /// How long the token lives from `now`.
    pub ttl: Duration,
}

/// Mints the token `request` describes, at `now`.
///
/// # Errors
/// [`TokenError::ReservedClaim`] if the host claims use a reserved claim name,
/// [`TokenError::NoSigningKey`] for verify-only keys, [`TokenError::Encode`] if encoding fails,
/// [`TokenError::Sign`] if the signer does.
pub async fn mint<C: Serialize + VersionedClaims>(
    keys: &TokenKeys,
    request: &MintRequest<'_, C>,
    now: OffsetDateTime,
) -> Result<SecretString, TokenError> {
    let host = request.claims;
    if let Some(name) = reserved_claim_collision(host) {
        return Err(TokenError::ReservedClaim(name));
    }
    let signer = keys.signer().ok_or(TokenError::NoSigningKey)?;
    let TokenProfile { issuer, audience } = keys.profile();
    let claims = AccessClaims {
        ver: TOKEN_VERSION,
        hv: C::VERSION,
        iss: issuer.clone(),
        aud: audience.clone(),
        sub: request.subject.to_owned(),
        sid: request.session,
        uep: request.epoch,
        cnf: request.jkt.map(|jkt| Confirmation {
            jkt: jkt.to_owned(),
        }),
        iat: now.unix_timestamp(),
        exp: (now + request.ttl).unix_timestamp(),
        jti: Uuid::now_v7().to_string(),
        host,
    };
    let public = signer.public_key();
    let header = serde_json::json!({
        "alg": public.algorithm().name(),
        "typ": TOKEN_TYPE,
        "kid": public.kid(),
    });
    let claims = serde_json::to_value(&claims).map_err(|_| TokenError::Encode)?;
    compact(&header, &claims, signer)
        .await
        .map(SecretString::from)
}

/// The JWS compact serialisation of `claims` under `header`, signed by `signer`.
pub(crate) async fn compact(
    header: &serde_json::Value,
    claims: &serde_json::Value,
    signer: &dyn TokenSigner,
) -> Result<String, TokenError> {
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let header = serde_json::to_vec(header).map_err(|_| TokenError::Encode)?;
    let claims = serde_json::to_vec(claims).map_err(|_| TokenError::Encode)?;
    let input = format!("{}.{}", b64.encode(header), b64.encode(claims));
    let signature = signer
        .sign(input.as_bytes())
        .await
        .map_err(TokenError::Sign)?;
    Ok(format!("{input}.{}", b64.encode(signature)))
}

/// Verifies `token` against `keys`, classifying a genuine but expired token as stale and a
/// genuine one in a format this release refreshes as outdated.
///
/// The key is chosen by `kid` among the keys held only, and the algorithm is the one that key was
/// configured with: trusting the header's `alg` is the JWT confusion attack (`none`, or a
/// symmetric algorithm keyed with a public key). `typ`, `iss` and `aud` are required and must
/// match.
///
/// # Errors
/// [`TokenError::Invalid`] for anything but a well-formed access token signed by a key in `keys`
/// for its profile, in a format [`TOKEN_VERSION`] and `C`'s [`VersionedClaims::policy`] admit.
pub fn verify<C: DeserializeOwned + VersionedClaims>(
    keys: &TokenKeys,
    token: &str,
    leeway: Duration,
    now: OffsetDateTime,
) -> Result<Verified<C>, TokenError> {
    let header = decode_header(token).map_err(|_| TokenError::Invalid)?;
    if header.typ.as_deref() != Some(TOKEN_TYPE) {
        return Err(TokenError::Invalid);
    }
    let (key, algorithm) = header
        .kid
        .as_deref()
        .and_then(|kid| keys.verifier(kid))
        .ok_or(TokenError::Invalid)?;
    let profile = keys.profile();
    let mut validation = Validation::new(algorithm);
    // Checked below instead, so an expired token can be told apart from a forged one.
    validation.validate_exp = false;
    // Redundant with the plain-typed fields of `AccessClaims` (a token missing one fails to
    // parse), kept so the rule holds even if a field ever becomes optional.
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    validation.set_issuer(&[&profile.issuer]);
    validation.set_audience(&[&profile.audience]);
    // Every version decision below comes after the signature check: a forger must only ever
    // see `Invalid`, never learn which formats a deployment refreshes.
    let payload = decode::<serde_json::Value>(token, key, &validation)
        .map_err(|_| TokenError::Invalid)?
        .claims;
    let envelope = Envelope::deserialize(&payload).map_err(|_| TokenError::Invalid)?;
    let outdated = Outdated {
        ver: envelope.ver,
        hv: envelope.hv,
        exp: envelope.exp,
    };
    if envelope.ver != TOKEN_VERSION {
        return if REFRESHABLE_TOKEN_VERSIONS.contains(&envelope.ver) {
            Ok(Verified::Outdated(outdated))
        } else {
            Err(TokenError::Invalid)
        };
    }
    if envelope.hv != C::VERSION {
        match C::policy(envelope.hv) {
            VersionPolicy::Accept => {}
            VersionPolicy::Refresh => return Ok(Verified::Outdated(outdated)),
            VersionPolicy::Reject => return Err(TokenError::Invalid),
        }
    }
    let claims = AccessClaims::<C>::deserialize(payload).map_err(|_| TokenError::Invalid)?;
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
    use crate::test_executor::block_on;
    use crate::token_keys::Rotation;
    use crate::token_keys::tests::{keys_from_seed, profile, signer_from_seed};
    use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
    use secrecy::ExposeSecret as _;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Claims {
        name: String,
        perms: Vec<String>,
    }

    impl VersionedClaims for Claims {
        const VERSION: u16 = 1;
    }

    /// [`Claims`] after a format change that renamed `name`: an older token no longer parses.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Renamed {
        display_name: String,
        perms: Vec<String>,
    }

    impl VersionedClaims for Renamed {
        const VERSION: u16 = 2;
    }

    /// [`Claims`] after an additive change, released with a policy that keeps reading version 1.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Extended {
        name: String,
        perms: Vec<String>,
        #[serde(default)]
        mfa: bool,
    }

    impl VersionedClaims for Extended {
        const VERSION: u16 = 2;

        fn policy(version: u16) -> VersionPolicy {
            if version == 1 {
                VersionPolicy::Accept
            } else {
                VersionPolicy::Reject
            }
        }
    }

    /// A claims type whose policy refreshes everything, its own version included.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct RefreshesAll {
        name: String,
        perms: Vec<String>,
    }

    impl VersionedClaims for RefreshesAll {
        const VERSION: u16 = 1;

        fn policy(_version: u16) -> VersionPolicy {
            VersionPolicy::Refresh
        }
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

    fn minted(keys: &TokenKeys, ttl: Duration) -> SecretString {
        block_on(mint(
            keys,
            &crate::MintRequest {
                subject: "subject-1",
                session: Uuid::nil(),
                epoch: 7,
                jkt: Some("thumbprint"),
                claims: &claims(),
                ttl,
            },
            now(),
        ))
        .expect("mint")
    }

    fn try_mint<C: Serialize + VersionedClaims>(
        keys: &TokenKeys,
        host: &C,
    ) -> Result<SecretString, TokenError> {
        block_on(mint(
            keys,
            &crate::MintRequest {
                subject: "s",
                session: Uuid::nil(),
                epoch: 1,
                jkt: None,
                claims: host,
                ttl: Duration::minutes(5),
            },
            now(),
        ))
    }

    fn check(keys: &TokenKeys, token: &str) -> Option<Verified<Claims>> {
        verify::<Claims>(keys, token, Duration::ZERO, now()).ok()
    }

    /// Re-signs `claims` under `header` with `keys`' signer, to forge a token that is genuinely
    /// signed but wrong in one respect.
    fn resigned(
        keys: &TokenKeys,
        header: &serde_json::Value,
        claims: &serde_json::Value,
    ) -> String {
        block_on(compact(header, claims, keys.signer().expect("signs"))).expect("signs")
    }

    fn payload(token: &str) -> serde_json::Value {
        let part = token.split('.').nth(1).expect("payload");
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(part)
            .expect("base64");
        serde_json::from_slice(&bytes).expect("json")
    }

    fn header_of(keys: &TokenKeys) -> serde_json::Value {
        serde_json::json!({ "alg": "EdDSA", "typ": TOKEN_TYPE, "kid": keys.current().kid() })
    }

    #[test]
    fn claims_round_trip_with_the_host_claims_flattened() {
        let keys = keys_from_seed(1);
        let token = minted(&keys, Duration::minutes(30));
        let Verified::Current(read) =
            verify::<Claims>(&keys, token.expose_secret(), Duration::seconds(30), now())
                .expect("verifies")
        else {
            panic!("a fresh token is current");
        };
        assert_eq!(
            (read.sub.as_str(), read.uep, read.ver, read.hv),
            ("subject-1", 7, TOKEN_VERSION, 1)
        );
        assert_eq!((read.iss, read.aud), (profile().issuer, profile().audience));
        assert_eq!(read.host, claims());
        assert_eq!(read.cnf.map(|cnf| cnf.jkt).as_deref(), Some("thumbprint"));
        assert_eq!(read.exp - read.iat, 1_800);
    }

    #[test]
    fn an_expired_but_genuine_token_is_stale_not_invalid() {
        let keys = keys_from_seed(1);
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
        let old = keys_from_seed(1);
        let token = minted(&old, Duration::minutes(30));
        assert_eq!(check(&keys_from_seed(2), token.expose_secret()), None);
        let rotated = TokenKeys::signing(
            profile(),
            signer_from_seed(2),
            Rotation {
                previous: Some(old.current().clone()),
                next: None,
            },
        )
        .expect("keys");
        assert!(check(&rotated, token.expose_secret()).is_some());
        let verifier_only =
            TokenKeys::verifying(profile(), old.current().clone(), Rotation::default())
                .expect("keys");
        assert!(check(&verifier_only, token.expose_secret()).is_some());
    }

    /// The point of asymmetric keys: a service holding only the public key verifies but cannot
    /// mint.
    #[test]
    fn verify_only_keys_cannot_mint() {
        let keys = TokenKeys::verifying(
            profile(),
            keys_from_seed(1).current().clone(),
            Rotation::default(),
        )
        .expect("keys");
        assert!(matches!(
            try_mint(&keys, &claims()),
            Err(TokenError::NoSigningKey)
        ));
    }

    /// The header's `alg` must never choose the algorithm: `none` would accept an unsigned token,
    /// and `HS256` keyed with the public key is the classic confusion forgery. A token with no
    /// `kid` is refused even when its signature is genuine.
    #[test]
    fn a_header_naming_another_algorithm_or_no_kid_is_invalid() {
        let keys = keys_from_seed(1);
        let token = minted(&keys, Duration::minutes(30));
        let claims = payload(token.expose_secret());
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let kid = keys.current().kid().to_owned();
        let unsigned = format!(
            "{}.{}.",
            b64.encode(format!(r#"{{"alg":"none","typ":"at+jwt","kid":"{kid}"}}"#)),
            token.expose_secret().split('.').nth(1).expect("payload")
        );
        assert_eq!(check(&keys, &unsigned), None, "alg none");
        let mut hs = Header::new(Algorithm::HS256);
        hs.kid = Some(kid);
        hs.typ = Some(TOKEN_TYPE.to_owned());
        let confused = encode(
            &hs,
            &claims,
            &EncodingKey::from_secret(keys.current().jwk().as_bytes()),
        )
        .expect("encode");
        assert_eq!(
            check(&keys, &confused),
            None,
            "HS256 keyed with the public key"
        );
        let mut no_kid = header_of(&keys);
        no_kid.as_object_mut().expect("object").remove("kid");
        assert_eq!(
            check(&keys, &resigned(&keys, &no_kid, &claims)),
            None,
            "a genuine signature with no kid"
        );
    }

    /// A key configured for one algorithm refuses a token claiming another under its `kid`.
    #[test]
    fn a_kid_only_verifies_under_its_own_algorithm() {
        let keys = keys_from_seed(1);
        let claims = payload(minted(&keys, Duration::minutes(30)).expose_secret());
        let mut header = header_of(&keys);
        header["alg"] = "ES256".into();
        assert_eq!(check(&keys, &resigned(&keys, &header, &claims)), None);
    }

    /// RFC 9068 §2.1: a genuinely signed JWT of another type (an ID token, a proof) must not
    /// pass as an access token.
    #[test]
    fn a_token_without_the_access_token_type_is_invalid() {
        let keys = keys_from_seed(1);
        let claims = payload(minted(&keys, Duration::minutes(30)).expose_secret());
        for typ in [None, Some("JWT"), Some("dpop+jwt")] {
            let mut header = header_of(&keys);
            match typ {
                Some(typ) => header["typ"] = typ.into(),
                None => {
                    header.as_object_mut().expect("object").remove("typ");
                }
            }
            assert_eq!(
                check(&keys, &resigned(&keys, &header, &claims)),
                None,
                "{typ:?}"
            );
        }
    }

    /// The gap the audit named: tokens carried no issuer or audience, so one minted by another
    /// deployment (or for another service) under the same key was accepted.
    #[test]
    fn a_token_for_another_issuer_or_audience_or_naming_neither_is_invalid() {
        let keys = keys_from_seed(1);
        let genuine = payload(minted(&keys, Duration::minutes(30)).expose_secret());
        let header = header_of(&keys);
        let mut variants = Vec::new();
        for (claim, value) in [("iss", "https://other.example"), ("aud", "another-api")] {
            let mut claims = genuine.clone();
            claims[claim] = serde_json::json!(value);
            variants.push((format!("{claim}={value}"), claims));
            let mut missing = genuine.clone();
            missing.as_object_mut().expect("object").remove(claim);
            variants.push((format!("no {claim}"), missing));
        }
        for (what, claims) in variants {
            assert_eq!(
                check(&keys, &resigned(&keys, &header, &claims)),
                None,
                "{what}"
            );
        }
        let elsewhere = TokenKeys::verifying(
            TokenProfile {
                issuer: "https://other.example".to_owned(),
                audience: profile().audience,
            },
            keys.current().clone(),
            Rotation::default(),
        )
        .expect("keys");
        let token = minted(&keys, Duration::minutes(30));
        assert_eq!(
            check(&elsewhere, token.expose_secret()),
            None,
            "the same key, another deployment"
        );
    }

    #[test]
    fn another_token_version_is_invalid() {
        let keys = keys_from_seed(1);
        let mut claims = payload(minted(&keys, Duration::minutes(30)).expose_secret());
        claims["ver"] = serde_json::json!(1);
        assert_eq!(
            check(&keys, &resigned(&keys, &header_of(&keys), &claims)),
            None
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
        impl VersionedClaims for WithAudience {
            const VERSION: u16 = 1;
        }
        let keys = keys_from_seed(1);
        let host = WithAudience {
            aud: "elsewhere".to_owned(),
        };
        assert!(matches!(
            try_mint(&keys, &host),
            Err(TokenError::ReservedClaim("aud"))
        ));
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

    /// Before host claims were versioned, a token in a format the release could no longer parse
    /// was `Invalid`, which the host answers as a sign-out: every format change signed every
    /// reader out. An older format is now outdated, and the client refreshes.
    #[test]
    fn a_genuine_token_in_an_older_host_format_is_outdated_not_invalid() {
        let keys = keys_from_seed(1);
        let token = minted(&keys, Duration::minutes(30));
        assert_eq!(
            verify::<Renamed>(&keys, token.expose_secret(), Duration::ZERO, now()).ok(),
            Some(Verified::Outdated(Outdated {
                ver: TOKEN_VERSION,
                hv: 1,
                exp: now().unix_timestamp() + 1_800,
            }))
        );
    }

    /// An outdated format wins over expiry: the expired token's claims cannot be parsed for
    /// `Stale`, and both answers send the client to refresh.
    #[test]
    fn an_expired_token_in_an_older_host_format_is_outdated() {
        let keys = keys_from_seed(1);
        let token = minted(&keys, Duration::minutes(30));
        let later = now() + Duration::hours(1);
        assert!(matches!(
            verify::<Renamed>(&keys, token.expose_secret(), Duration::ZERO, later),
            Ok(Verified::Outdated(_))
        ));
    }

    #[test]
    fn an_accepted_older_host_format_is_parsed_with_the_current_type() {
        let keys = keys_from_seed(1);
        let token = minted(&keys, Duration::minutes(30));
        let Ok(Verified::Current(read)) =
            verify::<Extended>(&keys, token.expose_secret(), Duration::ZERO, now())
        else {
            panic!("an accepted version is current");
        };
        assert_eq!(
            (read.hv, read.host.name.as_str(), read.host.mfa),
            (1, "reader", false)
        );
    }

    /// A newer host format than this release knows is refused by default: reading it needs an
    /// expand release whose policy accepts it, and refreshing would only mint the old format again.
    #[test]
    fn a_newer_or_rejected_host_format_is_invalid() {
        let keys = keys_from_seed(1);
        let mut claims = payload(minted(&keys, Duration::minutes(30)).expose_secret());
        claims["hv"] = serde_json::json!(2);
        let newer = resigned(&keys, &header_of(&keys), &claims);
        assert_eq!(check(&keys, &newer), None, "newer than the release");
        claims["hv"] = serde_json::json!(0);
        let rejected = resigned(&keys, &header_of(&keys), &claims);
        assert!(
            verify::<Extended>(&keys, &rejected, Duration::ZERO, now()).is_err(),
            "a version the policy rejects"
        );
    }

    /// Tokens minted before `hv` existed carry the first host format, so the release that adds
    /// the claim reads the tokens already in circulation instead of refreshing all of them.
    #[test]
    fn a_token_without_a_host_claims_version_is_read_at_the_first() {
        let keys = keys_from_seed(1);
        let mut claims = payload(minted(&keys, Duration::minutes(30)).expose_secret());
        claims.as_object_mut().expect("object").remove("hv");
        let legacy = resigned(&keys, &header_of(&keys), &claims);
        let Some(Verified::Current(read)) = check(&keys, &legacy) else {
            panic!("a token without hv is current at version 1");
        };
        assert_eq!(read.hv, 1);
    }

    /// The version decision must come after the signature: a forger must not learn which
    /// formats a deployment refreshes.
    #[test]
    fn a_token_in_an_older_host_format_from_another_key_is_invalid() {
        let token = minted(&keys_from_seed(1), Duration::minutes(30));
        assert!(
            verify::<Renamed>(
                &keys_from_seed(2),
                token.expose_secret(),
                Duration::ZERO,
                now()
            )
            .is_err()
        );
    }

    /// A policy that refreshed its own version would send every fresh token straight back to
    /// refresh, forever.
    #[test]
    fn the_current_host_format_never_asks_the_policy() {
        let keys = keys_from_seed(1);
        let token = minted(&keys, Duration::minutes(30));
        assert!(matches!(
            verify::<RefreshesAll>(&keys, token.expose_secret(), Duration::ZERO, now()),
            Ok(Verified::Current(_))
        ));
    }

    #[test]
    fn a_host_claim_named_hv_is_refused_at_mint() {
        #[derive(Serialize)]
        struct WithVersion {
            hv: u16,
        }
        impl VersionedClaims for WithVersion {
            const VERSION: u16 = 1;
        }
        let keys = keys_from_seed(1);
        assert!(matches!(
            try_mint(&keys, &WithVersion { hv: 9 }),
            Err(TokenError::ReservedClaim("hv"))
        ));
    }
}
