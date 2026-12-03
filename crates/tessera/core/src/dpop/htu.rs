//! The `htu` comparison form (RFC 9449 §4.3).

use url::Url;

/// `uri` in the form proofs are compared in: scheme and host lower-cased, the default port
/// dropped, the query and fragment removed. `None` for anything but an absolute `http(s)` URI
/// without credentials.
#[must_use]
pub fn normalise_htu(uri: &str) -> Option<String> {
    let mut url = Url::parse(uri).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::normalise_htu;

    #[test]
    fn case_default_port_query_and_fragment_do_not_matter() {
        let canonical = normalise_htu("https://reader.example/v1/me").expect("valid");
        for same in [
            "HTTPS://Reader.Example/v1/me",
            "https://reader.example:443/v1/me",
            "https://reader.example/v1/me?page=2",
            "https://reader.example/v1/me#top",
        ] {
            assert_eq!(
                normalise_htu(same).as_deref(),
                Some(canonical.as_str()),
                "{same}"
            );
        }
        assert_ne!(
            normalise_htu("https://reader.example/v1/ME"),
            Some(canonical.clone())
        );
        assert_ne!(
            normalise_htu("https://reader.example:8443/v1/me"),
            Some(canonical)
        );
    }

    #[test]
    fn only_absolute_http_uris_without_credentials_are_accepted() {
        assert_eq!(normalise_htu("/v1/me"), None);
        assert_eq!(normalise_htu("ftp://reader.example/v1/me"), None);
        assert_eq!(normalise_htu("https://user:pw@reader.example/v1/me"), None);
    }
}
