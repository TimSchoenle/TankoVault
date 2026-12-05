//! The behaviour every tessera storage backend must show, as async test cases.
//!
//! A backend implements [`Inspect`] (and, for the feed cases, [`FeedFixture`]) in its tests and
//! expands [`session_suite!`], [`replay_suite!`] and [`feed_suite!`], so the in-memory, Postgres
//! and SQLite stores are held to one definition instead of three that drift.

pub mod feed;
pub mod replay;
pub mod sessions;

pub use feed::FeedFixture;
pub use sessions::Inspect;

/// One `#[tokio::test]` per session case, each on a fresh store from `$make` (an async
/// expression yielding a store), read back through `$inspect` (an [`Inspect`]).
#[macro_export]
macro_rules! session_suite {
    ($make:expr, $inspect:expr) => {
        $crate::session_suite!(@cases $make, $inspect;
            a_started_session_mints_a_bound_token_with_the_host_claims,
            a_refresh_rotates_and_the_old_token_replayed_later_is_reuse,
            a_raced_rotation_inside_the_grace_window_recovers_to_one_live_token,
            a_refresh_after_logout_is_an_ended_session_not_theft,
            a_bound_session_refreshes_only_with_its_key,
            a_refused_subject_cannot_refresh_and_its_session_ends,
            ending_every_session_moves_the_epoch_for_the_next_token,
            lifetimes_bind_the_refresh_and_the_cookie,
            the_session_list_shows_live_sessions_newest_first_and_ending_one_by_id,
            an_unknown_token_and_an_invalid_subject_are_refused,
            an_uncommitted_transaction_leaves_nothing_behind,
            replaced_keys_sign_the_next_token,
            ending_sessions_in_a_host_transaction_owes_one_hook_and_an_audit_per_session,
            an_idle_session_is_not_listed,
            confirm_settles_a_token_as_the_cache_would,
        );
    };
    (@cases $make:expr, $inspect:expr; $($case:ident),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                $crate::sessions::$case($make.await, $inspect).await;
            }
        )+
    };
}

/// One `#[tokio::test]` per replay-guard case, each on a fresh guard from `$make`.
#[macro_export]
macro_rules! replay_suite {
    ($make:expr) => {
        #[tokio::test]
        async fn a_proof_is_claimed_once() {
            $crate::replay::a_proof_is_claimed_once($make.await).await;
        }
    };
}

/// One `#[tokio::test]` per change-source case, each on a fresh fixture from `$make` (an async
/// expression yielding a [`FeedFixture`]).
#[macro_export]
macro_rules! feed_suite {
    ($make:expr) => {
        $crate::feed_suite!(@cases $make;
            a_bump_reaches_every_follower,
            a_bump_reaches_a_follower_by_hint_alone,
            an_ended_session_reaches_every_follower,
            a_forged_hint_changes_nothing,
            a_reload_after_subscribing_sees_what_happened_before,
        );
    };
    (@cases $make:expr; $($case:ident),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                $crate::feed::$case($make.await).await;
            }
        )+
    };
}
