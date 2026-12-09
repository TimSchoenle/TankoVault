//! Offline re-adjudication of journalled sweep decisions.
//!
//! `merge_decisions.evidence` stores both sides' full facts for every sweep decision, so a
//! changed matcher can be measured against every historical verdict without a database. The
//! input is one row per line as exported by query A10 of `docs/MATCHING_OVERHAUL.md`; the
//! committed fixtures under `tests/fixtures/` use the same shape.
//!
//! A row may also carry a hand label (`same | different | unsure`), a stratum and a weight, which
//! makes it an eval row: [`Metrics`] turns a labelled set into the precision, recall and review
//! numbers the matching changes are gated on (`tests/eval.rs`, `xtask matching-eval`).

use std::collections::BTreeMap;
use std::str::FromStr as _;

use serde::Deserialize;
use tankovault_domain::matching::LiveTiming;
use tankovault_domain::{ContentType, SeriesId};

use crate::decide::adjudicate;
use crate::pair::{
    PairReading, PairSide, adjudicate_pair, apply_live_timing, read_pair, wants_live_timing,
};
use crate::types::{Adjudication, MergeGuards, ScorerModel, Thresholds};

/// One exported `merge_decisions` row, reduced to what a replay reads.
#[derive(Debug, Clone, Deserialize)]
pub struct DecisionRow {
    /// The decision's id, absent from hand-written fixtures.
    #[serde(default)]
    pub id: Option<String>,
    /// A fixture's note naming the case it stands for. The export does not carry it.
    #[serde(default)]
    pub case: Option<String>,
    /// `auto` | `review` | `distinct`, as stored. Empty on a labelled row that no sweep decided.
    #[serde(default)]
    pub verdict: String,
    /// The adjudication slug, as stored.
    #[serde(default)]
    pub reason: String,
    /// A human's judgement of the pair, on a labelled row.
    #[serde(default)]
    pub label: Option<Label>,
    /// The sampling stratum a labelled row was drawn from.
    #[serde(default)]
    pub stratum: Option<String>,
    /// How many catalogue pairs a labelled row stands for; 1 when absent.
    #[serde(default)]
    pub weight: Option<f64>,
    /// The signal slugs, as stored.
    #[serde(default)]
    pub signals: Vec<String>,
    /// Both sides' facts and the pair's trigram similarity.
    pub evidence: Evidence,
    /// The thresholds and guards in force when the row was decided.
    #[serde(default)]
    pub policy: Option<Policy>,
}

/// A human's judgement of a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Label {
    /// One work.
    Same,
    /// Two works.
    Different,
    /// The labeller could not tell; counted nowhere but in the row total.
    Unsure,
}

/// The part of `merge_decisions.evidence` a replay reads.
#[derive(Debug, Clone, Deserialize)]
pub struct Evidence {
    /// The pair's trigram similarity as the shortlist computed it.
    #[serde(default)]
    pub trigram_similarity: f32,
    /// The left series' facts.
    pub left: SideFacts,
    /// The right series' facts.
    pub right: SideFacts,
    /// The pair's live chapter timing, when the sweep measured it.
    #[serde(default)]
    pub live_timing: Option<StoredLiveTiming>,
}

/// `evidence.live_timing` as `evidence_json` records it.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct StoredLiveTiming {
    /// Live chapters the best source pair shares.
    pub shared_live_chapters: i64,
    /// Their median discovery gap in hours.
    pub median_gap_hours: Option<f64>,
}

/// One side's facts as `evidence_json` records them.
#[derive(Debug, Clone, Deserialize)]
pub struct SideFacts {
    /// The series id; absent from hand-written fixtures.
    #[serde(default)]
    pub id: Option<SeriesId>,
    /// Display title.
    #[serde(default)]
    pub title: String,
    /// The canonical matching key.
    pub normalized_title: String,
    /// Alternative matching keys.
    #[serde(default)]
    pub alt_normalized_titles: Vec<String>,
    /// Source listing keys; absent from decisions recorded before they were.
    #[serde(default)]
    pub source_titles: Vec<String>,
    /// The `AniList` id; absent from decisions recorded before it was.
    #[serde(default)]
    pub anilist_id: Option<String>,
    /// Whether that mapping's origin is trusted; absent from decisions recorded before origins
    /// were, which replay as untrusted, as an `unknown` origin does in the sweep.
    #[serde(default)]
    pub anilist_trusted: Option<bool>,
    /// Tracker ids its sources publish as `kind:id`; absent from decisions recorded before them.
    #[serde(default)]
    pub source_ids: Vec<String>,
    /// Whether the canonical title is a primary identity; absent means it is, as it was for every
    /// decision recorded before the rule.
    #[serde(default)]
    pub canonical_listed: Option<bool>,
    /// The distinct known languages of its sources; absent means unknown.
    #[serde(default)]
    pub languages: Vec<String>,
    /// The medium slug; anything unrecognised reads as `unknown`.
    #[serde(default)]
    pub content_type: String,
    /// Recorded year.
    #[serde(default)]
    pub release_year: Option<i32>,
    /// Genre names.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Credits.
    #[serde(default)]
    pub authors: Vec<String>,
}

/// `merge_decisions.policy` as `policy_json` records it.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Policy {
    /// Ingest attach threshold.
    pub high: f32,
    /// Review floor.
    pub low: f32,
    /// Automatic-merge threshold.
    pub auto_merge: f32,
    /// The guards switched on.
    pub guards: PolicyGuards,
}

/// The guard switches inside [`Policy`].
#[derive(Debug, Clone, Copy, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a mirror of the stored policy document, one bool per guard key, as MergeGuards is"
)]
pub struct PolicyGuards {
    /// The numeric veto.
    pub numeric_conflict: bool,
    /// The author guard.
    pub author_conflict: bool,
    /// The year guard.
    pub year_conflict: bool,
    /// The medium guard.
    pub type_conflict: bool,
}

impl Policy {
    /// Returns the stored policy as matcher thresholds.
    #[must_use]
    pub const fn thresholds(self) -> Thresholds {
        Thresholds {
            high: self.high,
            low: self.low,
            auto_merge: self.auto_merge,
            guards: MergeGuards {
                numeric_conflict: self.guards.numeric_conflict,
                author_conflict: self.guards.author_conflict,
                year_conflict: self.guards.year_conflict,
                type_conflict: self.guards.type_conflict,
            },
            model: ScorerModel::V1,
        }
    }
}

impl SideFacts {
    fn side(&self) -> PairSide<'_> {
        PairSide {
            series_id: self.id.unwrap_or_default(),
            normalized_title: &self.normalized_title,
            alt_normalized_titles: &self.alt_normalized_titles,
            source_titles: &self.source_titles,
            anilist_id: self.anilist_id.as_deref(),
            anilist_trusted: self.anilist_trusted.unwrap_or(false),
            source_ids: &self.source_ids,
            canonical_listed: self.canonical_listed.unwrap_or(true),
            content_type: ContentType::from_str(&self.content_type).unwrap_or(ContentType::Unknown),
            release_year: self.release_year,
            tags: &self.tags,
            authors: &self.authors,
            languages: &self.languages,
        }
    }
}

/// One row re-judged by the current matcher.
#[derive(Debug, Clone)]
pub struct Replayed {
    /// The winning reading under the current matcher.
    pub reading: PairReading,
    /// The current matcher's verdict.
    pub adjudication: Adjudication,
}

impl Replayed {
    /// Returns the current verdict's stored slug.
    #[must_use]
    pub const fn verdict(&self) -> &'static str {
        self.adjudication.verdict.as_str()
    }
}

/// Re-judges `row` with scorer v2, reading live timing whenever the row stored it.
#[must_use]
pub fn replay_v2(row: &DecisionRow) -> Replayed {
    let (left, right) = (row.evidence.left.side(), row.evidence.right.side());
    let mut reading = read_pair(left, right, row.evidence.trigram_similarity);
    if let Some(stored) = row.evidence.live_timing {
        apply_live_timing(
            &mut reading,
            LiveTiming {
                shared_live_chapters: stored.shared_live_chapters,
                median_gap_hours: stored.median_gap_hours,
            },
        );
    }
    let adjudication = crate::v2::adjudicate_v2(left, right, &reading).adjudication;
    Replayed {
        reading,
        adjudication,
    }
}

/// Parses one exported line.
///
/// # Errors
/// The line is not a JSON object of the [`DecisionRow`] shape.
pub fn parse_row(line: &str) -> Result<DecisionRow, serde_json::Error> {
    serde_json::from_str(line)
}

/// Re-judges `row` with the current matcher, under the policy it was decided with or the
/// defaults when it recorded none.
#[must_use]
pub fn replay(row: &DecisionRow) -> Replayed {
    let thresholds = row
        .policy
        .map_or_else(Thresholds::default, Policy::thresholds);
    let (mut reading, mut adjudication) = adjudicate_pair(
        row.evidence.left.side(),
        row.evidence.right.side(),
        row.evidence.trigram_similarity,
        thresholds,
    );
    if let Some(stored) = row.evidence.live_timing
        && wants_live_timing(&reading, &adjudication)
    {
        apply_live_timing(
            &mut reading,
            LiveTiming {
                shared_live_chapters: stored.shared_live_chapters,
                median_gap_hours: stored.median_gap_hours,
            },
        );
        adjudication = adjudicate(reading.assessment, thresholds);
    }
    Replayed {
        reading,
        adjudication,
    }
}

/// Counts of stored verdict → replayed verdict.
#[derive(Debug, Clone, Default)]
pub struct Tally {
    transitions: BTreeMap<(String, &'static str), u64>,
}

impl Tally {
    /// Records one replayed row.
    pub fn add(&mut self, row: &DecisionRow, replayed: &Replayed) {
        *self
            .transitions
            .entry((row.verdict.clone(), replayed.verdict()))
            .or_default() += 1;
    }

    /// Returns every `(stored, replayed, count)`, ordered by stored then replayed verdict.
    pub fn transitions(&self) -> impl Iterator<Item = (&str, &'static str, u64)> {
        self.transitions
            .iter()
            .map(|((old, new), count)| (old.as_str(), *new, *count))
    }

    /// Returns the number of rows replayed.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.transitions.values().sum()
    }

    /// Returns the number of rows whose replayed verdict equals the stored one.
    #[must_use]
    pub fn unchanged(&self) -> u64 {
        self.transitions
            .iter()
            .filter(|((old, new), _)| old == new)
            .map(|(_, count)| count)
            .sum()
    }
}

/// Labelled rows replayed and scored: the numbers a matching change is gated on.
///
/// Counts are weighted by [`DecisionRow::weight`], so a stratum sampled at 1 in 50 counts 50
/// times. Rows without a label are ignored.
#[derive(Debug, Clone, Default)]
pub struct Metrics {
    cells: BTreeMap<(String, Label, &'static str), f64>,
    rows: BTreeMap<(String, Label, &'static str), u64>,
    wrong_auto: Vec<String>,
}

/// One stratum's confusion counts, weighted.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Confusion {
    /// Labelled same, replayed `auto`.
    pub same_auto: f64,
    /// Labelled same, replayed `review`.
    pub same_review: f64,
    /// Labelled same, replayed `distinct`.
    pub same_distinct: f64,
    /// Labelled different, replayed `auto`.
    pub different_auto: f64,
    /// Labelled different, replayed `review`.
    pub different_review: f64,
    /// Labelled different, replayed `distinct`.
    pub different_distinct: f64,
}

impl Confusion {
    fn add(&mut self, label: Label, verdict: &str, weight: f64) {
        let cell = match (label, verdict) {
            (Label::Same, "auto") => &mut self.same_auto,
            (Label::Same, "review") => &mut self.same_review,
            (Label::Same, _) => &mut self.same_distinct,
            (Label::Different, "auto") => &mut self.different_auto,
            (Label::Different, "review") => &mut self.different_review,
            (Label::Different, _) => &mut self.different_distinct,
            (Label::Unsure, _) => return,
        };
        *cell += weight;
    }

    /// Of the labelled pairs replayed `auto`, the share that are one work; 1 when none are.
    #[must_use]
    pub fn auto_precision(&self) -> f64 {
        let auto = self.same_auto + self.different_auto;
        if auto == 0.0 {
            1.0
        } else {
            self.same_auto / auto
        }
    }

    /// Of the pairs labelled one work, the share replayed `auto`; 1 when none are labelled.
    #[must_use]
    pub fn recall(&self) -> f64 {
        let same = self.same_auto + self.same_review + self.same_distinct;
        if same == 0.0 {
            1.0
        } else {
            self.same_auto / same
        }
    }

    /// Of all labelled pairs, the share replayed `review`; 0 when none are labelled.
    #[must_use]
    pub fn review_rate(&self) -> f64 {
        let total = self.total();
        if total == 0.0 {
            0.0
        } else {
            (self.same_review + self.different_review) / total
        }
    }

    /// Every labelled same or different pair, weighted.
    #[must_use]
    pub fn total(&self) -> f64 {
        self.same_auto
            + self.same_review
            + self.same_distinct
            + self.different_auto
            + self.different_review
            + self.different_distinct
    }
}

impl Metrics {
    /// Records one replayed row; an unlabelled row is ignored.
    pub fn add(&mut self, row: &DecisionRow, replayed: &Replayed) {
        let Some(label) = row.label else {
            return;
        };
        let stratum = row
            .stratum
            .clone()
            .unwrap_or_else(|| "unstratified".to_owned());
        let key = (stratum, label, replayed.verdict());
        *self.cells.entry(key.clone()).or_default() += row.weight.unwrap_or(1.0);
        *self.rows.entry(key).or_default() += 1;
        if label == Label::Different && replayed.verdict() == "auto" {
            self.wrong_auto
                .push(
                    row.case
                        .clone()
                        .or_else(|| row.id.clone())
                        .unwrap_or_else(|| {
                            format!("{} / {}", row.evidence.left.title, row.evidence.right.title)
                        }),
                );
        }
    }

    /// Returns each stratum's weighted confusion counts, by stratum name.
    #[must_use]
    pub fn by_stratum(&self) -> BTreeMap<&str, Confusion> {
        let mut out: BTreeMap<&str, Confusion> = BTreeMap::new();
        for ((stratum, label, verdict), weight) in &self.cells {
            out.entry(stratum.as_str())
                .or_default()
                .add(*label, verdict, *weight);
        }
        out
    }

    /// Returns the confusion counts over every stratum.
    #[must_use]
    pub fn overall(&self) -> Confusion {
        let mut out = Confusion::default();
        for ((_, label, verdict), weight) in &self.cells {
            out.add(*label, verdict, *weight);
        }
        out
    }

    /// Returns the Wilson 95 % lower bound of auto-band precision, over unweighted rows.
    ///
    /// Unweighted on purpose: the bound is a statement about how many labelled pairs back the
    /// estimate, and a weight is not more evidence.
    #[must_use]
    pub fn auto_precision_lower_bound(&self) -> f64 {
        let (mut same, mut auto) = (0_u64, 0_u64);
        for ((_, label, verdict), rows) in &self.rows {
            if *verdict == "auto" && *label != Label::Unsure {
                auto += rows;
                if *label == Label::Same {
                    same += rows;
                }
            }
        }
        wilson_lower_bound(same, auto)
    }

    /// Names every pair labelled different that replayed `auto`: the hard gate.
    #[must_use]
    pub fn different_but_auto(&self) -> &[String] {
        &self.wrong_auto
    }
}

/// Returns the Wilson score interval's lower bound at 95 % for `successes` of `n`; 0 when `n` is
/// 0.
///
/// ```
/// use tankovault_matcher::replay::wilson_lower_bound;
///
/// // Zero errors in 400 is the smallest sample that clears a 99 % target.
/// assert!(wilson_lower_bound(400, 400) > 0.99);
/// assert!(wilson_lower_bound(300, 300) < 0.99);
/// assert_eq!(wilson_lower_bound(0, 0), 0.0);
/// ```
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "label counts are far below the range where u64 to f64 loses precision"
)]
pub fn wilson_lower_bound(successes: u64, n: u64) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let z = 1.96_f64;
    let n = n as f64;
    let p = successes as f64 / n;
    let z2 = z * z;
    let centre = p + z2 / (2.0 * n);
    let margin = z * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    (centre - margin) / (1.0 + z2 / n)
}
