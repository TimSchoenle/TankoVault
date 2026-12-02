//! The processing purposes a subject can restrict (GDPR Art. 18) or object to (Art. 21), and
//! where each one is enforced.
//!
//! Only processing that rests on legitimate interest or consent is listed. Processing needed to
//! run the account the subject asked for (sign-in, the watchlist itself, security mail) or
//! required by law (the audit trail, the erasure ledger) is not restrictable here, and a request
//! to restrict it is answered by an operator, not by this registry.
//!
//! **Restriction versus objection.** A restriction (Art. 18(2)) keeps the data and stops using
//! it: lifting it resumes exactly where processing stopped. An objection (Art. 21) means stop,
//! so for a purpose whose output is derived data the platform can regenerate, the objection also
//! deletes that output ([`ProcessingPurpose::objection_deletes_derived_data`]); the inputs the
//! subject provided are kept, because other purposes and the subject's own account still need
//! them.

use serde::{Deserialize, Serialize};

/// A processing purpose subject to Art. 18 and Art. 21.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ProcessingPurpose {
    /// Building the reader's affinity, taste profile and personalised shelf from their watchlist
    /// and reading progress, and counting them in the catalogue's popularity prior. Legitimate
    /// interest. Enforced in the API's `GET /v1/me/recommendations` (served the
    /// non-personalised shelf instead) and the control plane's prior build.
    RecsysProfiling,
    /// Writing new-chapter notifications to the reader's in-app inbox. Consent (the watchlist's
    /// notify switch). Enforced in the notifier's fan-out.
    NotifyInApp,
    /// Pushing new-chapter notifications live to the reader's open sessions. Consent. Enforced in
    /// the notifier's fan-out.
    NotifyPush,
    /// Notification email to the reader. Consent. No such channel exists yet; the restriction is
    /// recorded so a channel added later starts out honouring it. Account and security mail is
    /// not covered: it is needed to run the account.
    NotifyEmail,
    /// Writing the reader's progress and status to their linked `AniList` account. Consent (the
    /// link and its auto-sync switch). Enforced in the sync service's reconciliation and targeted
    /// push.
    SyncAnilistPush,
    /// Reading the reader's `AniList` list into their watchlist and keeping a copy of it. Consent.
    /// Enforced in the sync service's reconciliation.
    SyncAnilistPull,
}

/// A purpose name that is not in the registry.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown processing purpose {0:?}")]
pub struct UnknownPurpose(pub String);

impl ProcessingPurpose {
    /// Every purpose, in display order.
    pub const ALL: [Self; 6] = [
        Self::RecsysProfiling,
        Self::NotifyInApp,
        Self::NotifyPush,
        Self::NotifyEmail,
        Self::SyncAnilistPush,
        Self::SyncAnilistPull,
    ];

    /// The stored and published name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RecsysProfiling => "recsys.profiling",
            Self::NotifyInApp => "notify.in_app",
            Self::NotifyPush => "notify.push",
            Self::NotifyEmail => "notify.email",
            Self::SyncAnilistPush => "sync.anilist.push",
            Self::SyncAnilistPull => "sync.anilist.pull",
        }
    }

    /// A sentence for the subject and the operator.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::RecsysProfiling => "Personalised recommendations built from your reading",
            Self::NotifyInApp => "New-chapter notifications in your inbox",
            Self::NotifyPush => "New-chapter notifications pushed to your open sessions",
            Self::NotifyEmail => "Notification email",
            Self::SyncAnilistPush => "Sending your progress to AniList",
            Self::SyncAnilistPull => "Importing your AniList list",
        }
    }

    /// Whether an objection (not a restriction) also deletes the data this purpose derived,
    /// because the platform can regenerate it and Art. 21 means stop.
    #[must_use]
    pub const fn objection_deletes_derived_data(self) -> bool {
        matches!(self, Self::RecsysProfiling)
    }

    /// The two sync purposes of a tracker provider, `(push, pull)`, or `None` for a provider
    /// without registered purposes.
    #[must_use]
    pub fn sync_purposes(provider: &str) -> Option<(Self, Self)> {
        match provider {
            "anilist" => Some((Self::SyncAnilistPush, Self::SyncAnilistPull)),
            _ => None,
        }
    }

    /// Parses a stored or published name.
    ///
    /// # Errors
    /// [`UnknownPurpose`] for a name not in the registry.
    pub fn parse(value: &str) -> Result<Self, UnknownPurpose> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == value)
            .ok_or_else(|| UnknownPurpose(value.to_owned()))
    }
}

impl std::fmt::Display for ProcessingPurpose {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for ProcessingPurpose {
    type Error = UnknownPurpose;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ProcessingPurpose> for String {
    fn from(value: ProcessingPurpose) -> Self {
        value.as_str().to_owned()
    }
}

impl utoipa::PartialSchema for ProcessingPurpose {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::schema::ObjectBuilder::new()
            .schema_type(utoipa::openapi::schema::Type::String)
            .enum_values(Some(Self::ALL.iter().map(|p| p.as_str())))
            .description(Some(
                "A processing purpose a subject can restrict or object to.",
            ))
            .into()
    }
}

impl utoipa::ToSchema for ProcessingPurpose {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_purpose_round_trips_its_name() {
        for purpose in ProcessingPurpose::ALL {
            assert_eq!(ProcessingPurpose::parse(purpose.as_str()), Ok(purpose));
            assert_eq!(
                serde_json::to_value(purpose).expect("serialize"),
                serde_json::Value::String(purpose.as_str().to_owned())
            );
        }
        assert!(ProcessingPurpose::parse("recsys").is_err());
    }

    /// Pins the registry's names to the engine's purpose syntax, which the store re-checks:
    /// a name it refuses would make every restriction for that purpose fail to record.
    #[test]
    fn every_name_is_a_valid_engine_purpose() {
        for purpose in ProcessingPurpose::ALL {
            let name = purpose.as_str();
            assert!(name.len() <= 64);
            assert!(
                name.split('.').all(|s| !s.is_empty()
                    && s.bytes().all(|b| b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'_' | b'-'))),
                "{name}"
            );
        }
    }

    #[test]
    fn only_profiling_objections_delete_derived_data() {
        let deleting: Vec<_> = ProcessingPurpose::ALL
            .into_iter()
            .filter(|p| p.objection_deletes_derived_data())
            .collect();
        assert_eq!(deleting, vec![ProcessingPurpose::RecsysProfiling]);
    }
}
