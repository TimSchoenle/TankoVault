//! The refresh cookie: its name, path and attributes, which a browser enforces silently.

use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use secrecy::{ExposeSecret as _, SecretString};
use time::Duration;

/// The `__Host-`-prefixed name, used whenever cookies are `Secure`.
const HOST_NAME: &str = "__Host-refresh_token";
/// The unprefixed name, used only by the local-HTTP development opt-out.
const DEV_NAME: &str = "refresh_token";
/// The path the `__Host-` prefix *requires*. Narrowing it silently breaks the cookie.
const HOST_PATH: &str = "/";
/// The narrow path the unprefixed development cookie keeps.
const DEV_PATH: &str = "/v1/auth";

/// How a deployment issues, reads and clears its refresh cookie.
///
/// `__Host-` makes `Secure`, no `Domain`, and `Path=/` browser-enforced, closing a subdomain
/// cookie-tossing write a narrower path does not stop. It requires `Secure`, so the local-HTTP
/// opt-out keeps an unprefixed name instead, since a `__Host-` cookie without `Secure` is silently
/// dropped. The read side accepts only the name this deployment issues, never both, or a sibling
/// subdomain could plant the unprefixed name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshCookie {
    secure: bool,
}

impl RefreshCookie {
    /// The cookie for a deployment whose cookies are `Secure` (`true`) or not.
    #[must_use]
    pub fn new(secure: bool) -> Self {
        Self { secure }
    }

    /// The name this deployment issues.
    #[must_use]
    pub fn name(self) -> &'static str {
        if self.secure { HOST_NAME } else { DEV_NAME }
    }

    /// The path this deployment issues it at.
    #[must_use]
    pub fn path(self) -> &'static str {
        if self.secure { HOST_PATH } else { DEV_PATH }
    }

    /// The `Set-Cookie` carrying `value` for `max_age`.
    #[must_use]
    pub fn build(self, value: &SecretString, max_age: Duration) -> Cookie<'static> {
        // Deliberate unwrapping: the refresh token exists to be handed to the browser in this
        // header, and `Cookie::build` needs an owned `String`.
        Cookie::build((self.name(), value.expose_secret().to_owned()))
            .http_only(true)
            .secure(self.secure)
            .same_site(SameSite::Strict)
            .path(self.path())
            .max_age(max_age)
            .build()
    }

    /// The `Set-Cookie` that clears it, built to the same rules as the one that set it, and
    /// expired at once so it deletes the cookie however it is emitted.
    ///
    /// `Secure` tracks the deployment instead of being pinned to `true`: a `Secure` removal over
    /// plain HTTP is ignored, so the local-HTTP opt-out could never clear its cookie.
    #[must_use]
    pub fn removal(self) -> Cookie<'static> {
        Cookie::build((self.name(), ""))
            .http_only(true)
            .secure(self.secure)
            .same_site(SameSite::Strict)
            .path(self.path())
            .max_age(Duration::ZERO)
            .build()
    }

    /// The presented refresh token, wrapped the moment it leaves the jar.
    #[must_use]
    pub fn read(self, jar: &CookieJar) -> Option<SecretString> {
        jar.get(self.name()).map(|c| SecretString::from(c.value()))
    }
}

#[cfg(test)]
mod tests {
    use super::{DEV_NAME, DEV_PATH, HOST_NAME, HOST_PATH, RefreshCookie};

    /// A `__Host-` cookie without `Secure` is refused, and that applies to the removal too.
    ///
    /// The bug: the removal cookie omitted `Secure`, so the browser silently dropped it in any
    /// `cookie_secure` deployment: the family was revoked server-side, but the user's cookie
    /// jar still held a value that looked "logged in".
    #[test]
    fn the_logout_removal_carries_the_attributes_the_host_prefix_requires() {
        let secure = RefreshCookie::new(true).removal();
        assert_eq!(secure.secure(), Some(true), "__Host- removal needs Secure");
        assert_eq!(secure.path(), Some(HOST_PATH));
        assert_eq!(secure.http_only(), Some(true));
        assert!(
            secure.domain().is_none(),
            "a Domain would have the __Host- removal refused as well"
        );

        let dev = RefreshCookie::new(false).removal();
        assert_eq!(
            dev.secure(),
            Some(false),
            "a Secure removal over local HTTP is ignored, so logout would never clear it"
        );
    }

    /// The `__Host-` prefix is only honoured at `Path=/`, and a browser that refuses the cookie
    /// says nothing about it.
    ///
    /// Narrowing the path while keeping the prefixed name passes every server-side test: the
    /// browser just silently drops the cookie, so sign-in appears to work and every
    /// refresh answers 401 forever after, with nothing to explain why.
    #[test]
    fn the_host_prefixed_name_is_only_ever_issued_at_the_root_path() {
        let cookie = RefreshCookie::new(true);
        assert_eq!(cookie.name(), HOST_NAME);
        assert_eq!(
            cookie.path(),
            HOST_PATH,
            "a `__Host-` cookie at any path but `/` is silently refused by the browser"
        );
        assert!(cookie.name().starts_with("__Host-"));
    }

    /// The development opt-out keeps the unprefixed name, because a `__Host-` cookie without
    /// `Secure` is refused too, and `cookie_secure = false` exists precisely to omit `Secure`.
    #[test]
    fn the_insecure_opt_out_keeps_the_unprefixed_name_and_the_narrow_path() {
        let cookie = RefreshCookie::new(false);
        assert_eq!(cookie.name(), DEV_NAME);
        assert_eq!(cookie.path(), DEV_PATH);
        assert!(
            !cookie.name().starts_with("__Host-"),
            "the prefix requires `Secure`, which this configuration deliberately omits"
        );
    }

    /// The review caught it: the removal carried no `Max-Age`, so emitted directly (not through
    /// `CookieJar::remove`) it left an empty session cookie in the browser instead of deleting it.
    #[test]
    fn the_removal_expires_the_cookie_in_both_configurations() {
        for secure in [true, false] {
            assert_eq!(
                RefreshCookie::new(secure).removal().max_age(),
                Some(time::Duration::ZERO)
            );
        }
    }

    /// The two configurations must not share a name, or a `Secure` deployment would also
    /// honour a cookie a sibling subdomain could have written, reopening the cookie-tossing
    /// hole the prefix exists to close.
    #[test]
    fn the_secure_and_insecure_names_are_distinct() {
        assert_ne!(
            RefreshCookie::new(true).name(),
            RefreshCookie::new(false).name()
        );
    }
}
