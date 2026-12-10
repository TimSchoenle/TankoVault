//! Judging two series that already exist: score the pair every way round, keep the best reading,
//! and adjudicate it. One implementation for the duplicate sweep and the offline replay harness,
//! so a replayed verdict is the verdict the sweep would reach.

use tankovault_domain::matching::{Candidate, LiveTiming, MatchSignals, MergeVerdict, Query};
use tankovault_domain::{ContentType, SeriesId};

use crate::assess::{alias_counts_as_identity, assess, explain, is_franchise_name};
use crate::decide::adjudicate;
use crate::edition::{
    carries_uncensored, editions_conflict, editions_conflict_besides_uncensored,
    uncensored_on_one_side,
};
use crate::similarity::numbers_conflict;
use crate::types::{Adjudication, Assessment, ScoreTerm, Thresholds};

/// One side of a pair, borrowed from whatever holds the series' facts.
#[derive(Debug, Clone, Copy)]
pub struct PairSide<'a> {
    /// The series these facts describe.
    pub series_id: SeriesId,
    /// Its canonical normalized title.
    pub normalized_title: &'a str,
    /// Its alternative normalized titles.
    pub alt_normalized_titles: &'a [String],
    /// Its sources' normalized listing titles.
    pub source_titles: &'a [String],
    /// Its `AniList` id, when a tracker mapping names one.
    pub anilist_id: Option<&'a str>,
    /// Whether that mapping comes from a trusted origin. Two ids agree only when both are
    /// trusted; any two differing ids conflict.
    pub anilist_trusted: bool,
    /// Tracker ids its sources publish, as `kind:id` keys. A provider's own link is trusted.
    pub source_ids: &'a [String],
    /// Whether the canonical title is a primary identity: listed by a source, or not set by
    /// tracker enrichment. See [`Candidate::canonical_listed`].
    pub canonical_listed: bool,
    /// Its recorded medium.
    pub content_type: ContentType,
    /// Its recorded year.
    pub release_year: Option<i32>,
    /// Its genre names.
    pub tags: &'a [String],
    /// Its credits.
    pub authors: &'a [String],
    /// The distinct known languages of its sources; empty when none is known.
    pub languages: &'a [String],
}

/// The winning reading of a pair: which title on which side was scored against which, the
/// resulting assessment, and the itemised terms behind it.
#[derive(Debug, Clone)]
pub struct PairReading {
    /// The verdict-bearing score and signals.
    pub assessment: Assessment,
    /// The base similarity before any term.
    pub base: f32,
    /// Every term applied, in order.
    pub terms: Vec<ScoreTerm>,
    /// The query-side title of the winning reading.
    pub matched_query_title: String,
    /// The candidate-side title it won against.
    pub matched_candidate_title: String,
    /// Whether the *candidate* side's matching title was an alternative.
    pub via_alias: bool,
    /// Whether the query side of the winning reading was the left series.
    pub query_is_left: bool,
}

/// Reads the pair with [`read_pair`] and adjudicates the winning reading.
#[must_use]
pub fn adjudicate_pair(
    left: PairSide<'_>,
    right: PairSide<'_>,
    trigram: f32,
    thresholds: Thresholds,
) -> (PairReading, Adjudication) {
    let reading = read_pair(left, right, trigram);
    let verdict = adjudicate(reading.assessment, thresholds);
    (reading, verdict)
}

/// Scores the pair every way round and returns the best reading, explained.
///
/// Every title of each side is scored as the query against the other side. `Query` carries no
/// alternative titles, so one direction alone misses a duplicate whose shared name sits on the
/// query side, and canonical titles alone never compare two aliases, which is one of the
/// collisions `find_duplicate_pairs` reports.
///
/// Readings rank by the strength of their claim, then by score: a primary identity, a
/// corroborated alias, an alias on its own, nothing. `trigram` is the pair's similarity over
/// both sides' alternative titles too, so it can lift a canonical reading with no identity to
/// the clamp ceiling, where it ties the alias reading that carries one. Every reading carries the
/// canonical titles' number and edition conflicts, and an alias hit must also agree with the
/// query side's canonical title. With the numeric-conflict guard enabled (the default), a shared
/// alias such as `douluo dalu 4 zhongji douluo` therefore cannot join `douluo dalu 4` to `douluo
/// dalu 5`; an edition conflict is refused unconditionally.
///
/// # Panics
///
/// Never: every pair has at least its two canonical readings.
#[must_use]
pub fn read_pair(left: PairSide<'_>, right: PairSide<'_>, trigram: f32) -> PairReading {
    // The winner so far: its class and score, whether its query side is the left series, its
    // title, and which of the query side's titles that is.
    let mut best: Option<((u8, f32), bool, &str, Origin)> = None;

    for query_is_left in [true, false] {
        let (query_side, candidate_side) = if query_is_left {
            (left, right)
        } else {
            (right, left)
        };
        // Only the query's title varies between readings of one direction, so both are built
        // once. Building them per reading would clone both sides' lists for every alias.
        let candidate = candidate_of(candidate_side, trigram);
        let mut query = query_of(query_side, String::new());

        // The canonical title goes first and the comparison is strict, so a pair that a
        // canonical title and an alias explain in the same class keeps the canonical reading.
        let titles = std::iter::once((query_side.normalized_title, canonical_origin(query_side)))
            .chain(
                query_side
                    .source_titles
                    .iter()
                    .map(|listing| (listing.as_str(), Origin::Source)),
            )
            .chain(
                query_side
                    .alt_normalized_titles
                    .iter()
                    .map(|alias| (alias.as_str(), Origin::Alias)),
            );
        for (title, origin) in titles {
            query.normalized_title.clear();
            query.normalized_title.push_str(title);
            let assessment = assess(&query, &candidate);
            let signals = pair_rules(
                assessment.signals,
                query_side,
                candidate_side,
                title,
                origin,
            );
            // Ranked after the pair rules, so a query-side synonym hit ranks as an alias hit.
            let rank = (class(signals), assessment.score);
            if best.is_none_or(|(best_rank, ..)| rank > best_rank) {
                best = Some((rank, query_is_left, title, origin));
            }
        }
    }

    let (_, query_is_left, title, origin) =
        best.expect("a pair always has at least the two canonical readings");
    let (query_side, candidate_side) = if query_is_left {
        (left, right)
    } else {
        (right, left)
    };
    // Only the winner is itemised: explaining every reading would allocate a term list per
    // alias per direction for numbers the sweep discards.
    let query = query_of(query_side, title.to_owned());
    let candidate = candidate_of(candidate_side, trigram);
    let mut explained = explain(&query, &candidate);
    let scored = explained.assessment.signals;
    let signals = pair_rules(scored, query_side, candidate_side, title, origin);
    let canonicals = || {
        format!(
            "the canonical titles {:?} and {:?}",
            query_side.normalized_title, candidate_side.normalized_title
        )
    };
    // Zero-delta terms: the pair rules veto without scoring, and the terms must still sum to the
    // score.
    if signals.numeric_conflict && !scored.numeric_conflict {
        explained.terms.push(ScoreTerm {
            rule: "numeric_conflict",
            delta: 0.0,
            detail: format!("{} carry different numbers", canonicals()),
        });
    }
    if signals.edition_conflict && !scored.edition_conflict {
        explained.terms.push(ScoreTerm {
            rule: "edition_conflict",
            delta: 0.0,
            detail: format!("{} name different editions or arcs", canonicals()),
        });
    }
    if scored.edition_conflict && !signals.edition_conflict {
        // The uncensored rule cleared the veto; a term left behind would still explain it.
        explained.terms.retain(|t| t.rule != "edition_conflict");
    }
    push_id_terms(&mut explained.terms, &signals, query_side, candidate_side);
    explained.assessment.signals = signals;

    PairReading {
        assessment: explained.assessment,
        base: explained.base,
        terms: explained.terms,
        matched_query_title: title.to_owned(),
        matched_candidate_title: explained.matched_candidate_title,
        via_alias: explained.via_alias,
        query_is_left,
    }
}

/// One zero-delta term per tracker signal; both fire when one tracker agrees and another differs.
fn push_id_terms(
    terms: &mut Vec<ScoreTerm>,
    signals: &MatchSignals,
    query: PairSide<'_>,
    candidate: PairSide<'_>,
) {
    for (on, rule, verb) in [
        (
            signals.external_id_agreement,
            "external_id_agreement",
            "share a tracker id",
        ),
        (
            signals.external_id_conflict,
            "external_id_conflict",
            "map to different entries",
        ),
    ] {
        if on {
            let detail = format!("{verb}: {} and {}", id_list(query), id_list(candidate));
            terms.push(ScoreTerm {
                rule,
                delta: 0.0,
                detail,
            });
        }
    }
}

/// A median live-chapter gap at or under this many hours reads as one work.
///
/// Pairs known to be one work have a median gap of about 4 hours, so the bound leaves a wide
/// margin.
pub const LIVE_AGREEMENT_HOURS: f64 = 72.0;

/// A median live-chapter gap over this many hours (two weeks) reads as two works.
pub const LIVE_CONFLICT_HOURS: f64 = 24.0 * 14.0;

/// Returns whether a judged pair is worth the live-timing query: an alias hit, or a pair going to
/// review.
///
/// Timing is the expensive part of judging a pair and only changes these verdicts. It
/// corroborates an alias, and an operator wants it before merging a review pair.
#[must_use]
pub fn wants_live_timing(reading: &PairReading, verdict: &Adjudication) -> bool {
    reading.assessment.signals.alias_identity || verdict.verdict == MergeVerdict::Review
}

/// Folds the pair's live chapter timing into a reading.
///
/// A gap of at most [`LIVE_AGREEMENT_HOURS`] is `live_timing_agreement`, and one over
/// [`LIVE_CONFLICT_HOURS`] is `live_timing_conflict`. A gap between the two, or no timing, is
/// neither. Absence says nothing: most works are finished, and back catalogues are bulk-imported.
pub fn apply_live_timing(reading: &mut PairReading, timing: LiveTiming) {
    let Some(gap) = timing.median_gap_hours else {
        return;
    };
    let signals = &mut reading.assessment.signals;
    let rule = if gap <= LIVE_AGREEMENT_HOURS {
        signals.live_timing_agreement = true;
        "live_timing_agreement"
    } else if gap > LIVE_CONFLICT_HOURS {
        signals.live_timing_conflict = true;
        "live_timing_conflict"
    } else {
        return;
    };
    reading.terms.push(ScoreTerm {
        rule,
        delta: 0.0,
        detail: format!(
            "{} live chapters, median {gap:.1} h apart",
            timing.shared_live_chapters
        ),
    });
}

fn query_of(side: PairSide<'_>, normalized_title: String) -> Query {
    Query {
        normalized_title,
        content_type: side.content_type,
        release_year: side.release_year,
        tags: side.tags.to_vec(),
        authors: side.authors.to_vec(),
    }
}

fn candidate_of(side: PairSide<'_>, similarity: f32) -> Candidate {
    Candidate {
        series_id: side.series_id,
        normalized_title: side.normalized_title.to_owned(),
        similarity,
        alt_normalized_titles: side.alt_normalized_titles.to_vec(),
        source_titles: side.source_titles.to_vec(),
        canonical_listed: side.canonical_listed,
        content_type: side.content_type,
        release_year: side.release_year,
        tags: side.tags.to_vec(),
        authors: side.authors.to_vec(),
    }
}

/// Returns whether both sides know their languages and the sets differ.
///
/// An unknown language blocks nothing; two known, different sets mean a merge would put two
/// language editions in one series (matching plan v2, 2.8).
fn languages_conflict(a: &[String], b: &[String]) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (sa, sb): (
        std::collections::BTreeSet<&String>,
        std::collections::BTreeSet<&String>,
    ) = (a.iter().collect(), b.iter().collect());
    sa != sb
}

/// A canonical title no source lists came from a tracker mapping, and reads as an alias.
const fn canonical_origin(side: PairSide<'_>) -> Origin {
    if side.canonical_listed {
        Origin::Canonical
    } else {
        Origin::Alias
    }
}

/// A side's canonical title and its sources' listing titles.
fn primary_titles(side: PairSide<'_>) -> impl Iterator<Item = &str> {
    std::iter::once(side.normalized_title).chain(side.source_titles.iter().map(String::as_str))
}

/// How strong a reading's claim is: a primary identity, a corroborated alias, an alias, nothing.
const fn class(signals: MatchSignals) -> u8 {
    if signals.is_primary_identity() {
        3
    } else if signals.is_corroborated_alias() {
        2
    } else if signals.alias_identity {
        1
    } else {
        0
    }
}

/// Which of the query side's titles a reading scored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Canonical,
    Source,
    Alias,
}

/// Applies the rules that need both sides' facts to one reading's signals.
///
/// An identity hit through one of the query side's other titles is relabelled. `exact_title`
/// and `compact_identity` assert that the two canonical titles are the same string: the console
/// renders that as a badge, the auto-merge journal records it as the reason a row was deleted,
/// and [`adjudicate`] merges on it. Through a source's listing title the hit is
/// `source_title_identity`, still primary; through a synonym it is an alias hit, held to the
/// alias rules.
///
/// The `AniList` ids are compared here, not in `assess`, because only a pair has an id on both
/// sides.
fn pair_rules(
    mut signals: MatchSignals,
    query_side: PairSide<'_>,
    candidate_side: PairSide<'_>,
    query_title: &str,
    origin: Origin,
) -> MatchSignals {
    let canonicals = [query_side.normalized_title, candidate_side.normalized_title];
    let primary_hit = signals.exact_title || signals.compact_identity;
    let alias_hit = match origin {
        Origin::Alias if primary_hit || signals.source_title_identity => {
            signals.exact_title = false;
            signals.compact_identity = false;
            signals.source_title_identity = false;
            true
        }
        Origin::Source if primary_hit => {
            signals.exact_title = false;
            signals.compact_identity = false;
            signals.source_title_identity = true;
            signals.alias_identity
        }
        _ => signals.alias_identity,
    };
    if alias_hit {
        // `assess` already held a candidate-side alias to the candidate's canonical title; this
        // adds the query side's, and covers a query-side alias outright.
        signals.alias_identity = alias_counts_as_identity(query_title, &canonicals);
        signals.containment |= canonicals.iter().any(|c| is_franchise_name(query_title, c));
    }
    signals.numeric_conflict |= numbers_conflict(canonicals[0], &canonicals[1..]);
    if carries_uncensored(primary_titles(query_side))
        && carries_uncensored(primary_titles(candidate_side))
    {
        // Both sides are the uncensored listing: a title that omits the marker is no edition
        // conflict, including the one `assess` found between this reading and a canonical.
        signals.edition_conflict = editions_conflict_besides_uncensored(query_title, canonicals[1])
            || editions_conflict_besides_uncensored(canonicals[0], canonicals[1]);
    } else {
        signals.edition_conflict |= editions_conflict(canonicals[0], canonicals[1])
            || uncensored_on_one_side(primary_titles(query_side), primary_titles(candidate_side));
    }
    signals.language_conflict |= languages_conflict(query_side.languages, candidate_side.languages);
    let (agreement, conflict) = ids_compare(&strong_ids(query_side), &strong_ids(candidate_side));
    signals.external_id_agreement = agreement;
    signals.external_id_conflict = conflict;
    signals
}

/// One tracker id a side holds, from a mapping or a source's own link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StrongId<'a> {
    pub(crate) kind: &'a str,
    pub(crate) id: &'a str,
    pub(crate) trusted: bool,
}

impl StrongId<'_> {
    fn key(&self) -> String {
        format!("{}:{}", self.kind, self.id)
    }
}

/// The side's `AniList` mapping plus every id its sources publish.
pub(crate) fn strong_ids(side: PairSide<'_>) -> Vec<StrongId<'_>> {
    let mapped = side.anilist_id.map(|id| StrongId {
        kind: "anilist",
        id,
        trusted: side.anilist_trusted,
    });
    let linked = side.source_ids.iter().filter_map(|key| {
        let (kind, id) = key.split_once(':')?;
        Some(StrongId {
            kind,
            id,
            trusted: true,
        })
    });
    mapped.into_iter().chain(linked).collect()
}

/// The side's ids as `kind:id`, comma-separated, for an explanation.
fn id_list(side: PairSide<'_>) -> String {
    strong_ids(side)
        .iter()
        .map(StrongId::key)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Returns `(agreement, conflict)` over two sides' ids, kind by kind.
///
/// Agreement needs a shared id trusted on both sides: an unverified mapping read as agreement
/// turns an alias into an automatic merge. Conflict is a kind both sides name with no id in
/// common, whatever the origin, because disagreement only ever holds a pair.
fn ids_compare(a: &[StrongId<'_>], b: &[StrongId<'_>]) -> (bool, bool) {
    let mut agreement = false;
    let mut conflict = false;
    for kind in a.iter().map(|i| i.kind) {
        let theirs: Vec<&StrongId<'_>> = b.iter().filter(|i| i.kind == kind).collect();
        if theirs.is_empty() {
            continue;
        }
        let ours = a.iter().filter(|i| i.kind == kind);
        let mut shared = false;
        for mine in ours {
            for other in theirs.iter().filter(|o| o.id == mine.id) {
                shared = true;
                agreement |= mine.trusted && other.trusted;
            }
        }
        conflict |= !shared;
    }
    (agreement, conflict)
}
