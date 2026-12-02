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

impl OsFamily {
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
