//! Tracker ids a provider publishes for a series, the strongest identity evidence matching has.

use std::fmt;

/// A tracker whose id a provider can publish alongside a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExternalIdKind {
    /// `AniList` media id.
    AniList,
    /// `MyAnimeList` manga id.
    Mal,
    /// `MangaUpdates` series id.
    MangaUpdates,
    /// Kitsu manga id.
    Kitsu,
}

impl ExternalIdKind {
    /// Every kind, in storage order.
    pub const ALL: [Self; 4] = [Self::AniList, Self::Mal, Self::MangaUpdates, Self::Kitsu];

    /// The slug stored in `source_external_ids.kind` and used in a [`strong_id`] key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AniList => "anilist",
            Self::Mal => "mal",
            Self::MangaUpdates => "mangaupdates",
            Self::Kitsu => "kitsu",
        }
    }

    /// Returns the id trimmed if it has this tracker's shape, `None` otherwise.
    ///
    /// Scraped ids are untrusted input that later decides merges, so anything that is not a
    /// plain id (a slug, a URL, a stray label) is refused rather than stored.
    #[must_use]
    pub fn accept(self, raw: &str) -> Option<String> {
        let id = raw.trim();
        let shaped = match self {
            Self::AniList | Self::Mal | Self::Kitsu => {
                id.bytes().all(|b| b.is_ascii_digit()) && !id.starts_with('0')
            }
            Self::MangaUpdates => id.bytes().all(|b| b.is_ascii_alphanumeric()),
        };
        (shaped && !id.is_empty() && id.len() <= MAX_EXTERNAL_ID).then(|| id.to_owned())
    }
}

impl fmt::Display for ExternalIdKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Longest id accepted; real ones are well under it.
pub const MAX_EXTERNAL_ID: usize = 32;

/// The `kind:id` key matching compares, the form the facts query aggregates ids into.
#[must_use]
pub fn strong_id(kind: ExternalIdKind, id: &str) -> String {
    format!("{}:{id}", kind.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_trackers_refuse_slugs_and_padding() {
        assert_eq!(
            ExternalIdKind::AniList.accept(" 178700 "),
            Some("178700".into())
        );
        assert_eq!(ExternalIdKind::Kitsu.accept("solo-leveling"), None);
        assert_eq!(ExternalIdKind::Mal.accept("0123"), None);
        assert_eq!(ExternalIdKind::Mal.accept(""), None);
        assert_eq!(
            ExternalIdKind::MangaUpdates.accept("pb8uwds"),
            Some("pb8uwds".into())
        );
        assert_eq!(ExternalIdKind::MangaUpdates.accept("https://x/y"), None);
        assert_eq!(ExternalIdKind::AniList.accept(&"9".repeat(33)), None);
    }

    #[test]
    fn a_strong_id_key_names_its_tracker() {
        assert_eq!(strong_id(ExternalIdKind::AniList, "1"), "anilist:1");
    }
}
