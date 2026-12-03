//! Single-flight token refresh and the retry-once policy built on it.

use futures_util::lock::Mutex;
use std::future::Future;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

/// What one attempt to obtain a fresh access token came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// A new token is in place.
    Fresh,
    /// The session is gone (the refresh endpoint answered `401`); the host has signed out.
    SignedOut,
    /// No answer worth acting on (offline, timeout, `5xx`); the session may well still be valid.
    Transient,
}

impl RefreshOutcome {
    fn to_bits(self) -> u8 {
        match self {
            Self::Fresh => 0,
            Self::SignedOut => 1,
            Self::Transient => 2,
        }
    }

    fn from_bits(bits: u8) -> Self {
        match bits {
            0 => Self::Fresh,
            1 => Self::SignedOut,
            _ => Self::Transient,
        }
    }
}

/// The host's side of a refresh: where the token lives and how a new one is obtained.
pub trait Refresher {
    /// Milliseconds until the current token expires, or `None` when there is no token.
    fn remaining_ms(&self) -> Option<f64>;

    /// Obtains and installs a new token.
    fn refresh(&self) -> impl Future<Output = RefreshOutcome>;

    /// What the current token belongs to (a session or an account), so a retry can tell a
    /// renewal from a different sign-in; `None` when there is no token or no way to tell.
    fn session_key(&self) -> Option<String> {
        None
    }
}

/// Counts successful refreshes, so a caller can tell whether one happened since it looked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generation(u64);

/// When [`Keeper::ensure_fresh`] should actually refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Adopt a session from the refresh credential: refresh unless a token is held and not yet
    /// due. Only for boot, before anything has said whether a session exists.
    Adopt,
    /// Refresh a held token that expires within the keeper's buffer. Never without a token: a
    /// tab that signed out must not be signed back in by a credential the logout failed to end.
    IfNeeded,
    /// Refresh a held token unconditionally, unless a refresh has completed since
    /// `Generation` and left a token that is not yet due: the token a caller saw refused has
    /// then been replaced already.
    After(Generation),
}

/// What [`Keeper::ensure_fresh`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Nothing needed doing, or another caller refreshed while this one waited.
    Current,
    /// This call refreshed the token.
    Refreshed,
    /// The session is gone.
    SignedOut,
    /// The refresh failed transiently; the old token, if any, is still in place.
    Transient,
}

/// How a failed call's error relates to the token it carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classified {
    /// The server refused the token (`401`): a refresh may fix it.
    Unauthorized,
    /// Anything else; a refresh would change nothing.
    Other,
}

/// Whether a token with `remaining_ms` left should be refreshed now, given a `buffer_ms` lead.
pub fn needs_refresh(remaining_ms: Option<f64>, buffer_ms: f64) -> bool {
    remaining_ms.is_none_or(|ms| ms <= buffer_ms)
}

/// Keeps a token fresh through `R`, never running two refreshes at once.
///
/// Rotation makes concurrency the danger here, not latency: two refreshes racing present the
/// same refresh token twice, and the second is reuse unless the server's grace window absorbs
/// it. So every refresh goes through one lock, and a caller that waited on it takes the result
/// of the refresh that ran meanwhile, success or failure, instead of running another.
pub struct Keeper<R> {
    refresher: R,
    buffer_ms: f64,
    lock: Mutex<()>,
    generation: AtomicU64,
    /// Refresh attempts completed, and the outcome of the latest.
    attempts: AtomicU64,
    last: AtomicU8,
}

impl<R: Refresher> Keeper<R> {
    /// A keeper refreshing through `refresher` once a token has `buffer_ms` or less left.
    pub fn new(refresher: R, buffer_ms: f64) -> Self {
        Self {
            refresher,
            buffer_ms,
            lock: Mutex::new(()),
            generation: AtomicU64::new(0),
            attempts: AtomicU64::new(0),
            last: AtomicU8::new(RefreshOutcome::Fresh.to_bits()),
        }
    }

    /// The host's refresher.
    pub fn refresher(&self) -> &R {
        &self.refresher
    }

    /// The current refresh count.
    pub fn generation(&self) -> Generation {
        Generation(self.generation.load(Ordering::Acquire))
    }

    /// Records a token installed from elsewhere (another tab), so callers waiting to refresh
    /// treat it as theirs.
    pub fn note_external_refresh(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    /// Refreshes the token if `mode` says so, sharing one refresh among concurrent callers.
    pub async fn ensure_fresh(&self, mode: Mode) -> Freshness {
        let entered = self.attempts.load(Ordering::Acquire);
        let _guard = self.lock.lock().await;
        if self.attempts.load(Ordering::Acquire) != entered {
            return match RefreshOutcome::from_bits(self.last.load(Ordering::Acquire)) {
                RefreshOutcome::Fresh => Freshness::Current,
                RefreshOutcome::SignedOut => Freshness::SignedOut,
                RefreshOutcome::Transient => Freshness::Transient,
            };
        }
        let remaining = self.refresher.remaining_ms();
        let wanted = match mode {
            Mode::Adopt => needs_refresh(remaining, self.buffer_ms),
            Mode::IfNeeded => remaining.is_some() && needs_refresh(remaining, self.buffer_ms),
            Mode::After(seen) => {
                remaining.is_some()
                    && (self.generation() == seen || needs_refresh(remaining, self.buffer_ms))
            }
        };
        if !wanted {
            return Freshness::Current;
        }
        let outcome = self.refresher.refresh().await;
        if outcome == RefreshOutcome::Fresh {
            self.note_external_refresh();
        }
        self.last.store(outcome.to_bits(), Ordering::Release);
        self.attempts.fetch_add(1, Ordering::AcqRel);
        match outcome {
            RefreshOutcome::Fresh => Freshness::Refreshed,
            RefreshOutcome::SignedOut => Freshness::SignedOut,
            RefreshOutcome::Transient => Freshness::Transient,
        }
    }

    /// Runs `op`, freshening the token first, and once more after a refresh if the server
    /// refused the token it carried.
    ///
    /// Retries at most once and never loops: a second refusal is returned as it is. A call made
    /// while signed out is never retried, since there was no token to refresh, and neither is
    /// one whose refresh beforehand already failed.
    ///
    /// # Errors
    /// Whatever `op` returned on its last attempt.
    pub async fn call_with_retry<T, E, F, Fut>(
        &self,
        mut op: F,
        classify: impl Fn(&E) -> Classified,
    ) -> Result<T, E>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let before = self.ensure_fresh(Mode::IfNeeded).await;
        let seen = self.generation();
        let sent_as = self.refresher.session_key();
        let may_retry = self.refresher.remaining_ms().is_some()
            && matches!(before, Freshness::Current | Freshness::Refreshed);
        match op().await {
            Err(error) if may_retry && classify(&error) == Classified::Unauthorized => {
                match self.ensure_fresh(Mode::After(seen)).await {
                    // Only a renewal of the session that sent it: replaying the call as another
                    // sign-in would act for an account that never asked.
                    Freshness::Current | Freshness::Refreshed
                        if self.refresher.session_key() == sent_as =>
                    {
                        op().await
                    }
                    _ => Err(error),
                }
            }
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_executor::{block_on, yield_once};
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    const BUFFER: f64 = 60_000.0;
    const FRESH_TTL: f64 = 1_800_000.0;

    /// A token store whose refreshes answer from a script and count themselves.
    struct FakeRefresher {
        remaining: Cell<Option<f64>>,
        script: RefCell<VecDeque<RefreshOutcome>>,
        calls: Cell<u32>,
        key: RefCell<Option<String>>,
    }

    impl FakeRefresher {
        fn new(remaining: Option<f64>, script: &[RefreshOutcome]) -> Self {
            Self {
                remaining: Cell::new(remaining),
                script: RefCell::new(script.iter().copied().collect()),
                calls: Cell::new(0),
                key: RefCell::new(None),
            }
        }
    }

    impl Refresher for FakeRefresher {
        fn remaining_ms(&self) -> Option<f64> {
            self.remaining.get()
        }

        fn session_key(&self) -> Option<String> {
            self.key.borrow().clone()
        }

        async fn refresh(&self) -> RefreshOutcome {
            self.calls.set(self.calls.get() + 1);
            // Suspends like a network round trip, so concurrent callers really overlap.
            yield_once().await;
            let outcome = self
                .script
                .borrow_mut()
                .pop_front()
                .unwrap_or(RefreshOutcome::Transient);
            match outcome {
                RefreshOutcome::Fresh => self.remaining.set(Some(FRESH_TTL)),
                RefreshOutcome::SignedOut => self.remaining.set(None),
                RefreshOutcome::Transient => {}
            }
            outcome
        }
    }

    fn classify_status(status: u16) -> Classified {
        if status == 401 {
            Classified::Unauthorized
        } else {
            Classified::Other
        }
    }

    /// The classifier `call_with_retry` takes, over a bare status code.
    fn by_status() -> impl Fn(&u16) -> Classified {
        |status| classify_status(*status)
    }

    fn keeper(remaining: Option<f64>, script: &[RefreshOutcome]) -> Keeper<FakeRefresher> {
        Keeper::new(FakeRefresher::new(remaining, script), BUFFER)
    }

    /// The bug this crate exists for: after a laptop sleep or a throttled background tab, the
    /// timer that renews the token had not fired, so Home's `continue_reading`, `feed` and
    /// `stats` were sent with an expired token and the screen showed errors. A call now checks
    /// the token's expiry itself and refreshes before it is sent.
    #[test]
    fn a_screen_opened_after_sleep_refreshes_before_it_asks() {
        let keeper = keeper(Some(-5_000.0), &[RefreshOutcome::Fresh]);
        let sent_with_fresh_token = Cell::new(false);
        let result: Result<&str, u16> = block_on(keeper.call_with_retry(
            || {
                sent_with_fresh_token.set(keeper.refresher().remaining_ms() == Some(FRESH_TTL));
                async { Ok("continue reading") }
            },
            by_status(),
        ));
        assert_eq!(result, Ok("continue reading"));
        assert!(
            sent_with_fresh_token.get(),
            "the call went out before the refresh"
        );
        assert_eq!(keeper.refresher().calls.get(), 1);
    }

    /// Two refreshes in flight would present one rotating refresh token twice.
    #[test]
    fn concurrent_callers_share_one_refresh() {
        let keeper = keeper(Some(1_000.0), &[RefreshOutcome::Fresh]);
        let (first, second) = block_on(futures_util::future::join(
            keeper.ensure_fresh(Mode::IfNeeded),
            keeper.ensure_fresh(Mode::IfNeeded),
        ));
        assert_eq!(keeper.refresher().calls.get(), 1);
        assert_eq!((first, second), (Freshness::Refreshed, Freshness::Current));
    }

    /// While offline, every caller queued behind a failed refresh used to run its own, one after
    /// another; they now take the failure that already happened.
    #[test]
    fn callers_queued_behind_a_failed_refresh_share_its_failure() {
        let keeper = keeper(Some(1_000.0), &[RefreshOutcome::Transient]);
        let (first, second) = block_on(futures_util::future::join(
            keeper.ensure_fresh(Mode::IfNeeded),
            keeper.ensure_fresh(Mode::IfNeeded),
        ));
        assert_eq!(keeper.refresher().calls.get(), 1);
        assert_eq!(
            (first, second),
            (Freshness::Transient, Freshness::Transient)
        );
    }

    /// The bug the review caught: after a sign-out (local, or broadcast by another tab), the
    /// refresh loop and any queued caller saw "no token" as "refresh needed" and called the
    /// refresh endpoint. Where the logout request had failed, that signed the reader back in on
    /// every tab. Only boot adoption may refresh without a token.
    #[test]
    fn a_signed_out_keeper_never_refreshes_except_to_adopt_at_boot() {
        let keeper = keeper(None, &[RefreshOutcome::Fresh]);
        assert_eq!(
            block_on(keeper.ensure_fresh(Mode::IfNeeded)),
            Freshness::Current
        );
        let seen = keeper.generation();
        assert_eq!(
            block_on(keeper.ensure_fresh(Mode::After(seen))),
            Freshness::Current
        );
        assert_eq!(keeper.refresher().calls.get(), 0);

        assert_eq!(
            block_on(keeper.ensure_fresh(Mode::Adopt)),
            Freshness::Refreshed
        );
        assert_eq!(keeper.refresher().calls.get(), 1);
    }

    #[test]
    fn a_401_is_retried_exactly_once() {
        let keeper = keeper(Some(FRESH_TTL), &[RefreshOutcome::Fresh]);
        let attempts = Cell::new(0);
        let result: Result<(), u16> = block_on(keeper.call_with_retry(
            || {
                attempts.set(attempts.get() + 1);
                async { Err(401) }
            },
            by_status(),
        ));
        assert_eq!(result, Err(401));
        assert_eq!(attempts.get(), 2, "one retry, never a loop");
        assert_eq!(keeper.refresher().calls.get(), 1);
    }

    /// The review caught it: a call refused for session A was replayed as session B, which the
    /// tab had adopted meanwhile, acting for an account that never asked.
    #[test]
    fn a_401_is_not_retried_as_a_different_session() {
        let keeper = keeper(Some(FRESH_TTL), &[RefreshOutcome::Fresh]);
        keeper.refresher().key.replace(Some("a".to_owned()));
        let attempts = Cell::new(0);
        let result: Result<(), u16> = block_on(keeper.call_with_retry(
            || {
                attempts.set(attempts.get() + 1);
                keeper.refresher().key.replace(Some("b".to_owned()));
                async { Err(401) }
            },
            by_status(),
        ));
        assert_eq!(result, Err(401));
        assert_eq!(attempts.get(), 1, "replayed under another session");
    }

    #[test]
    fn a_refresh_401_signs_out_and_never_retries() {
        let keeper = keeper(Some(FRESH_TTL), &[RefreshOutcome::SignedOut]);
        let attempts = Cell::new(0);
        let result: Result<(), u16> = block_on(keeper.call_with_retry(
            || {
                attempts.set(attempts.get() + 1);
                async { Err(401) }
            },
            by_status(),
        ));
        assert_eq!(result, Err(401));
        assert_eq!(attempts.get(), 1);
        assert_eq!(keeper.refresher().remaining_ms(), None);
    }

    /// Offline, a timeout or a `5xx` says nothing about the session; signing out on one would
    /// bounce the reader to the login screen over a network blip.
    #[test]
    fn a_transient_refresh_failure_is_not_a_sign_out() {
        let keeper = keeper(Some(1_000.0), &[RefreshOutcome::Transient]);
        assert_eq!(
            block_on(keeper.ensure_fresh(Mode::IfNeeded)),
            Freshness::Transient
        );
        assert_eq!(keeper.refresher().remaining_ms(), Some(1_000.0));
    }

    /// A refresh that already failed before the call is not attempted again on its 401.
    #[test]
    fn a_failed_pre_call_refresh_is_not_repeated_on_the_401() {
        let keeper = keeper(
            Some(1_000.0),
            &[RefreshOutcome::Transient, RefreshOutcome::Fresh],
        );
        let attempts = Cell::new(0);
        let _: Result<(), u16> = block_on(keeper.call_with_retry(
            || {
                attempts.set(attempts.get() + 1);
                async { Err(401) }
            },
            by_status(),
        ));
        assert_eq!((attempts.get(), keeper.refresher().calls.get()), (1, 1));
    }

    #[test]
    fn errors_other_than_401_and_signed_out_calls_are_not_retried() {
        let keeper = keeper(Some(FRESH_TTL), &[RefreshOutcome::Fresh]);
        let attempts = Cell::new(0);
        let _: Result<(), u16> = block_on(keeper.call_with_retry(
            || {
                attempts.set(attempts.get() + 1);
                async { Err(500) }
            },
            by_status(),
        ));
        assert_eq!(attempts.get(), 1);

        let signed_out = self::keeper(None, &[RefreshOutcome::Fresh]);
        let _: Result<(), u16> =
            block_on(signed_out.call_with_retry(|| async { Err(401) }, by_status()));
        assert_eq!(signed_out.refresher().calls.get(), 0);
    }

    /// A caller whose token was refused after someone else already replaced it retries with
    /// the new token instead of rotating a second time.
    #[test]
    fn a_refresh_since_the_refused_call_is_reused() {
        let keeper = keeper(Some(FRESH_TTL), &[]);
        let seen = keeper.generation();
        keeper.note_external_refresh();
        assert_eq!(
            block_on(keeper.ensure_fresh(Mode::After(seen))),
            Freshness::Current
        );
        assert_eq!(keeper.refresher().calls.get(), 0);
    }

    /// A peer's replacement that is itself already due must not be retried as it is.
    #[test]
    fn a_due_replacement_is_refreshed_after_a_refusal() {
        let keeper = keeper(Some(1_000.0), &[RefreshOutcome::Fresh]);
        let seen = keeper.generation();
        keeper.note_external_refresh();
        assert_eq!(
            block_on(keeper.ensure_fresh(Mode::After(seen))),
            Freshness::Refreshed
        );
    }

    #[test]
    fn needs_refresh_inside_the_buffer_or_without_a_token() {
        assert!(needs_refresh(None, BUFFER));
        assert!(needs_refresh(Some(BUFFER), BUFFER));
        assert!(needs_refresh(Some(-1.0), BUFFER));
        assert!(!needs_refresh(Some(BUFFER + 1.0), BUFFER));
    }
}
