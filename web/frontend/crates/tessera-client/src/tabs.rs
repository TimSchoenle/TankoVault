//! The protocol browser tabs use to share one refresh.
//!
//! Every tab of a browser profile holds the same refresh cookie, so tabs refreshing on their
//! own race each other's rotations. Before refreshing, a tab announces a [`TabMessage::Intent`]
//! and waits [`ELECTION_MS`]; the earliest claim refreshes and broadcasts the new token, the
//! others adopt it. This only saves requests; it is not mutual exclusion. Overlapping refreshes
//! can leave the browser holding a cookie the server already rotated away, so the host must also
//! serialise the requests themselves (the web app holds a Web Lock around each).

use serde::{Deserialize, Serialize};
use std::fmt;

/// The `BroadcastChannel` name the messages travel on.
pub const CHANNEL: &str = "tessera-session";

/// How long a tab waits after announcing an intent before deciding whether it leads.
pub const ELECTION_MS: u32 = 75;

/// How long a tab that lost the election waits for the leader's token before refreshing itself.
pub const FOLLOWER_WAIT_MS: u32 = 5_000;

/// How long a claim stays relevant; older ones belong to an election already decided.
pub const CLAIM_WINDOW_MS: f64 = 5_000.0;

/// A message between tabs, serialised as JSON.
///
/// Anything running on the origin can read and post on the channel, `Token`'s credential
/// included. That grants an injected script nothing it lacks already (it can call the refresh
/// endpoint itself, with the cookie), but receivers must still treat every message as untrusted
/// input: the host validates a token before adopting it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TabMessage {
    /// `tab` is about to refresh, having decided to at `at_ms`.
    Intent {
        /// The announcing tab.
        tab: u64,
        /// When it decided, in epoch milliseconds.
        at_ms: f64,
    },
    /// `tab` holds a new access token; the others adopt it.
    Token {
        /// The sending tab.
        tab: u64,
        /// The token itself.
        access_token: String,
        /// When it expires, in epoch milliseconds on the sender's clock. Tabs share one device
        /// clock, so a receiver can use it as it is, however late the message arrives.
        expires_at_ms: f64,
    },
    /// `tab` signed out, or learned that the session is gone.
    SignedOut {
        /// The sending tab.
        tab: u64,
        /// The `sid` of the session that ended, when known, so a receiver holding no token can
        /// still refuse a late renewal of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sid: Option<String>,
    },
}

impl TabMessage {
    /// The tab that sent this message.
    pub fn tab(&self) -> u64 {
        match self {
            Self::Intent { tab, .. } | Self::Token { tab, .. } | Self::SignedOut { tab, .. } => {
                *tab
            }
        }
    }

    /// The wire form, or `None` if it cannot be serialised.
    pub fn encode(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Parses a received message; `None` for anything that is not one.
    pub fn decode(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// Redacts the token: a message logged by accident must not carry a credential.
impl fmt::Debug for TabMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Intent { tab, at_ms } => f
                .debug_struct("Intent")
                .field("tab", tab)
                .field("at_ms", at_ms)
                .finish(),
            Self::Token {
                tab, expires_at_ms, ..
            } => f
                .debug_struct("Token")
                .field("tab", tab)
                .field("access_token", &"<redacted>")
                .field("expires_at_ms", expires_at_ms)
                .finish(),
            Self::SignedOut { tab, sid } => f
                .debug_struct("SignedOut")
                .field("tab", tab)
                .field("sid", sid)
                .finish(),
        }
    }
}

/// One tab's intent to refresh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Claim {
    /// When the tab decided, in epoch milliseconds.
    pub at_ms: f64,
    /// The tab, which breaks ties between claims made in the same millisecond.
    pub tab: u64,
}

impl Claim {
    fn precedes(self, other: Self) -> bool {
        (self.at_ms, self.tab) < (other.at_ms, other.tab)
    }
}

/// The claims a tab has seen recently, and who among them refreshes.
#[derive(Debug, Default)]
pub struct Election {
    claims: Vec<Claim>,
}

impl Election {
    /// Records `claim` (this tab's or a peer's), forgetting claims older than the window.
    pub fn record(&mut self, claim: Claim, now_ms: f64) {
        self.claims.retain(|c| now_ms - c.at_ms <= CLAIM_WINDOW_MS);
        self.claims.push(claim);
    }

    /// Whether `mine` is the earliest recent claim among the other tabs', so this tab should
    /// refresh. This tab's own earlier claims never count against it.
    pub fn leads(&self, mine: Claim, now_ms: f64) -> bool {
        !self
            .claims
            .iter()
            .any(|c| c.tab != mine.tab && now_ms - c.at_ms <= CLAIM_WINDOW_MS && c.precedes(mine))
    }

    /// Forgets `tab`'s claims once it has answered (a token or a sign-out): its election is
    /// decided.
    pub fn forget(&mut self, tab: u64) {
        self.claims.retain(|c| c.tab != tab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_through_their_wire_form() {
        for message in [
            TabMessage::Intent {
                tab: 7,
                at_ms: 1_000.5,
            },
            TabMessage::Token {
                tab: 7,
                access_token: "a.b.c".to_owned(),
                expires_at_ms: 9.0,
            },
            TabMessage::SignedOut { tab: 7, sid: None },
            TabMessage::SignedOut {
                tab: 7,
                sid: Some("s".to_owned()),
            },
        ] {
            let wire = message.encode().expect("encodes");
            assert_eq!(TabMessage::decode(&wire), Some(message));
        }
        assert_eq!(TabMessage::decode("not json"), None);
        assert_eq!(TabMessage::decode(r#"{"kind":"unknown","tab":1}"#), None);
    }

    #[test]
    fn debug_output_never_contains_the_token() {
        let message = TabMessage::Token {
            tab: 1,
            access_token: "secret.token.value".to_owned(),
            expires_at_ms: 9.0,
        };
        assert!(!format!("{message:?}").contains("secret"));
    }

    #[test]
    fn the_earliest_claim_leads_and_the_tab_id_breaks_ties() {
        let mut election = Election::default();
        let early = Claim {
            at_ms: 100.0,
            tab: 9,
        };
        let late = Claim {
            at_ms: 110.0,
            tab: 1,
        };
        let tie = Claim {
            at_ms: 100.0,
            tab: 2,
        };
        election.record(early, 110.0);
        election.record(late, 110.0);
        assert!(election.leads(early, 120.0));
        assert!(!election.leads(late, 120.0));

        election.record(tie, 110.0);
        assert!(election.leads(tie, 120.0));
        assert!(!election.leads(early, 120.0));
    }

    /// The bug the review caught: a tab recorded its own claim on every refresh, so a second
    /// refresh within the window (a backoff retry two seconds later) lost the election to its
    /// own earlier claim and stalled five seconds waiting for a token nobody would send.
    #[test]
    fn a_tab_never_loses_to_its_own_earlier_claim() {
        let mut election = Election::default();
        election.record(
            Claim {
                at_ms: 100.0,
                tab: 3,
            },
            100.0,
        );
        let retry = Claim {
            at_ms: 2_100.0,
            tab: 3,
        };
        election.record(retry, 2_100.0);
        assert!(election.leads(retry, 2_200.0));
    }

    #[test]
    fn an_answered_tab_no_longer_wins_elections() {
        let mut election = Election::default();
        election.record(
            Claim {
                at_ms: 100.0,
                tab: 1,
            },
            100.0,
        );
        let mine = Claim {
            at_ms: 200.0,
            tab: 2,
        };
        election.record(mine, 200.0);
        assert!(!election.leads(mine, 250.0));
        election.forget(1);
        assert!(election.leads(mine, 250.0));
    }

    /// A claim from an election long decided must not stop a tab from ever leading again.
    #[test]
    fn stale_claims_are_ignored_and_forgotten() {
        let mut election = Election::default();
        election.record(Claim { at_ms: 0.0, tab: 1 }, 0.0);
        let mine = Claim {
            at_ms: 10_000.0,
            tab: 2,
        };
        assert!(election.leads(mine, 10_000.0));
        election.record(mine, 10_000.0);
        assert_eq!(election.claims, vec![mine]);
    }
}
