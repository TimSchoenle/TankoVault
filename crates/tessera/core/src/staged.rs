//! Staged key reloads: a renewed signing key (from a cert-manager Secret, a mounted file, a KMS
//! alias) is verified everywhere before anything signs with it, and the replaced key verifies
//! until its last token has expired.
//!
//! I/O-free and clock-free: the host reports what it read and when, and asks for the keys to use.

use crate::token_keys::{Rotation, TokenKeyError, TokenKeys, TokenProfile, TokenSigner};
use std::sync::Arc;
use time::{Duration, OffsetDateTime};

/// A key that has been read but does not sign yet.
struct Pending {
    signer: Arc<dyn TokenSigner>,
    since: OffsetDateTime,
}

/// A key that signed until `until` and still verifies.
struct Retiring {
    signer: Arc<dyn TokenSigner>,
    until: OffsetDateTime,
}

/// Follows a key source through its renewals, three steps per renewal:
///
/// 1. **Stage**: a new key is observed and verifies at once, but the current key keeps signing.
/// 2. **Promote**: after `stage_delay`, longer than the slowest instance takes to observe the
///    same renewal (for a Kubernetes Secret, the kubelet's sync period), the new key signs.
///    Every instance verifies its tokens by then, so none is refused.
/// 3. **Retire**: `retire_after` past the promotion (the access-token lifetime plus leeway),
///    the replaced key stops verifying; every token it signed has expired.
pub struct StagedKeys {
    profile: TokenProfile,
    stage_delay: Duration,
    retire_after: Duration,
    current: Arc<dyn TokenSigner>,
    pending: Option<Pending>,
    retiring: Option<Retiring>,
}

impl StagedKeys {
    /// Starts with `initial` signing.
    ///
    /// # Errors
    /// [`TokenKeyError::Profile`] for a blank profile.
    pub fn new(
        profile: TokenProfile,
        initial: Arc<dyn TokenSigner>,
        stage_delay: Duration,
        retire_after: Duration,
    ) -> Result<Self, TokenKeyError> {
        let staged = Self {
            profile,
            stage_delay,
            retire_after,
            current: initial,
            pending: None,
            retiring: None,
        };
        staged.build()?;
        Ok(staged)
    }

    /// Reports the key the source holds at `now`. A key already current or pending changes
    /// nothing; a different one is staged, replacing any key still pending.
    pub fn observe(&mut self, signer: Arc<dyn TokenSigner>, now: OffsetDateTime) {
        let kid = signer.public_key().kid().to_owned();
        let known = self.current.public_key().kid() == kid
            || self
                .pending
                .as_ref()
                .is_some_and(|p| p.signer.public_key().kid() == kid);
        if !known {
            self.pending = Some(Pending { signer, since: now });
        }
    }

    /// The keys to use at `now`, after any promotion or retirement now is due for.
    ///
    /// # Errors
    /// [`TokenKeyError`] if the keys cannot be assembled, which a valid profile and distinct
    /// keys rule out.
    pub fn keys(&mut self, now: OffsetDateTime) -> Result<TokenKeys, TokenKeyError> {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| now >= p.since.saturating_add(self.stage_delay))
            && let Some(pending) = self.pending.take()
        {
            let replaced = std::mem::replace(&mut self.current, pending.signer);
            self.retiring = Some(Retiring {
                signer: replaced,
                until: now.saturating_add(self.retire_after),
            });
        }
        if self.retiring.as_ref().is_some_and(|r| now >= r.until) {
            self.retiring = None;
        }
        self.build()
    }

    fn build(&self) -> Result<TokenKeys, TokenKeyError> {
        TokenKeys::signing(
            self.profile.clone(),
            Arc::clone(&self.current),
            Rotation {
                previous: self
                    .retiring
                    .as_ref()
                    .map(|r| r.signer.public_key().clone()),
                next: self.pending.as_ref().map(|p| p.signer.public_key().clone()),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token_keys::tests::{profile, signer_from_seed};

    fn at(minutes: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp")
            + Duration::minutes(minutes)
    }

    fn staged() -> StagedKeys {
        StagedKeys::new(
            profile(),
            signer_from_seed(1),
            Duration::minutes(2),
            Duration::minutes(31),
        )
        .expect("keys")
    }

    fn kids(keys: &TokenKeys) -> (String, usize) {
        (
            keys.current().kid().to_owned(),
            keys.jwks()["keys"].as_array().map_or(0, Vec::len),
        )
    }

    /// The failure staging prevents: a pod that read a renewed Secret first signed with the new
    /// key while pods that had not read it yet refused those tokens as forged.
    #[test]
    fn a_renewed_key_verifies_before_it_signs_and_the_old_one_retires_after_its_tokens() {
        let mut staged = staged();
        let old = signer_from_seed(1).public_key().kid().to_owned();
        let new = signer_from_seed(2);
        let new_kid = new.public_key().kid().to_owned();

        staged.observe(new, at(0));
        let keys = staged.keys(at(1)).expect("keys");
        assert_eq!(
            kids(&keys),
            (old.clone(), 2),
            "staged: verifies, does not sign"
        );
        assert!(keys.verifier(&new_kid).is_some());

        let keys = staged.keys(at(2)).expect("keys");
        assert_eq!(
            kids(&keys),
            (new_kid.clone(), 2),
            "promoted: signs, old still verifies"
        );
        assert!(keys.verifier(&old).is_some());

        let keys = staged.keys(at(2 + 31)).expect("keys");
        assert_eq!(kids(&keys), (new_kid, 1), "retired");
        assert!(keys.verifier(&old).is_none());
    }

    #[test]
    fn observing_the_same_key_again_changes_nothing() {
        let mut staged = staged();
        staged.observe(signer_from_seed(1), at(0));
        assert_eq!(kids(&staged.keys(at(10)).expect("keys")).1, 1);
        staged.observe(signer_from_seed(2), at(0));
        staged.observe(signer_from_seed(2), at(1));
        let keys = staged.keys(at(2)).expect("keys");
        assert_eq!(
            keys.current().kid(),
            signer_from_seed(2).public_key().kid(),
            "re-observing a pending key must not restart its stage"
        );
    }

    /// A second renewal inside the stage replaces the pending key instead of promoting a key the
    /// source no longer holds.
    #[test]
    fn a_newer_renewal_replaces_a_pending_one() {
        let mut staged = staged();
        staged.observe(signer_from_seed(2), at(0));
        staged.observe(signer_from_seed(3), at(1));
        let keys = staged.keys(at(2)).expect("keys");
        assert_eq!(
            keys.current().kid(),
            signer_from_seed(1).public_key().kid(),
            "the replacement's own stage has not elapsed"
        );
        let keys = staged.keys(at(3)).expect("keys");
        assert_eq!(keys.current().kid(), signer_from_seed(3).public_key().kid());
        assert!(
            keys.verifier(signer_from_seed(2).public_key().kid())
                .is_none(),
            "the superseded pending key never signed and does not linger"
        );
    }
}
