//! The lifetimes and bounds a deployment configures.

use time::Duration;

/// How long tokens and sessions live, and how long the cache trusts itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// An access token's lifetime.
    pub access_ttl: Duration,
    /// Clock skew tolerated on `exp` across replicas.
    pub leeway: Duration,
    /// A session ends after this long without a refresh.
    pub idle: Duration,
    /// A session ends this long after it began, however active.
    pub absolute: Duration,
    /// How long after its own rotation a refresh token is still honoured, absorbing a raced or
    /// interrupted rotation instead of treating an honest retry as theft.
    pub rotation_grace: Duration,
    /// How long the change feed may be silent before the cache stops trusting itself.
    pub revocation_lag: Duration,
    /// Most markers the cache holds before it stops trusting itself.
    pub cache_cap: usize,
}

impl Policy {
    /// How long a marker has to be kept: until every token minted before it has expired on its
    /// own, leeway included.
    #[must_use]
    ///
    /// Saturating: the fields are public, and an extreme one must not panic the cache or the
    /// feed that call this.
    pub fn marker_window(&self) -> Duration {
        self.access_ttl
            .saturating_add(self.leeway.saturating_mul(2))
    }
}
