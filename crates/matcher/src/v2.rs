//! Scorer v2: a Fellegi–Sunter comparison vector with log-likelihood weights, hard blocks for
//! language and edition, and strong-id dominance. Matching plan v2, 2.4.
//!
//! It reads the same [`PairReading`] v1 adjudicates, so the two can run side by side: in shadow
//! mode the sweep acts on v1 and records what v2 would have done.

use std::collections::BTreeMap;

use tankovault_domain::matching::MergeVerdict;
use tankovault_domain::title_keys::{base_and_markers, folded_key};

use crate::pair::{PairReading, PairSide};
use crate::types::Adjudication;

/// Recorded with every v2 verdict, so a shadow row names the weights that produced it.
pub const MODEL_VERSION: &str = "v2.0-prior";

/// At or above this score v2 merges without review.
///
/// A prior, not yet fitted: the labelled set is far short of the 400 rows per auto stratum the
/// 99 % Wilson bound needs. Set so that no single title rule reaches it alone.
pub const T_AUTO: f32 = 9.0;

/// At or above this score, and below [`T_AUTO`], v2 queues the pair for review.
pub const T_REVIEW: f32 = 2.0;

/// One compared attribute of a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Feature {
    /// The strongest title agreement on primary titles, then aliases.
    Title,
    /// Tracker ids, trusted origins only for agreement.
    Ids,
    /// Live chapter timing.
    Timing,
    /// Author credits.
    Author,
    /// Release year.
    Year,
    /// Medium.
    Medium,
    /// Genre tags.
    Tags,
}

/// The discrete outcome of comparing one [`Feature`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Canonical titles identical, or identical without whitespace.
    Exact,
    /// A provider's listing title matches the other side's primary title.
    Listing,
    /// Primary titles equal once romanisation is folded.
    Folded,
    /// Primary titles within a small edit distance.
    Near,
    /// An alternative title matches.
    Alias,
    /// Every word of one title appears in the other.
    Containment,
    /// Both sides carry the attribute and it agrees.
    Agree,
    /// Both sides carry the attribute and it differs.
    Conflict,
    /// The attribute agrees on one kind and differs on another (ids only).
    Mixed,
    /// At least one side lacks the attribute.
    Missing,
    /// No title rule fired.
    None,
}

/// The comparison vector of one pair.
pub type Comparison = Vec<(Feature, Level)>;

/// Prior `log2(m/u)` weights, one per (feature, level); a missing entry weighs 0.
const PRIOR: &[(Feature, Level, f32)] = &[
    // Below `T_AUTO`: an identical title alone is no identity (F3); it needs corroboration.
    (Feature::Title, Level::Exact, 8.0),
    (Feature::Title, Level::Listing, 5.0),
    (Feature::Title, Level::Folded, 5.0),
    (Feature::Title, Level::Near, 2.0),
    (Feature::Title, Level::Alias, 2.0),
    (Feature::Title, Level::Containment, 0.5),
    (Feature::Title, Level::None, -6.0),
    (Feature::Ids, Level::Agree, 8.0),
    (Feature::Ids, Level::Conflict, -9.0),
    (Feature::Ids, Level::Mixed, -2.0),
    (Feature::Timing, Level::Agree, 5.0),
    (Feature::Timing, Level::Conflict, -6.0),
    (Feature::Author, Level::Agree, 3.0),
    (Feature::Author, Level::Conflict, -3.0),
    (Feature::Year, Level::Agree, 1.0),
    (Feature::Year, Level::Conflict, -3.0),
    (Feature::Medium, Level::Agree, 0.5),
    (Feature::Medium, Level::Conflict, -2.0),
    (Feature::Tags, Level::Agree, 0.5),
];

/// Returns the weight of one level under the prior table.
#[must_use]
pub fn weight(feature: Feature, level: Level) -> f32 {
    PRIOR
        .iter()
        .find(|(f, l, _)| *f == feature && *l == level)
        .map_or(0.0, |(_, _, w)| *w)
}

/// Builds the comparison vector for a pair from its winning reading and both sides' facts.
#[must_use]
pub fn compare(left: PairSide<'_>, right: PairSide<'_>, reading: &PairReading) -> Comparison {
    let s = reading.assessment.signals;
    let title = if s.exact_title || s.compact_identity {
        Level::Exact
    } else if s.source_title_identity {
        Level::Listing
    } else if folded_agree(left, right) {
        Level::Folded
    } else if s.near_identical {
        Level::Near
    } else if s.alias_identity {
        Level::Alias
    } else if s.containment {
        Level::Containment
    } else {
        Level::None
    };
    let pairwise = |agree: bool, conflict: bool| match (agree, conflict) {
        (true, false) => Level::Agree,
        (false, true) => Level::Conflict,
        (true, true) => Level::Mixed,
        (false, false) => Level::Missing,
    };
    vec![
        (Feature::Title, title),
        (
            Feature::Ids,
            pairwise(s.external_id_agreement, s.external_id_conflict),
        ),
        (
            Feature::Timing,
            pairwise(s.live_timing_agreement, s.live_timing_conflict),
        ),
        (
            Feature::Author,
            pairwise(s.shared_author, s.author_conflict),
        ),
        (Feature::Year, pairwise(s.year_agreement, s.year_conflict)),
        (Feature::Medium, pairwise(s.type_agreement, s.type_conflict)),
        (Feature::Tags, pairwise(s.tag_overlap, false)),
    ]
}

/// Whether a primary title of each side folds to the same non-empty key.
///
/// An unlisted canonical (a tracker rename no source lists) is an alias, as in `read_pair`.
fn folded_agree(left: PairSide<'_>, right: PairSide<'_>) -> bool {
    let keys = |side: PairSide<'_>| -> Vec<String> {
        side.canonical_listed
            .then_some(side.normalized_title)
            .into_iter()
            .chain(side.source_titles.iter().map(String::as_str))
            .map(folded_key)
            .filter(|k| !k.is_empty())
            .collect()
    };
    let theirs = keys(right);
    keys(left).iter().any(|k| theirs.contains(k))
}

/// Whether the canonical titles share a base and carry different sequel or edition markers.
fn markers_conflict(left: PairSide<'_>, right: PairSide<'_>) -> bool {
    let (a_base, a_markers) = base_and_markers(left.normalized_title);
    let (b_base, b_markers) = base_and_markers(right.normalized_title);
    !a_base.is_empty() && a_base == b_base && a_markers != b_markers
}

/// Sums the weights of a comparison vector.
#[must_use]
pub fn score(comparison: &Comparison) -> f32 {
    comparison.iter().map(|(f, l)| weight(*f, *l)).sum()
}

/// A v2 verdict with the score and vector behind it.
#[derive(Debug, Clone)]
pub struct VerdictV2 {
    /// The verdict, in v1's shape so either can drive the sweep.
    pub adjudication: Adjudication,
    /// The summed weights.
    pub score: f32,
    /// The levels the score was summed from.
    pub comparison: Comparison,
}

/// Adjudicates a pair under scorer v2.
///
/// In order: a language, edition, numeric or marker conflict is [`MergeVerdict::Distinct`]
/// whatever else agrees (owner decisions 2026-12-09: language and uncensored editions are
/// separate series, and `AniList` lists both editions under one id); a trusted id agreement
/// with no id conflict merges; otherwise the score decides against [`T_AUTO`] and [`T_REVIEW`].
#[must_use]
pub fn adjudicate_v2(left: PairSide<'_>, right: PairSide<'_>, reading: &PairReading) -> VerdictV2 {
    let s = reading.assessment.signals;
    let comparison = compare(left, right, reading);
    let score = score(&comparison);
    let block = [
        (s.language_conflict, "language_conflict"),
        (s.edition_conflict, "edition_conflict"),
        (s.numeric_conflict, "numeric_conflict"),
        (markers_conflict(left, right), "marker_conflict"),
    ]
    .into_iter()
    .find_map(|(fired, slug)| fired.then_some(slug));
    let (verdict, reason) = if let Some(slug) = block {
        (MergeVerdict::Distinct, slug)
    } else if comparison.contains(&(Feature::Ids, Level::Agree)) {
        (MergeVerdict::Auto, "strong_id_agreement")
    } else if score >= T_AUTO {
        (MergeVerdict::Auto, "v2_score_above_auto")
    } else if score >= T_REVIEW {
        (MergeVerdict::Review, "v2_score_review")
    } else {
        (MergeVerdict::Distinct, "v2_score_below_review")
    };
    VerdictV2 {
        adjudication: Adjudication {
            verdict,
            reason,
            blocked_by: block.into_iter().collect(),
        },
        score,
        comparison,
    }
}

/// Fits `log2(m/u)` weights from labelled comparison vectors, with add-`alpha` smoothing.
///
/// `m` is a level's share among pairs labelled the same work, `u` among pairs labelled
/// different. A level seen on neither side weighs 0, and so does a feature with no labelled pair
/// on one side, since its ratio means nothing yet.
#[must_use]
pub fn fit(rows: &[(Comparison, bool)], alpha: f64) -> BTreeMap<(Feature, Level), f64> {
    let mut same: BTreeMap<(Feature, Level), f64> = BTreeMap::new();
    let mut different: BTreeMap<(Feature, Level), f64> = BTreeMap::new();
    let mut levels: BTreeMap<Feature, Vec<Level>> = BTreeMap::new();
    let (mut n_same, mut n_different) = (0.0, 0.0);
    for (comparison, is_same) in rows {
        if *is_same {
            n_same += 1.0;
        } else {
            n_different += 1.0;
        }
        for &(feature, level) in comparison {
            let seen = levels.entry(feature).or_default();
            if !seen.contains(&level) {
                seen.push(level);
            }
            let counts = if *is_same { &mut same } else { &mut different };
            *counts.entry((feature, level)).or_default() += 1.0;
        }
    }
    let mut weights = BTreeMap::new();
    if n_same == 0.0 || n_different == 0.0 {
        return weights;
    }
    for (feature, seen) in levels {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a feature has at most a dozen levels"
        )]
        let k = seen.len() as f64;
        for level in seen {
            let m = (same.get(&(feature, level)).copied().unwrap_or(0.0) + alpha)
                / alpha.mul_add(k, n_same);
            let u = (different.get(&(feature, level)).copied().unwrap_or(0.0) + alpha)
                / alpha.mul_add(k, n_different);
            weights.insert((feature, level), (m / u).log2());
        }
    }
    weights
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair::read_pair;
    use tankovault_domain::{ContentType, SeriesId};

    fn side<'a>(title: &'a str, sources: &'a [String], ids: &'a [String]) -> PairSide<'a> {
        PairSide {
            series_id: SeriesId::new(),
            normalized_title: title,
            alt_normalized_titles: &[],
            source_titles: sources,
            anilist_id: None,
            anilist_trusted: false,
            source_ids: ids,
            canonical_listed: true,
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            languages: &[],
        }
    }

    fn judge(left: PairSide<'_>, right: PairSide<'_>, trigram: f32) -> VerdictV2 {
        adjudicate_v2(left, right, &read_pair(left, right, trigram))
    }

    /// A lone listing title merged unrelated works in production (F3: a mis-attached listing
    /// carried its own title into another series). Under v2 it is evidence, not identity.
    #[test]
    fn a_listing_title_alone_is_reviewed_not_merged() {
        let listing = ["black cat swordfighter".to_owned()];
        let left = side("rakudai kenja no gakuin musou", &listing, &[]);
        let right = side("black cat swordfighter", &[], &[]);
        let verdict = judge(left, right, 0.1);
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Review);
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Title, Level::Listing))
        );
    }

    /// `Exact` weighed 9.5 against a `T_AUTO` of 9, so two identical titles with nothing else
    /// known merged: the single-title identity F3 showed to be wrong.
    #[test]
    fn an_identical_title_alone_is_reviewed_not_merged() {
        let verdict = judge(side("berserk", &[], &[]), side("berserk", &[], &[]), 1.0);
        assert!(verdict.comparison.contains(&(Feature::Title, Level::Exact)));
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Review);
    }

    /// An unlisted canonical is an alias in `read_pair`, but the folded key promoted it back to a
    /// primary title, so two tracker renames plus weak attributes could reach `Auto`.
    #[test]
    fn an_unlisted_canonical_does_not_fold_as_a_primary_title() {
        let unlisted = |title| PairSide {
            canonical_listed: false,
            ..side(title, &[], &[])
        };
        let verdict = judge(unlisted("koukou no shoujo"), unlisted("koko no shojo"), 0.5);
        assert!(
            !verdict
                .comparison
                .contains(&(Feature::Title, Level::Folded))
        );
    }

    #[test]
    fn a_trusted_id_merges_unrelated_titles_but_not_across_an_edition() {
        let ids = ["anilist:42".to_owned()];
        let merged = judge(
            side("solo leveling", &[], &ids),
            side("na honjaman level up", &[], &ids),
            0.1,
        );
        assert_eq!(merged.adjudication.verdict, MergeVerdict::Auto);
        assert_eq!(merged.adjudication.reason, "strong_id_agreement");

        let edition = judge(
            side("the man who devours", &[], &ids),
            side("the man who devours uncensored", &[], &ids),
            0.9,
        );
        assert_eq!(edition.adjudication.verdict, MergeVerdict::Distinct);
    }

    #[test]
    fn romanisation_variants_meet_on_the_folded_key() {
        let verdict = judge(
            side("koukou no shoujo", &[], &[]),
            side("koko no shojo", &[], &[]),
            0.5,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Title, Level::Folded))
        );
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Review);
    }

    #[test]
    fn a_shared_base_with_different_markers_is_distinct() {
        let verdict = judge(
            side("tower of god season 2", &[], &[]),
            side("tower of god season 3", &[], &[]),
            0.9,
        );
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Distinct);
    }

    #[test]
    fn fitting_rewards_a_level_seen_only_on_same_pairs() {
        let same = vec![(Feature::Title, Level::Exact)];
        let different = vec![(Feature::Title, Level::None)];
        let rows = vec![
            (same.clone(), true),
            (same, true),
            (different.clone(), false),
            (different, false),
        ];
        let weights = fit(&rows, 1.0);
        assert!(weights[&(Feature::Title, Level::Exact)] > 0.0);
        assert!(weights[&(Feature::Title, Level::None)] < 0.0);
        assert!(
            fit(&rows[..2], 1.0).is_empty(),
            "no different pair, nothing to fit"
        );
    }
}
