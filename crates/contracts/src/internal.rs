//! The HTTP bodies `services/api` sends to `control-plane`, `worker` and `sync`, and the
//! diagnostic response it reads back from `worker`.
//!
//! These never reach the SPA as a schema, so they carry no `ToSchema`: the public surface is the
//! `admin` view each one is republished under.

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tankovault_domain::{ContentType, ProviderId, ScanMode, SeriesId, SeriesStatus, UserId};

use crate::admin::RecsysBuildMode;
use crate::sync::ConflictPolicy;

/// Plans a scan run for one provider, or for every active provider when none is named.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanTriggerRequest {
    /// If omitted, plan for all active providers.
    pub provider_id: Option<ProviderId>,
    /// The cadence to plan.
    pub mode: ScanMode,
}

/// Starts a duplicate-reconciliation sweep, attributed to the operator who asked.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MergeSweepRequest {
    /// The operator who asked, recorded against every candidate the sweep resolves.
    #[serde(default)]
    pub actor: Option<UserId>,
}

/// One knob of the automatic-merge policy, as the API forwards an operator's decision.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MergePolicyRequest {
    /// The `matching.*` key. Anything else is refused, whatever the caller's permission.
    pub key: String,
    /// `None` withdraws the override, returning the knob to this deployment's configuration.
    pub value: Option<f64>,
    /// Free-form reason, kept with the decision.
    pub note: Option<String>,
    /// The operator who decided it, recorded on the row so the page can say who last did.
    pub actor: UserId,
}

/// Starts one recommendation model build.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecsysBuildRequest {
    /// Whether to rebuild the whole model or patch the live generation.
    pub mode: RecsysBuildMode,
}

/// The dry run's optional input: a relative series path to fetch metadata and chapters for.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdapterTestRequest {
    /// Relative series path. Omitted, the dry run samples the latest feed only.
    #[serde(default)]
    pub path: Option<String>,
}

/// Names the user a sync route acts for; the body of an unlink.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncUserRequest {
    /// The user whose account is acted on.
    pub user_id: UserId,
}

/// Completes an OAuth link with the provider's authorization code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncLinkRequest {
    /// The user being linked.
    pub user_id: UserId,
    // A secret: `Debug` is redacted and the wire opt-in is `expose_onto_wire`, the one place it
    // is read.
    /// The authorization code the provider's callback delivered.
    #[serde(serialize_with = "crate::secret::expose_onto_wire")]
    pub code: SecretString,
}

/// Runs one pull or push for a user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRunRequest {
    /// The user whose list is reconciled.
    pub user_id: UserId,
    /// Overrides the account's own conflict policy for this run; `None` uses it.
    #[serde(default)]
    pub policy: Option<ConflictPolicy>,
}

/// Updates a user's automatic-sync settings; `None` fields are left unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSettingsRequest {
    /// The user whose settings change.
    pub user_id: UserId,
    /// Whether automatic sync runs.
    #[serde(default)]
    pub auto_sync_enabled: Option<bool>,
    /// The account's new conflict policy.
    #[serde(default)]
    pub conflict_policy: Option<ConflictPolicy>,
}

/// Applies a user's chosen resolution to one conflict.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncResolveRequest {
    /// The user the conflict belongs to.
    pub user_id: UserId,
    /// The chosen resolution token.
    pub resolution: String,
}

/// Pushes one series to every provider a user has linked.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPushSeriesRequest {
    /// The user whose progress is pushed.
    pub user_id: UserId,
    /// The series to push.
    pub series_id: SeriesId,
}

/// Undoes one journalled sync decision.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRevertRequest {
    /// The operator asking, for attribution. `None` for an automated caller.
    #[serde(default)]
    pub actor: Option<UserId>,
    /// Why, stored with the revert.
    pub reason: String,
}

/// Marks one sync decision wrong without undoing it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncFlagRequest {
    /// The operator asking, for attribution.
    #[serde(default)]
    pub actor: Option<UserId>,
    /// Why, stored with the flag.
    pub reason: String,
    /// Also refuse the (external id, series) match this decision made, permanently.
    #[serde(default)]
    pub block_match: bool,
}

/// What one adapter dry run parsed from the live site, rendered verbatim by the console.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdapterDryRun {
    /// The provider's slug.
    pub provider: String,
    /// The provider's configured base URL.
    pub base_url: String,
    /// The latest-updates feed probe.
    pub latest: Probe<LatestSample>,
    /// The series probe, present only when the dry run named a path.
    pub series: Option<SeriesSample>,
}

/// The first entries of the latest-updates feed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LatestSample {
    /// Up to ten feed entries.
    pub items: Vec<LatestItem>,
}

/// One latest-updates feed entry, as the adapter read it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LatestItem {
    /// Relative series path.
    pub path: String,
    /// The title as the feed printed it.
    pub title: String,
    /// The newest chapter number the feed listed.
    pub latest_chapter: f64,
}

/// The metadata and chapter-list probes for one series.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesSample {
    /// The series metadata probe.
    pub meta: Probe<SeriesMeta>,
    /// The chapter-list probe.
    pub chapters: Probe<ChapterListing>,
}

/// Series metadata as the adapter parsed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesMeta {
    /// The provider's canonical title.
    pub title: String,
    /// Alternate titles the provider lists.
    pub alt_titles: Vec<String>,
    /// The synopsis, when published.
    pub description: Option<String>,
    /// The cover image URL, when published.
    pub cover_url: Option<String>,
    /// Genre and theme labels as the provider spells them.
    pub tags: Vec<String>,
    /// Publication status.
    pub status: SeriesStatus,
    /// The medium the series is published in.
    pub content_type: ContentType,
}

/// The chapter list for one series, counted in full and sampled from its start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterListing {
    /// Chapters the adapter found in total.
    pub count: usize,
    /// Up to ten chapters from the start of the list.
    pub sample: Vec<ChapterItem>,
}

/// One chapter, as the adapter listed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterItem {
    /// The chapter number, fractional for `.5` side chapters.
    pub number: f64,
    /// The chapter's own title, when the provider names it.
    pub title: Option<String>,
    /// Relative chapter path.
    pub path: String,
}

/// The outcome of one probe: its sample when it succeeded, or the adapter's error text.
///
/// Serialises to `{"ok": true, …sample}` or `{"ok": false, "error": …}`. A failed probe is a
/// `200` body, not an error status: the operator asked to see what the adapter did, and a
/// failure is that answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Probe<T> {
    /// The probe succeeded; the sample's fields sit beside `ok`.
    Ok(T),
    /// The probe failed with this message.
    Failed(String),
}

#[derive(Serialize)]
struct OkWire<'a, T> {
    ok: bool,
    #[serde(flatten)]
    value: &'a T,
}

#[derive(Serialize)]
struct FailedWire<'a> {
    ok: bool,
    error: &'a str,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ProbeWire<T> {
    Failed { error: String },
    Ok(T),
}

impl<T: Serialize> Serialize for Probe<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Ok(value) => OkWire { ok: true, value }.serialize(serializer),
            Self::Failed(error) => FailedWire { ok: false, error }.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Probe<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match ProbeWire::<T>::deserialize(deserializer)? {
            ProbeWire::Failed { error, .. } => Self::Failed(error),
            ProbeWire::Ok(value) => Self::Ok(value),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{AdapterDryRun, LatestItem, LatestSample, Probe, SyncLinkRequest};
    use secrecy::SecretString;
    use serde_json::json;
    use tankovault_domain::UserId;

    /// The authorization code is a secret: it must not appear in `Debug` output, and it must
    /// still go on the wire as the plain string the sync service deserialises back.
    #[test]
    fn a_link_request_keeps_its_code_out_of_debug_and_on_the_wire() {
        let request = SyncLinkRequest {
            user_id: UserId::new(),
            code: SecretString::from("the-auth-code"),
        };
        assert!(!format!("{request:?}").contains("the-auth-code"));
        assert_eq!(
            serde_json::to_value(&request).expect("a link request serialises")["code"],
            "the-auth-code"
        );
    }

    /// The console renders this body verbatim, so its key names and the `ok` flag are part of
    /// what the operator reads. A probe that failed must stay `{"ok": false, "error": …}` and
    /// not gain a sample, or the console shows a red banner for a successful answer.
    #[test]
    fn a_dry_run_serialises_to_the_shape_the_console_reads() {
        let run = AdapterDryRun {
            provider: "example".to_owned(),
            base_url: "https://example.test".to_owned(),
            latest: Probe::Ok(LatestSample {
                items: vec![LatestItem {
                    path: "/series/a".to_owned(),
                    title: "A".to_owned(),
                    latest_chapter: 2.5,
                }],
            }),
            series: None,
        };
        assert_eq!(
            serde_json::to_value(&run).expect("a dry run serialises"),
            json!({
                "provider": "example",
                "base_url": "https://example.test",
                "latest": {
                    "ok": true,
                    "items": [{ "path": "/series/a", "title": "A", "latest_chapter": 2.5 }],
                },
                "series": null,
            })
        );
    }

    /// A failed probe carries only `ok` and `error`. Serialising it through the sample type
    /// would drop the error text, which is the one field the operator needs.
    #[test]
    fn a_failed_probe_carries_only_the_error() {
        let failed: Probe<LatestSample> = Probe::Failed("connection reset".to_owned());
        assert_eq!(
            serde_json::to_value(&failed).expect("a probe serialises"),
            json!({ "ok": false, "error": "connection reset" })
        );
    }

    /// The API decodes the worker's body with the same type, so a dry run must survive the
    /// round trip with both probe outcomes intact.
    #[test]
    fn a_failed_and_a_successful_probe_both_round_trip() {
        let body = json!({ "ok": false, "error": "timed out" });
        let decoded: Probe<LatestSample> =
            serde_json::from_value(body.clone()).expect("a failed probe decodes");
        assert_eq!(decoded, Probe::Failed("timed out".to_owned()));
        assert_eq!(serde_json::to_value(&decoded).expect("re-serialises"), body);

        let body = json!({ "ok": true, "items": [] });
        let decoded: Probe<LatestSample> =
            serde_json::from_value(body.clone()).expect("a successful probe decodes");
        assert_eq!(decoded, Probe::Ok(LatestSample { items: Vec::new() }));
        assert_eq!(serde_json::to_value(&decoded).expect("re-serialises"), body);
    }
}
