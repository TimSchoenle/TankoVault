//! The revocation cache: what each API instance knows about stale tokens and ended sessions,
//! so a request needs no database read to be refused.
//!
//! It holds markers, never tokens: per subject, the lowest epoch still current; per session, that
//! it ended. A marker is kept for [`Policy::marker_window`] after its change, because every token
//! minted before the change expires on its own within that window, after which the marker can
//! no longer change any answer.

use crate::policy::Policy;
use arc_swap::ArcSwap;
use std::collections::HashMap;
use time::OffsetDateTime;
use uuid::Uuid;

/// The epoch written for a subject that no longer exists: above every token's.
const TOMBSTONE: i64 = i64::MAX;

/// What the cache says about one token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Neither stale nor ended, as far as the cache knows.
    Current,
    /// Minted before its subject's latest epoch; the client refreshes.
    Stale,
    /// Its session ended; a refresh will fail too.
    SessionEnded,
    /// The cache cannot vouch for anything; ask the database.
    Degraded,
}

/// Whether the cache's markers can be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Loaded and following the change feed.
    Healthy,
    /// Not loaded yet, the feed went quiet, or the cap was exceeded; since when.
    Degraded {
        /// When the cache stopped trusting itself.
        since: OffsetDateTime,
    },
}

/// One change from the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The subject's epoch reached `epoch` at `at`.
    Epoch {
        /// The subject's ref.
        subject: String,
        /// The new epoch.
        epoch: i64,
        /// When it was bumped.
        at: OffsetDateTime,
    },
    /// The session ended at `at`.
    SessionEnded {
        /// The session.
        session: Uuid,
        /// When it ended.
        at: OffsetDateTime,
    },
    /// The subject was deleted at `at`; every token it holds is stale for good.
    SubjectGone {
        /// The subject's ref.
        subject: String,
        /// When it was deleted.
        at: OffsetDateTime,
    },
}

#[derive(Debug, Clone, Copy)]
struct Marker<T> {
    value: T,
    evict_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
struct Snapshot {
    floors: HashMap<Box<str>, Marker<i64>>,
    ended: HashMap<Uuid, Marker<()>>,
    health: Health,
}

impl Snapshot {
    fn degraded(since: OffsetDateTime) -> Self {
        Self {
            floors: HashMap::new(),
            ended: HashMap::new(),
            health: Health::Degraded { since },
        }
    }

    fn len(&self) -> usize {
        self.floors.len() + self.ended.len()
    }

    fn record(&mut self, event: Event, policy: &Policy) {
        let window = policy.marker_window();
        // Saturating: an extreme window keeps a marker until the end of time, never panics.
        match event {
            Event::Epoch { subject, epoch, at } => {
                self.raise(subject, epoch, at.saturating_add(window));
            }
            Event::SubjectGone { subject, at } => {
                self.raise(subject, TOMBSTONE, at.saturating_add(window));
            }
            Event::SessionEnded { session, at } => {
                self.ended.insert(
                    session,
                    Marker {
                        value: (),
                        evict_at: at.saturating_add(window),
                    },
                );
            }
        }
    }

    /// Merges by maximum, so a duplicate or reordered notification never lowers a floor.
    fn raise(&mut self, subject: String, epoch: i64, evict_at: OffsetDateTime) {
        let marker = self
            .floors
            .entry(subject.into_boxed_str())
            .or_insert(Marker {
                value: epoch,
                evict_at,
            });
        if epoch >= marker.value {
            marker.value = epoch;
            marker.evict_at = marker.evict_at.max(evict_at);
        }
    }

    fn enforce_cap(&mut self, policy: &Policy, now: OffsetDateTime) {
        if self.len() > policy.cache_cap {
            self.health = Health::Degraded { since: now };
        }
    }
}

/// The per-instance cache. Reads are lock-free; each write swaps in a modified copy.
pub struct RevocationCache {
    policy: Policy,
    snapshot: ArcSwap<Snapshot>,
}

impl RevocationCache {
    /// An empty cache, degraded until the first [`Self::load`].
    #[must_use]
    pub fn new(policy: Policy, now: OffsetDateTime) -> Self {
        Self {
            policy,
            snapshot: ArcSwap::from_pointee(Snapshot::degraded(now)),
        }
    }

    /// The verdict on a token for `subject` in `session`, minted at `epoch`.
    #[must_use]
    pub fn verdict(
        &self,
        subject: &str,
        session: Uuid,
        epoch: i64,
        now: OffsetDateTime,
    ) -> Verdict {
        let snapshot = self.snapshot.load();
        if snapshot.health != Health::Healthy {
            return Verdict::Degraded;
        }
        if snapshot
            .ended
            .get(&session)
            .is_some_and(|marker| marker.evict_at > now)
        {
            return Verdict::SessionEnded;
        }
        match snapshot.floors.get(subject) {
            Some(marker) if marker.evict_at > now && marker.value > epoch => Verdict::Stale,
            _ => Verdict::Current,
        }
    }

    /// Merges a full reload from storage (startup, or after reconnecting the feed) into the
    /// markers held, and trusts the result unless it exceeds the cap.
    ///
    /// Merged, never replaced: a notification applied between the caller's storage read and this
    /// call is newer than the read, and replacing would drop it, admitting a token its session
    /// no longer allows until the next reload. Markers already held that the read did not see
    /// are harmless: each lapses on its own window. The caller must start listening to the feed
    /// before it reads storage, so every change lands in one or the other.
    pub fn load(&self, events: impl IntoIterator<Item = Event>, now: OffsetDateTime) {
        let events: Vec<Event> = events.into_iter().collect();
        self.snapshot.rcu(|current| {
            let mut next = Snapshot::clone(current);
            next.health = Health::Healthy;
            for event in &events {
                next.record(event.clone(), &self.policy);
            }
            next.enforce_cap(&self.policy, now);
            next
        });
    }

    /// Records one change from the feed.
    pub fn apply(&self, event: &Event, now: OffsetDateTime) {
        self.snapshot.rcu(|current| {
            let mut next = Snapshot::clone(current);
            next.record(event.clone(), &self.policy);
            next.enforce_cap(&self.policy, now);
            next
        });
    }

    /// Stops trusting the markers until the next [`Self::load`]: the feed was lost or went quiet.
    pub fn mark_degraded(&self, now: OffsetDateTime) {
        self.snapshot.rcu(|current| {
            if let Health::Degraded { .. } = current.health {
                return Snapshot::clone(current);
            }
            Snapshot {
                health: Health::Degraded { since: now },
                ..Snapshot::clone(current)
            }
        });
    }

    /// Drops markers whose window has passed.
    pub fn sweep(&self, now: OffsetDateTime) {
        self.snapshot.rcu(|current| {
            let mut next = Snapshot::clone(current);
            next.floors.retain(|_, marker| marker.evict_at > now);
            next.ended.retain(|_, marker| marker.evict_at > now);
            next
        });
    }

    /// Whether the markers can be trusted.
    #[must_use]
    pub fn health(&self) -> Health {
        self.snapshot.load().health
    }

    /// How many markers are held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.snapshot.load().len()
    }

    /// Whether no markers are held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn policy(cap: usize) -> Policy {
        Policy {
            access_ttl: Duration::minutes(30),
            leeway: Duration::seconds(30),
            idle: Duration::days(30),
            absolute: Duration::days(90),
            rotation_grace: Duration::seconds(60),
            revocation_lag: Duration::seconds(5),
            cache_cap: cap,
        }
    }

    fn t0() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp")
    }

    fn epoch(subject: &str, epoch: i64) -> Event {
        Event::Epoch {
            subject: subject.to_owned(),
            epoch,
            at: t0(),
        }
    }

    fn loaded(events: Vec<Event>) -> RevocationCache {
        let cache = RevocationCache::new(policy(100), t0());
        cache.load(events, t0());
        cache
    }

    /// The review caught it: the policy's fields are public, and a window of `Duration::MAX`
    /// added to an event's time overflowed and panicked the cache.
    #[test]
    fn an_extreme_window_keeps_the_marker_instead_of_panicking() {
        let extreme = Policy {
            access_ttl: Duration::MAX,
            leeway: Duration::MAX,
            ..policy(100)
        };
        let cache = RevocationCache::new(extreme, t0());
        cache.load(vec![epoch("u", 5)], t0());
        cache.sweep(t0() + Duration::days(36_500));
        assert_eq!(
            cache.verdict("u", Uuid::nil(), 4, t0() + Duration::days(36_500)),
            Verdict::Stale
        );
    }

    /// Before its first load the cache knows nothing, and "nothing known" must not read as
    /// "nothing revoked".
    #[test]
    fn an_unloaded_or_degraded_cache_vouches_for_nothing() {
        let cache = RevocationCache::new(policy(100), t0());
        assert_eq!(cache.verdict("u", Uuid::nil(), 1, t0()), Verdict::Degraded);
        cache.load(Vec::new(), t0());
        assert_eq!(cache.verdict("u", Uuid::nil(), 1, t0()), Verdict::Current);
        cache.mark_degraded(t0());
        assert_eq!(cache.verdict("u", Uuid::nil(), 1, t0()), Verdict::Degraded);
    }

    #[test]
    fn a_token_below_the_floor_is_stale_and_at_the_floor_is_current() {
        let cache = loaded(vec![epoch("u", 5)]);
        assert_eq!(cache.verdict("u", Uuid::nil(), 4, t0()), Verdict::Stale);
        assert_eq!(cache.verdict("u", Uuid::nil(), 5, t0()), Verdict::Current);
        assert_eq!(
            cache.verdict("other", Uuid::nil(), 1, t0()),
            Verdict::Current
        );
    }

    #[test]
    fn an_ended_session_is_refused_whatever_its_epoch() {
        let session = Uuid::now_v7();
        let cache = loaded(Vec::new());
        cache.apply(&Event::SessionEnded { session, at: t0() }, t0());
        assert_eq!(cache.verdict("u", session, 9, t0()), Verdict::SessionEnded);
        assert_eq!(cache.verdict("u", Uuid::nil(), 9, t0()), Verdict::Current);
    }

    /// Notifications can arrive twice or out of order; a floor must never move down.
    #[test]
    fn epochs_merge_by_maximum() {
        let cache = loaded(vec![epoch("u", 5)]);
        cache.apply(&epoch("u", 3), t0());
        assert_eq!(cache.verdict("u", Uuid::nil(), 4, t0()), Verdict::Stale);
    }

    #[test]
    fn a_deleted_subject_is_stale_at_every_epoch() {
        let cache = loaded(Vec::new());
        let gone = Event::SubjectGone {
            subject: "u".to_owned(),
            at: t0(),
        };
        cache.apply(&gone, t0());
        assert_eq!(
            cache.verdict("u", Uuid::nil(), i64::MAX - 1, t0()),
            Verdict::Stale
        );
    }

    #[test]
    fn markers_lapse_after_the_window_and_are_swept() {
        let cache = loaded(vec![epoch("u", 5)]);
        let window = policy(100).marker_window();
        assert_eq!(
            cache.verdict("u", Uuid::nil(), 4, t0() + window - Duration::SECOND),
            Verdict::Stale
        );
        assert_eq!(
            cache.verdict("u", Uuid::nil(), 4, t0() + window),
            Verdict::Current
        );
        cache.sweep(t0() + window);
        assert!(cache.is_empty());
    }

    /// The race the security review caught: a change applied from the feed while a reload was
    /// reading storage was wiped when the reload replaced the markers, so a session that had
    /// just ended was admitted until the next reload.
    #[test]
    fn a_reload_keeps_changes_applied_while_it_was_reading() {
        let session = Uuid::now_v7();
        let cache = RevocationCache::new(policy(100), t0());
        cache.apply(&Event::SessionEnded { session, at: t0() }, t0());
        cache.apply(&epoch("u", 9), t0());
        cache.load(vec![epoch("u", 5)], t0());
        assert_eq!(cache.verdict("x", session, 1, t0()), Verdict::SessionEnded);
        assert_eq!(cache.verdict("u", Uuid::nil(), 8, t0()), Verdict::Stale);
    }

    /// Past the cap the cache cannot hold every marker it is told about, so it stops vouching
    /// rather than forget one and admit a revoked token.
    #[test]
    fn exceeding_the_cap_degrades_the_cache() {
        let cache = RevocationCache::new(policy(1), t0());
        cache.load(vec![epoch("a", 1)], t0());
        assert_eq!(cache.health(), Health::Healthy);
        cache.apply(&epoch("b", 1), t0());
        assert_eq!(cache.health(), Health::Degraded { since: t0() });
        assert_eq!(cache.verdict("c", Uuid::nil(), 1, t0()), Verdict::Degraded);
    }
}
