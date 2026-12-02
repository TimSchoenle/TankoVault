//! Reducing a user agent to a coarse device label.

use tessera_core::{BrowserFamily, DeviceLabel, OsFamily};

/// The browser and OS family `user_agent` names, by ordered substring tests.
///
/// Order is the whole algorithm: Edge's agent also says Chrome and Safari, and an iPad's says
/// Mac OS X, so the more specific token is tested first. Anything unrecognised is `Other`; the
/// label is a hint for the reader, never an input to a decision.
#[must_use]
pub fn classify(user_agent: &str) -> DeviceLabel {
    let has = |token: &str| user_agent.contains(token);
    let browser = if has("Edg/") {
        BrowserFamily::Edge
    } else if has("OPR/") {
        BrowserFamily::Opera
    } else if has("FxiOS") || has("Firefox/") {
        BrowserFamily::Firefox
    } else if has("CriOS") || has("Chrome/") {
        BrowserFamily::Chrome
    } else if has("Safari/") {
        BrowserFamily::Safari
    } else {
        BrowserFamily::Other
    };
    let os = if has("iPhone") || has("iPad") || has("iPod") {
        OsFamily::Ios
    } else if has("Android") {
        OsFamily::Android
    } else if has("CrOS") {
        OsFamily::ChromeOs
    } else if has("Windows") {
        OsFamily::Windows
    } else if has("Mac OS X") || has("Macintosh") {
        OsFamily::MacOs
    } else if has("Linux") {
        OsFamily::Linux
    } else {
        OsFamily::Other
    };
    DeviceLabel { browser, os }
}

#[cfg(test)]
mod tests {
    use super::classify;
    use tessera_core::{BrowserFamily as B, OsFamily as O};

    #[test]
    fn real_user_agents_reduce_to_the_right_families() {
        let fixtures = [
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
                B::Edge,
                O::Windows,
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 OPR/115.0.0.0",
                B::Opera,
                O::Windows,
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
                B::Firefox,
                O::Linux,
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/133.0 Mobile/15E148 Safari/605.1.15",
                B::Firefox,
                O::Ios,
            ),
            (
                "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
                B::Chrome,
                O::Android,
            ),
            (
                "Mozilla/5.0 (iPad; CPU OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.0.0 Mobile/15E148 Safari/604.1",
                B::Chrome,
                O::Ios,
            ),
            (
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15",
                B::Safari,
                O::MacOs,
            ),
            (
                "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                B::Chrome,
                O::ChromeOs,
            ),
            ("curl/8.5.0", B::Other, O::Other),
            ("", B::Other, O::Other),
        ];
        for (agent, browser, os) in fixtures {
            let label = classify(agent);
            assert_eq!((label.browser, label.os), (browser, os), "{agent}");
        }
    }
}
