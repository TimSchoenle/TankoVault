//! What a refresh does with the token it was handed, decided without I/O.

use crate::policy::Policy;
use time::OffsetDateTime;
use uuid::Uuid;

/// The presented refresh token, as stored, read under the subject lock.
#[derive(Debug, Clone, Copy)]
pub struct TokenState {
    /// When it was revoked, by rotation or by its session ending.
    pub revoked_at: Option<OffsetDateTime>,
    /// The token that replaced it, set only by rotation.
    pub replaced_by: Option<Uuid>,
    /// Whether that replacement is still unrevoked: the client's lost answer is still the
    /// session's live token, so this is the retry that answer's loss explains.
    pub successor_live: bool,
    /// When it expires.
    pub expires_at: OffsetDateTime,
}

/// The session the token belongs to, read under the same lock.
#[derive(Debug, Clone, Copy)]
pub struct SessionState {
    /// When it ended.
    pub revoked_at: Option<OffsetDateTime>,
    /// When it ends however active it is.
    pub absolute_expires_at: OffsetDateTime,
    /// The last successful refresh, which the idle limit counts from.
    pub last_refreshed_at: OffsetDateTime,
    /// Whether any of its refresh tokens is still unrevoked.
    pub has_live_token: bool,
}

/// What to do with a presented refresh token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Rotate it and mint.
    Rotate,
    /// A token rotated moments ago by a request whose answer never arrived (two tabs, a dropped
    /// response): collapse the session to one new token and mint, instead of treating an honest
    /// retry as theft.
    RecoverRace,
    /// Refuse.
    Refuse(Refusal),
}

/// Why a refresh is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The token expired.
    Expired,
    /// The session ended (logout, revocation, password reset, suspension).
    SessionEnded,
    /// The session went unused past the idle limit.
    IdleExpired,
    /// The session reached its absolute lifetime.
    AbsoluteExpired,
    /// A rotated token was presented again: two parties hold one credential. The caller ends
    /// the session and reports theft.
    ReuseDetected,
}

/// Decides what a refresh does with `token` from `session` at `now`.
///
/// Theft is only ever a token that was **rotated** (`replaced_by` set). A token revoked because
/// its session ended carries no successor, and presenting it is a session that has ended, not
/// evidence that someone else holds the credential: reading it as theft raised false alarms on
/// every device of a reader whose sessions an operator or a password reset had ended.
#[must_use]
pub fn decide(
    token: TokenState,
    session: SessionState,
    policy: &Policy,
    now: OffsetDateTime,
) -> Decision {
    let Some(revoked_at) = token.revoked_at else {
        return match limits(token, session, policy, now) {
            Some(refusal) => Decision::Refuse(refusal),
            None => Decision::Rotate,
        };
    };
    if token.replaced_by.is_none() {
        // Revoked without a successor: by its session ending, or by a race recovery that
        // revoked the successor nobody took delivery of. The session's state says which, and
        // only the second is someone presenting a token the reader never had.
        //
        // Inside the grace window, the second is also what a client holds when a raced pair of
        // responses arrived out of order: the recovery's answer first, the token it revoked
        // second. That is refused quietly (the client signs in again; nothing is minted, so no
        // thief gains anything), not read as theft that ends the session for its other holder.
        let late = now - revoked_at <= policy.rotation_grace;
        return Decision::Refuse(if session.revoked_at.is_some() || late {
            Refusal::SessionEnded
        } else {
            Refusal::ReuseDetected
        });
    }
    // A replay into a session with no live token left is reuse even inside the grace window:
    // the race it would recover from can no longer exist. So is one whose successor is gone:
    // a recovery revokes it, so a second presentation (a thief replaying the same stolen token
    // inside the window, minting a fresh token and revoking the reader's each time) is theft.
    let in_grace = now - revoked_at <= policy.rotation_grace;
    if !in_grace || !token.successor_live || !session.has_live_token || session.revoked_at.is_some()
    {
        return Decision::Refuse(Refusal::ReuseDetected);
    }
    match limits(token, session, policy, now) {
        Some(refusal) => Decision::Refuse(refusal),
        None => Decision::RecoverRace,
    }
}

/// The first lifetime limit `token` or `session` has passed.
fn limits(
    token: TokenState,
    session: SessionState,
    policy: &Policy,
    now: OffsetDateTime,
) -> Option<Refusal> {
    if session.revoked_at.is_some() {
        Some(Refusal::SessionEnded)
    } else if token.expires_at <= now {
        Some(Refusal::Expired)
    } else if session.absolute_expires_at <= now {
        Some(Refusal::AbsoluteExpired)
    } else if session.last_refreshed_at + policy.idle <= now {
        Some(Refusal::IdleExpired)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn policy() -> Policy {
        Policy {
            access_ttl: Duration::minutes(30),
            leeway: Duration::seconds(30),
            idle: Duration::days(30),
            absolute: Duration::days(90),
            rotation_grace: Duration::seconds(60),
            revocation_lag: Duration::seconds(5),
            cache_cap: 1_000,
        }
    }

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp")
    }

    fn live_token() -> TokenState {
        TokenState {
            revoked_at: None,
            replaced_by: None,
            successor_live: false,
            expires_at: now() + Duration::days(29),
        }
    }

    fn rotated(ago: Duration) -> TokenState {
        TokenState {
            revoked_at: Some(now() - ago),
            replaced_by: Some(Uuid::now_v7()),
            successor_live: true,
            ..live_token()
        }
    }

    fn live_session() -> SessionState {
        SessionState {
            revoked_at: None,
            absolute_expires_at: now() + Duration::days(60),
            last_refreshed_at: now() - Duration::hours(1),
            has_live_token: true,
        }
    }

    #[test]
    fn a_live_token_in_a_live_session_rotates() {
        assert_eq!(
            decide(live_token(), live_session(), &policy(), now()),
            Decision::Rotate
        );
    }

    #[test]
    fn a_rotated_token_inside_the_grace_window_recovers_the_race() {
        assert_eq!(
            decide(
                rotated(Duration::seconds(10)),
                live_session(),
                &policy(),
                now()
            ),
            Decision::RecoverRace
        );
    }

    #[test]
    fn a_rotated_token_beyond_the_grace_window_is_reuse() {
        assert_eq!(
            decide(
                rotated(Duration::seconds(61)),
                live_session(),
                &policy(),
                now()
            ),
            Decision::Refuse(Refusal::ReuseDetected)
        );
    }

    /// A replay into a family with nothing live left is theft even inside the grace window:
    /// there is no in-flight rotation it could be the honest half of.
    #[test]
    fn a_replay_into_a_dead_family_is_reuse_even_inside_the_grace_window() {
        let dead = SessionState {
            has_live_token: false,
            ..live_session()
        };
        assert_eq!(
            decide(rotated(Duration::seconds(10)), dead, &policy(), now()),
            Decision::Refuse(Refusal::ReuseDetected)
        );
    }

    /// The bug the security review caught: inside the grace window, a stolen rotated token could
    /// be recovered again and again, each time revoking the reader's token and minting the
    /// thief a fresh one. Only the predecessor of the session's live token recovers.
    #[test]
    fn a_rotated_token_whose_successor_is_gone_is_reuse_even_inside_the_grace_window() {
        let recovered_before = TokenState {
            successor_live: false,
            ..rotated(Duration::seconds(10))
        };
        assert_eq!(
            decide(recovered_before, live_session(), &policy(), now()),
            Decision::Refuse(Refusal::ReuseDetected)
        );
    }

    /// The second half of the same bypass: the successor a recovery revoked must not be
    /// recoverable in turn, or two stolen tokens could take turns minting fresh ones.
    #[test]
    fn a_token_a_recovery_revoked_is_reuse_while_the_session_lives() {
        let collapsed = TokenState {
            revoked_at: Some(now() - Duration::seconds(90)),
            replaced_by: None,
            ..live_token()
        };
        assert_eq!(
            decide(collapsed, live_session(), &policy(), now()),
            Decision::Refuse(Refusal::ReuseDetected)
        );
    }

    /// The review caught it: two raced refreshes whose responses arrive out of order leave the
    /// client holding the token the recovery revoked. Reading that as theft ended an honest
    /// session; inside the grace window it is refused without ending anything.
    #[test]
    fn a_late_delivered_token_a_recovery_revoked_is_refused_quietly() {
        let collapsed = TokenState {
            revoked_at: Some(now() - Duration::seconds(5)),
            replaced_by: None,
            ..live_token()
        };
        assert_eq!(
            decide(collapsed, live_session(), &policy(), now()),
            Decision::Refuse(Refusal::SessionEnded)
        );
    }

    /// The false theft alarm: a token revoked because its session ended (an operator, a password
    /// reset elsewhere) was reported as `token_reuse_detected` on the victim's next refresh.
    #[test]
    fn a_token_revoked_without_a_successor_is_an_ended_session_not_theft() {
        let ended = TokenState {
            revoked_at: Some(now() - Duration::hours(2)),
            replaced_by: None,
            ..live_token()
        };
        let session = SessionState {
            revoked_at: Some(now() - Duration::hours(2)),
            has_live_token: false,
            ..live_session()
        };
        assert_eq!(
            decide(ended, session, &policy(), now()),
            Decision::Refuse(Refusal::SessionEnded)
        );
    }

    #[test]
    fn lifetime_limits_refuse_a_live_token() {
        let expired = TokenState {
            expires_at: now(),
            ..live_token()
        };
        assert_eq!(
            decide(expired, live_session(), &policy(), now()),
            Decision::Refuse(Refusal::Expired)
        );

        let old = SessionState {
            absolute_expires_at: now() - Duration::SECOND,
            ..live_session()
        };
        assert_eq!(
            decide(live_token(), old, &policy(), now()),
            Decision::Refuse(Refusal::AbsoluteExpired)
        );

        let idle = SessionState {
            last_refreshed_at: now() - Duration::days(30),
            ..live_session()
        };
        assert_eq!(
            decide(live_token(), idle, &policy(), now()),
            Decision::Refuse(Refusal::IdleExpired)
        );

        let ended = SessionState {
            revoked_at: Some(now()),
            ..live_session()
        };
        assert_eq!(
            decide(live_token(), ended, &policy(), now()),
            Decision::Refuse(Refusal::SessionEnded)
        );
    }

    /// The absolute limit binds even a race recovery: being active never extends a session.
    #[test]
    fn a_race_recovery_still_respects_the_absolute_lifetime() {
        let old = SessionState {
            absolute_expires_at: now() - Duration::SECOND,
            ..live_session()
        };
        assert_eq!(
            decide(rotated(Duration::seconds(10)), old, &policy(), now()),
            Decision::Refuse(Refusal::AbsoluteExpired)
        );
    }
}
