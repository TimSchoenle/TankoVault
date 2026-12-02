//! The host's subject: whoever a session belongs to, written as a text ref.

use std::borrow::Cow;
use std::fmt::Debug;
use std::hash::Hash;

/// The host's subject type.
///
/// The ref is stored, sent in the `sub` claim, and compared byte for byte with what the host's
/// database triggers pass when they bump an epoch. It must be canonical: two spellings of one
/// subject would mean a bump that never reaches the tokens it should make stale, with no error
/// anywhere.
pub trait Subject: Clone + Eq + Hash + Debug + Send + Sync + 'static {
    /// The canonical ref. Must satisfy [`valid_ref`].
    fn to_ref(&self) -> Cow<'_, str>;

    /// Parses a ref; `None` if it names no subject of this host.
    fn from_ref(subject_ref: &str) -> Option<Self>;
}

/// Whether `subject_ref` is acceptable: 1 to 128 bytes, no whitespace or control characters.
///
/// Whitespace is refused because the likeliest non-canonical spelling of a ref is a padded one.
#[must_use]
pub fn valid_ref(subject_ref: &str) -> bool {
    (1..=128).contains(&subject_ref.len())
        && !subject_ref
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::valid_ref;

    #[test]
    fn refs_must_be_short_and_free_of_whitespace_and_control_characters() {
        assert!(valid_ref("0192f0c4-3b1e-7d2a-9f00-1234567890ab"));
        assert!(!valid_ref(""));
        assert!(!valid_ref(&"a".repeat(129)));
        assert!(!valid_ref(" padded"));
        assert!(!valid_ref("line\nbreak"));
        assert!(!valid_ref("nul\u{0}"));
    }
}
