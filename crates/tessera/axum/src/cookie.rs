//! The refresh cookie: its name, path and attributes, which a browser enforces silently.

use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use secrecy::{ExposeSecret as _, SecretString};
use time::Duration;

/// The default name. `__Host-` makes `Secure`, no `Domain` and `Path=/` browser-enforced.
const HOST_NAME: &str = "__Host-refresh_token";
/// The path the `__Host-` prefix *requires*. Narrowing it silently breaks the cookie.
const HOST_PATH: &str = "/";

/// Why a refresh cookie configuration was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CookieError {
    /// The name is empty or holds a character a cookie name may not.
    #[error("the refresh cookie name is not a valid cookie name")]
    Name,
    /// A `__Host-` name at a path other than `/`, which a browser refuses without saying so.
    #[error("a __Host- refresh cookie must be at Path=/")]
    HostPrefix,
    /// The path does not start with `/`.
    #[error("the refresh cookie path must start with /")]
    Path,
}

/// How a deployment issues, reads and clears its refresh cookie.
///
/// Always `Secure`, `HttpOnly` and `SameSite=Strict`. There is no plain-HTTP mode: browsers
/// accept `Secure` cookies from `http://localhost`, and anywhere else a refresh token sent in the
/// clear is a stolen session. `__Host-` (the default name) also closes a subdomain
/// cookie-tossing write a narrower path does not stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshCookie {
    name: String,
    path: String,
}

impl Default for RefreshCookie {
    /// `__Host-refresh_token` at `/`.
    fn default() -> Self {
        Self {
            name: HOST_NAME.to_owned(),
            path: HOST_PATH.to_owned(),
        }
    }
}

impl RefreshCookie {
    /// A cookie named `name` at `path`.
    ///
    /// # Errors
    /// [`CookieError`] for a name a cookie may not carry, a path not starting with `/`, or a
    /// `__Host-` name away from `/`: a browser would drop that cookie silently.
    pub fn custom(name: &str, path: &str) -> Result<Self, CookieError> {
        let valid_name = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&b));
        if !valid_name {
            return Err(CookieError::Name);
        }
        if !path.starts_with('/') || path.bytes().any(|b| b == b';' || b.is_ascii_control()) {
            return Err(CookieError::Path);
        }
        if name.starts_with("__Host-") && path != HOST_PATH {
            return Err(CookieError::HostPrefix);
        }
        Ok(Self {
            name: name.to_owned(),
            path: path.to_owned(),
        })
    }

    /// The name this deployment issues.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The path this deployment issues it at.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The `Set-Cookie` carrying `value` for `max_age`.
    #[must_use]
    pub fn build(&self, value: &SecretString, max_age: Duration) -> Cookie<'static> {
        // Deliberate unwrapping: the refresh token exists to be handed to the browser in this
        // header, and `Cookie::build` needs an owned `String`.
        Cookie::build((self.name.clone(), value.expose_secret().to_owned()))
            .http_only(true)
            .secure(true)
            .same_site(SameSite::Strict)
            .path(self.path.clone())
            .max_age(max_age)
            .build()
    }

    /// The `Set-Cookie` that clears it, built to the same rules as the one that set it, and
    /// expired at once so it deletes the cookie however it is emitted.
    #[must_use]
    pub fn removal(&self) -> Cookie<'static> {
        Cookie::build((self.name.clone(), ""))
            .http_only(true)
            .secure(true)
            .same_site(SameSite::Strict)
            .path(self.path.clone())
            .max_age(Duration::ZERO)
            .build()
    }

    /// The presented refresh token, wrapped the moment it leaves the jar.
    #[must_use]
    pub fn read(&self, jar: &CookieJar) -> Option<SecretString> {
        jar.get(&self.name).map(|c| SecretString::from(c.value()))
    }
}

#[cfg(test)]
mod tests {
    use super::{CookieError, HOST_NAME, HOST_PATH, RefreshCookie};
    use secrecy::SecretString;
    use time::Duration;

    /// A `__Host-` cookie without `Secure` is refused, and that applies to the removal too.
    ///
    /// The bug: the removal cookie omitted `Secure`, so the browser silently dropped it in any
    /// `cookie_secure` deployment: the family was revoked server-side, but the user's cookie
    /// jar still held a value that looked "logged in".
    #[test]
    fn the_logout_removal_carries_the_attributes_the_host_prefix_requires() {
        let removal = RefreshCookie::default().removal();
        assert_eq!(removal.secure(), Some(true), "__Host- removal needs Secure");
        assert_eq!(removal.path(), Some(HOST_PATH));
        assert_eq!(removal.http_only(), Some(true));
        assert!(
            removal.domain().is_none(),
            "a Domain would have the __Host- removal refused as well"
        );
    }

    /// The decision this pins: no refresh cookie, default or configured, is ever issued or
    /// cleared without `Secure`, so a refresh token never crosses plain HTTP.
    #[test]
    fn every_refresh_cookie_is_secure() {
        let value = SecretString::from("v");
        for cookie in [
            RefreshCookie::default(),
            RefreshCookie::custom("session", "/auth").expect("valid"),
        ] {
            assert_eq!(
                cookie.build(&value, Duration::minutes(5)).secure(),
                Some(true)
            );
            assert_eq!(cookie.removal().secure(), Some(true));
        }
    }

    /// The `__Host-` prefix is only honoured at `Path=/`, and a browser that refuses the cookie
    /// says nothing about it.
    ///
    /// Narrowing the path while keeping the prefixed name passes every server-side test: the
    /// browser just silently drops the cookie, so sign-in appears to work and every
    /// refresh answers 401 forever after, with nothing to explain why.
    #[test]
    fn the_host_prefixed_name_is_only_ever_issued_at_the_root_path() {
        let cookie = RefreshCookie::default();
        assert_eq!(cookie.name(), HOST_NAME);
        assert_eq!(
            cookie.path(),
            HOST_PATH,
            "a `__Host-` cookie at any path but `/` is silently refused by the browser"
        );
    }

    /// The review caught it: the removal carried no `Max-Age`, so emitted directly (not through
    /// `CookieJar::remove`) it left an empty session cookie in the browser instead of deleting it.
    #[test]
    fn the_removal_expires_the_cookie() {
        assert_eq!(
            RefreshCookie::default().removal().max_age(),
            Some(Duration::ZERO)
        );
    }

    /// A configured name keeps the prefix's rules: a browser drops a `__Host-` cookie away from
    /// `Path=/` without a word.
    ///
    /// The bug this pins: a configurable name would let a deployment set `__Host-session` at
    /// `/auth`, and every sign-in would appear to work while no refresh ever succeeded.
    #[test]
    fn a_configured_name_keeps_its_prefix_rules() {
        assert_eq!(
            RefreshCookie::custom("__Host-session", "/auth"),
            Err(CookieError::HostPrefix)
        );
        assert_eq!(
            RefreshCookie::custom("bad name", "/"),
            Err(CookieError::Name)
        );
        assert_eq!(
            RefreshCookie::custom("session", "auth"),
            Err(CookieError::Path)
        );
        let custom = RefreshCookie::custom("__Host-session", "/").expect("valid");
        assert_eq!((custom.name(), custom.path()), ("__Host-session", "/"));
        assert_eq!(
            RefreshCookie::custom(HOST_NAME, HOST_PATH),
            Ok(RefreshCookie::default())
        );
    }
}
