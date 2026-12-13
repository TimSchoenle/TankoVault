//! Scorer v2: a Fellegi–Sunter comparison vector with log-likelihood weights, hard blocks for
//! language and edition, and strong-id dominance. Matching plan v2, 2.4.
//!
//! It reads the same [`PairReading`] v1 adjudicates, so the two can run side by side: in shadow
//! mode the sweep acts on v1 and records what v2 would have done.

use std::collections::{BTreeMap, BTreeSet};

use tankovault_domain::alias_is_distinctive;
use tankovault_domain::matching::MergeVerdict;
use tankovault_domain::title_keys::{base_and_markers, folded_key};

use crate::credits::{Credits, compare_credits};
use crate::pair::{PairReading, PairSide};
use crate::types::Adjudication;

/// Recorded with every v2 verdict, so a shadow row names the weights that produced it.
pub const MODEL_VERSION: &str = "v2.4-prior";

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
    /// Primary titles share at least half their words, three of them substantive.
    Similar,
    /// Both sides carry the attribute and it agrees.
    Agree,
    /// Both sides carry the attribute and it differs.
    Conflict,
    /// The attribute agrees on one kind and differs on another (ids only).
    Mixed,
    /// Both sides carry the attribute and it differs, but one side is too noisy for the
    /// difference to count (authors only).
    Unverified,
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
    (Feature::Title, Level::Similar, 1.0),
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
    } else if s.alias_identity || folded_alias_agree(left, right) {
        Level::Alias
    } else if s.containment {
        Level::Containment
    } else if titles_similar(left, right) {
        Level::Similar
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
            match compare_credits(left.authors, right.authors) {
                Credits::Agree => Level::Agree,
                Credits::Conflict => Level::Conflict,
                Credits::Unverified => Level::Unverified,
                Credits::Missing => Level::Missing,
            },
        ),
        (
            Feature::Year,
            if plausible_year(left.release_year) && plausible_year(right.release_year) {
                pairwise(s.year_agreement, s.year_conflict)
            } else {
                Level::Missing
            },
        ),
        (Feature::Medium, pairwise(s.type_agreement, s.type_conflict)),
        (Feature::Tags, pairwise(s.tag_overlap, false)),
    ]
}

/// Earliest release year v2 reads as a year; scrapers record chapter counts and day-of-month
/// fragments (`4`, `26`) in the same column.
const EARLIEST_YEAR: i32 = 1900;

/// How many years past the current one a release year may lie (announced serialisations).
const YEARS_AHEAD: i32 = 2;

/// Whether a recorded release year can be compared at all.
fn plausible_year(year: Option<i32>) -> bool {
    let latest = time::OffsetDateTime::now_utc().year() + YEARS_AHEAD;
    year.is_some_and(|y| (EARLIEST_YEAR..=latest).contains(&y))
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

/// Whether any title of each side, canonical (listed or not), alternative or listing, folds to
/// the same distinctive key: a romanisation variant of an alias (`Futo Tantei`, `Fuuto Tantei`).
fn folded_alias_agree(left: PairSide<'_>, right: PairSide<'_>) -> bool {
    let keys = |side: PairSide<'_>| -> Vec<String> {
        std::iter::once(side.normalized_title)
            .chain(side.alt_normalized_titles.iter().map(String::as_str))
            .chain(side.source_titles.iter().map(String::as_str))
            .filter(|t| alias_is_distinctive(t))
            .map(folded_key)
            .filter(|k| !k.is_empty())
            .collect()
    };
    let theirs = keys(right);
    keys(left).iter().any(|k| theirs.contains(k))
}

/// Words of three letters or more that two titles must share for [`Level::Similar`].
const MIN_SHARED_WORDS: usize = 3;

/// Whether a primary title of each side shares at least half its words with one of the other's,
/// [`MIN_SHARED_WORDS`] of them substantive: a reworded translation (`Will You Still Love Me,
/// Even If I'm a Lying Villainess`, `Would You Still Love a Lying Villainess`). Words compare by
/// [`word_stem`], so `desperately`/`desperate` and `avoided`/`avoid` count as shared.
///
/// Also a title that is the other with its last letter doubled: the phantom slugs kunmanga
/// mirrors publish (`Misiryeongg`), too short for the edit ratio to see.
fn titles_similar(left: PairSide<'_>, right: PairSide<'_>) -> bool {
    // Raw and stemmed words are tried apart: stemming merges `king`/`kings` into one shared word.
    let words_shared = |stem: bool| {
        let theirs = word_sets(right, stem);
        word_sets(left, stem).iter().any(|a| {
            theirs.iter().any(|b| {
                let shared: Vec<&String> = a.intersection(b).collect();
                let substantive = shared.iter().filter(|w| w.len() >= 3).count();
                substantive >= MIN_SHARED_WORDS && 2 * shared.len() >= a.union(b).count()
            })
        })
    };
    words_shared(false)
        || words_shared(true)
        || primary_titles(left).any(|a| {
            primary_titles(right).any(|b| last_letter_doubled(a, b) || last_letter_doubled(b, a))
        })
}

/// A side's primary titles: its canonical and its listings.
fn primary_titles(side: PairSide<'_>) -> impl Iterator<Item = &str> {
    std::iter::once(side.normalized_title).chain(side.source_titles.iter().map(String::as_str))
}

/// The word sets of a side's primary titles, each word through [`word_stem`] when `stem`.
fn word_sets(side: PairSide<'_>, stem: bool) -> Vec<BTreeSet<String>> {
    primary_titles(side)
        .map(|t| {
            t.split_whitespace()
                .map(|w| if stem { word_stem(w) } else { w.to_owned() })
                .collect::<BTreeSet<_>>()
        })
        .filter(|words| !words.is_empty())
        .collect()
}

/// Shortest stem [`word_stem`] leaves, so short words (`red`, `bus`) keep their ending.
const MIN_STEM_LEN: usize = 4;

/// Strips one `ly`, `ed` or `s` ending.
fn word_stem(word: &str) -> String {
    ["ly", "ed", "s"]
        .iter()
        .find_map(|suffix| {
            word.strip_suffix(suffix)
                .filter(|stem| stem.chars().count() >= MIN_STEM_LEN)
        })
        .unwrap_or(word)
        .to_owned()
}

/// Whether `long` is `short` with its last letter repeated once more.
fn last_letter_doubled(short: &str, long: &str) -> bool {
    let Some(last) = short.chars().last() else {
        return false;
    };
    last.is_alphabetic() && long.strip_suffix(last) == Some(short)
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

/// Whether a score above [`T_AUTO`] rests on a level too weak to merge on: a disagreement on
/// authors set aside as noise, a title that is only similar, or any tracker id conflict.
///
/// The first two exist to keep same-work pairs in the queue instead of withdrawing them; neither
/// may lift a pair past review, or a noisy credit list would turn an identical title into a merge.
/// An id conflict, also one beside a shared trusted id (`Mixed`), is outweighed only by
/// attributes scrapers get wrong, so it is never a merge.
fn unconfirmed_auto(comparison: &Comparison) -> bool {
    comparison.contains(&(Feature::Author, Level::Unverified))
        || comparison.contains(&(Feature::Title, Level::Similar))
        || comparison.contains(&(Feature::Ids, Level::Conflict))
        || comparison.contains(&(Feature::Ids, Level::Mixed))
}

/// Whether some title rule fired and no feature disagrees: a romanised title against its
/// translation, which nothing else in the vector can confirm or refute.
fn uncontested_title(comparison: &Comparison) -> bool {
    !comparison.contains(&(Feature::Title, Level::None))
        && !comparison
            .iter()
            .any(|(_, l)| matches!(l, Level::Conflict | Level::Mixed))
}

/// Conflicts on attributes scrapers routinely get wrong; alone they may not withdraw a pair.
const SOFT_CONFLICTS: [Feature; 3] = [Feature::Author, Feature::Year, Feature::Medium];

/// The summed (negative) weight of the soft conflicts in a comparison.
fn soft_conflict_weight(comparison: &Comparison) -> f32 {
    comparison
        .iter()
        .filter(|(f, l)| *l == Level::Conflict && SOFT_CONFLICTS.contains(f))
        .map(|(f, l)| weight(*f, *l))
        .sum()
}

/// Adjudicates a pair under scorer v2.
///
/// In order: a language, edition, numeric or marker conflict is [`MergeVerdict::Distinct`]
/// whatever else agrees (owner decisions 2026-12-09: language and uncensored editions are
/// separate series, and `AniList` lists both editions under one id); a trusted id agreement
/// with no id conflict merges; otherwise the score decides against [`T_AUTO`] and [`T_REVIEW`].
/// Until the weights are fitted, a pair that only author, year or medium conflicts keep below
/// review, or that has a title match and no disagreement at all, stays in review rather than
/// being withdrawn (owner decision 2026-12-12).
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
    } else if score >= T_AUTO && !unconfirmed_auto(&comparison) {
        (MergeVerdict::Auto, "v2_score_above_auto")
    } else if score >= T_AUTO {
        (MergeVerdict::Review, "v2_unconfirmed_above_auto")
    } else if score >= T_REVIEW {
        (MergeVerdict::Review, "v2_score_review")
    } else if score - soft_conflict_weight(&comparison) >= T_REVIEW {
        (MergeVerdict::Review, "v2_soft_conflict_only")
    } else if uncontested_title(&comparison) {
        (MergeVerdict::Review, "v2_uncontested_title")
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

    fn credited<'a>(title: &'a str, authors: &'a [String]) -> PairSide<'a> {
        PairSide {
            authors,
            ..side(title, &[], &[])
        }
    }

    /// v2 withdrew romanised/English pairs of one work because their credit lists, polluted with
    /// scraped dates, "conflicted" (shadow sweep 2026-12-10: 17 of 25 sampled `alias_uncorroborated`
    /// pairs it marked distinct were the same work, every one with an author conflict).
    #[test]
    fn a_noisy_credit_list_does_not_count_as_a_conflict() {
        let noisy = ["Kkwiok".to_owned(), "November 27, 2026".to_owned()];
        let clean = ["Quiok Kim".to_owned()];
        let verdict = judge(
            credited("joahamyeon", &noisy),
            credited("love makes you dumb", &clean),
            0.1,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Author, Level::Unverified)),
            "{verdict:?}"
        );
    }

    /// Setting a noisy conflict aside must not turn an identical title into a merge: without the
    /// cap, `Exact` plus agreeing year and tags crossed `T_AUTO` once the -3 was gone.
    #[test]
    fn an_unverified_author_caps_the_verdict_at_review() {
        let noisy = ["Someone".to_owned(), "December 3, 2026".to_owned()];
        let other = ["Different Person".to_owned()];
        let left = PairSide {
            release_year: Some(2020),
            tags: &[],
            ..credited("berserk", &noisy)
        };
        let right = PairSide {
            release_year: Some(2020),
            ..credited("berserk", &other)
        };
        let mut reading = read_pair(left, right, 1.0);
        reading.assessment.signals.live_timing_agreement = true;
        let verdict = adjudicate_v2(left, right, &reading);
        assert!(verdict.score >= T_AUTO, "{verdict:?}");
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Review);
        assert_eq!(verdict.adjudication.reason, "v2_unconfirmed_above_auto");
    }

    #[test]
    fn a_clean_author_conflict_still_counts() {
        let a = ["Yamata Nagato".to_owned()];
        let b = ["Mori Miki".to_owned()];
        let verdict = judge(credited("some title", &a), credited("some title", &b), 1.0);
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Author, Level::Conflict))
        );
    }

    /// `Futo Tantei` and `Fuuto Tantei` scored "no title match" because an unlisted canonical
    /// never reached the folded comparison, and v2 marked the pair distinct.
    #[test]
    fn an_unlisted_canonical_meets_its_romanisation_variant_as_an_alias() {
        let unlisted = |title| PairSide {
            canonical_listed: false,
            ..side(title, &[], &[])
        };
        let verdict = judge(unlisted("futo tantei"), unlisted("fuuto tantei"), 0.5);
        assert!(
            verdict.comparison.contains(&(Feature::Title, Level::Alias)),
            "{verdict:?}"
        );
    }

    /// A reworded translation scored "no title match" (-6) and was withdrawn from the queue;
    /// the production pair also agreed on year and tags.
    #[test]
    fn a_reworded_title_is_similar_and_reviewed() {
        let tags = ["romance".to_owned()];
        let dated = |title| PairSide {
            release_year: Some(2026),
            tags: &tags,
            ..side(title, &[], &[])
        };
        let verdict = judge(
            dated("will you still love me even if im a lying villainess"),
            dated("would you still love a lying villainess"),
            0.4,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Title, Level::Similar)),
            "{verdict:?}"
        );
        assert_eq!(
            verdict.adjudication.verdict,
            MergeVerdict::Review,
            "{verdict:?}"
        );
        let unrelated = judge(
            side("the emperors lover", &[], &[]),
            side("the emperors toy boy", &[], &[]),
            0.4,
        );
        assert!(
            !unrelated
                .comparison
                .contains(&(Feature::Title, Level::Similar))
        );
    }

    /// A reworded translation sharing only 6 of 16 words was withdrawn; `desperately` and
    /// `avoided` against `desperate` and `avoid` were the missing half (sweep 4, Q10).
    #[test]
    fn inflected_words_count_as_shared_for_a_similar_title() {
        let verdict = judge(
            side(
                "after i desperately avoided the annihilation ending my party became unwell",
                &[],
                &[],
            ),
            side(
                "after a desperate struggle to avoid annihilation my party became unwell",
                &[],
                &[],
            ),
            0.4,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Title, Level::Similar)),
            "{verdict:?}"
        );
        assert_ne!(
            verdict.adjudication.verdict,
            MergeVerdict::Distinct,
            "{verdict:?}"
        );
    }

    /// Stemming alone folded `kings` into `king` and lost the third shared word.
    #[test]
    fn stemming_does_not_drop_a_raw_word_match() {
        let verdict = judge(
            side("the king of kings awakens", &[], &[]),
            side("the king of kings reborn", &[], &[]),
            0.4,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Title, Level::Similar)),
            "{verdict:?}"
        );
    }

    /// A kunmanga phantom slug (`Misiryeongg`) is too short for the edit ratio and scored no
    /// title match at all, so the pair was withdrawn (sweep 4, Q10).
    #[test]
    fn a_doubled_last_letter_is_similar_not_none() {
        let verdict = judge(
            side("misiryeong", &[], &[]),
            side("misiryeongg", &[], &[]),
            0.4,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Title, Level::Similar)),
            "{verdict:?}"
        );
        assert_eq!(
            verdict.adjudication.verdict,
            MergeVerdict::Review,
            "{verdict:?}"
        );
        assert!(!last_letter_doubled("misiryeong", "misiryeongs"));
        assert!(!last_letter_doubled("2026", "20266"));
    }

    #[test]
    fn a_pair_only_an_author_conflict_keeps_below_review_stays_queued() {
        let a = ["Yamata Nagato".to_owned()];
        let b = ["Mori Miki".to_owned()];
        let alias = ["juan yun lian".to_owned()];
        let left = PairSide {
            alt_normalized_titles: &alias,
            ..credited("the quest for the cloud scroll", &a)
        };
        let verdict = judge(left, credited("juan yun lian", &b), 0.2);
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Author, Level::Conflict))
        );
        assert!(verdict.score < T_REVIEW, "{verdict:?}");
        assert_ne!(
            verdict.adjudication.verdict,
            MergeVerdict::Distinct,
            "{verdict:?}"
        );
    }

    fn unlisted_in(title: &str, year: i32) -> PairSide<'_> {
        PairSide {
            canonical_listed: false,
            release_year: Some(year),
            ..side(title, &[], &[])
        }
    }

    /// A scraped release year of `4` "conflicted" with 2026 and withdrew two listings of one
    /// work (shadow sweep 2026-12-11: `The Baby Dragon Only Wants to Live Alone With the
    /// Princess`).
    #[test]
    fn an_implausible_release_year_is_missing_not_a_conflict() {
        let verdict = judge(
            unlisted_in("the baby dragon wants to live alone", 4),
            unlisted_in("the baby dragon wants to live alone", 2026),
            0.9,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Year, Level::Missing)),
            "{verdict:?}"
        );
    }

    /// Identical unlisted canonicals weigh only `Alias`, so a year conflict alone withdrew them
    /// (shadow sweep 2026-12-11: `Wo De Nu Tudi Men Dou Shi Weilai Zhu Tian Dalao`, 2021/2026).
    #[test]
    fn a_pair_only_a_year_conflict_keeps_below_review_stays_queued() {
        let verdict = judge(
            unlisted_in("wo de nu tudi men dou shi weilai zhu tian dalao", 2021),
            unlisted_in("wo de nu tudi men dou shi weilai zhu tian dalao", 2026),
            1.0,
        );
        assert!(
            verdict
                .comparison
                .contains(&(Feature::Year, Level::Conflict))
        );
        assert!(verdict.score < T_REVIEW, "{verdict:?}");
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Review);
        assert_eq!(verdict.adjudication.reason, "v2_soft_conflict_only");
    }

    /// An exact title with agreeing timing, authors and year outweighed a tracker id conflict
    /// at exactly `T_AUTO` and would have merged (shadow sweep 2026-12-11).
    #[test]
    fn an_id_conflict_caps_the_verdict_at_review() {
        let a = ["Roy".to_owned()];
        let tags = ["fantasy".to_owned()];
        let dated = |title| PairSide {
            release_year: Some(2017),
            tags: &tags,
            ..credited(title, &a)
        };
        let (left, right) = (
            dated("kamitachi ni hirowareta otoko"),
            dated("kamitachi ni hirowareta otoko"),
        );
        let mut reading = read_pair(left, right, 1.0);
        reading.assessment.signals.live_timing_agreement = true;
        reading.assessment.signals.external_id_conflict = true;
        let verdict = adjudicate_v2(left, right, &reading);
        assert!(verdict.score >= T_AUTO, "{verdict:?}");
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Review);
        assert_eq!(verdict.adjudication.reason, "v2_unconfirmed_above_auto");
    }

    /// A trusted shared id beside a differing mapping (`Ids: mixed`) still let a pair reach
    /// `Auto` once its score crossed `T_AUTO`; only a plain `Conflict` was capped.
    #[test]
    fn a_mixed_id_result_caps_the_verdict_at_review() {
        let a = ["Roy".to_owned()];
        let tags = ["fantasy".to_owned()];
        let dated = |title| PairSide {
            release_year: Some(2017),
            tags: &tags,
            ..credited(title, &a)
        };
        let (left, right) = (
            dated("by the grace of the gods"),
            dated("by the grace of the gods"),
        );
        let mut reading = read_pair(left, right, 1.0);
        let signals = &mut reading.assessment.signals;
        signals.live_timing_agreement = true;
        signals.external_id_agreement = true;
        signals.external_id_conflict = true;
        let verdict = adjudicate_v2(left, right, &reading);
        assert!(verdict.comparison.contains(&(Feature::Ids, Level::Mixed)));
        assert!(verdict.score >= T_AUTO, "{verdict:?}");
        assert_eq!(verdict.adjudication.verdict, MergeVerdict::Review);
        assert_eq!(verdict.adjudication.reason, "v2_unconfirmed_above_auto");
    }

    /// A romanised title against its translation, with nothing else known, scored about 1 and
    /// was withdrawn (shadow sweep 2026-12-12: `Yeongwonhan Gyeyak` / `Eternal Contract`).
    #[test]
    fn an_uncontested_title_match_stays_queued() {
        let listing = ["eternal contract".to_owned()];
        let left = side("yeongwonhan gyeyak", &listing, &[]);
        let right = side("eternal contract special edition", &[], &[]);
        let verdict = judge(left, right, 0.2);
        assert!(verdict.score < T_REVIEW, "{verdict:?}");
        assert!(!verdict.comparison.contains(&(Feature::Title, Level::None)));
        assert_eq!(
            verdict.adjudication.verdict,
            MergeVerdict::Review,
            "{verdict:?}"
        );
        assert_eq!(verdict.adjudication.reason, "v2_uncontested_title");
    }

    /// The uncontested-title floor must not keep pairs whose titles never matched.
    #[test]
    fn no_title_match_is_still_withdrawn() {
        let verdict = judge(
            side("kaika apartment", &[], &[]),
            side("psycho apartment", &[], &[]),
            0.5,
        );
        assert!(
            verdict.comparison.contains(&(Feature::Title, Level::None)),
            "{verdict:?}"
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
