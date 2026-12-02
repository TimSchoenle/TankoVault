//! A session's coarse device label: browser family and OS family, never a raw user agent.

/// The browser family a session was started from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserFamily {
    /// Microsoft Edge.
    Edge,
    /// Opera.
    Opera,
    /// Mozilla Firefox.
    Firefox,
    /// Google Chrome or another Chromium browser that does not name itself.
    Chrome,
    /// Apple Safari.
    Safari,
    /// The host's own native client.
    App,
    /// Anything else.
    Other,
}

/// The operating-system family a session was started from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsFamily {
    /// iOS or iPadOS.
    Ios,
    /// Android.
    Android,
    /// `ChromeOS`.
    ChromeOs,
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// Linux.
    Linux,
    /// Anything else.
    Other,
}

/// A session's device, as stored and shown. Two family names: enough for a reader to tell their
/// sessions apart, too little to fingerprint them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceLabel {
    /// The browser family.
    pub browser: BrowserFamily,
    /// The OS family.
    pub os: OsFamily,
}

impl BrowserFamily {
    /// The stored token.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Edge => "edge",
            Self::Opera => "opera",
            Self::Firefox => "firefox",
            Self::Chrome => "chrome",
            Self::Safari => "safari",
            Self::App => "app",
            Self::Other => "other",
        }
    }
}

impl BrowserFamily {
    /// Parses a stored token; anything unknown is [`Self::Other`], so adding a family later
    /// needs no migration of what is stored.
    #[must_use]
    pub fn parse(stored: &str) -> Self {
        [
            Self::Edge,
            Self::Opera,
            Self::Firefox,
            Self::Chrome,
            Self::Safari,
            Self::App,
        ]
        .into_iter()
        .find(|family| family.as_str() == stored)
        .unwrap_or(Self::Other)
    }
}

impl OsFamily {
    /// Parses a stored token; anything unknown is [`Self::Other`].
    #[must_use]
    pub fn parse(stored: &str) -> Self {
        [
            Self::Ios,
            Self::Android,
            Self::ChromeOs,
            Self::Windows,
            Self::MacOs,
            Self::Linux,
        ]
        .into_iter()
        .find(|family| family.as_str() == stored)
        .unwrap_or(Self::Other)
    }

    /// The stored token.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ios => "ios",
            Self::Android => "android",
            Self::ChromeOs => "chromeos",
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Linux => "linux",
            Self::Other => "other",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BrowserFamily, OsFamily};

    #[test]
    fn families_round_trip_and_unknown_tokens_read_as_other() {
        for family in [
            BrowserFamily::Edge,
            BrowserFamily::Safari,
            BrowserFamily::App,
        ] {
            assert_eq!(BrowserFamily::parse(family.as_str()), family);
        }
        for family in [OsFamily::Ios, OsFamily::ChromeOs, OsFamily::Linux] {
            assert_eq!(OsFamily::parse(family.as_str()), family);
        }
        assert_eq!(BrowserFamily::parse("netscape"), BrowserFamily::Other);
        assert_eq!(OsFamily::parse("beos"), OsFamily::Other);
    }
}
