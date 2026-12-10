//! Proposes how to split one series whose sources list more than one work.
//!
//! The repair pass for contaminated hubs (matching plan v2, section 4 step 4) applies these
//! partitions without review, so the rule leans hard towards *not* splitting: two sources stay
//! together on any sign that they are one work, and only what nothing ties to the rest leaves.

use crate::LIVE_AGREEMENT_HOURS;
use crate::edition::editions_conflict;
use crate::similarity::{edit_ratio, numeric_signature, token_set_ratio};
use tankovault_domain::compact_key;

/// One source of the series being partitioned.
#[derive(Debug, Clone, PartialEq)]
pub struct PartitionSource<'a> {
    /// The source's normalized listing title; empty when the provider gave none.
    pub title: &'a str,
    /// Chapters the source carries.
    pub chapters: i64,
}

/// Everything the partitioner reads about one series.
#[derive(Debug, Clone, PartialEq)]
pub struct PartitionInput<'a> {
    /// The series' sources, in any order.
    pub sources: Vec<PartitionSource<'a>>,
    /// Titles that name the work the series is about: its canonical title and the tracker's
    /// titles for it. A source matching one belongs to the part that stays.
    pub anchors: Vec<&'a str>,
    /// `(i, j, median gap in hours)` for source pairs with enough shared live chapters.
    pub timing: Vec<(usize, usize, f64)>,
}

/// The proposed split: indexes into [`PartitionInput::sources`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Partition {
    /// The sources that stay on the series.
    pub stays: Vec<usize>,
    /// Each group leaves for a series of its own. Empty means "do not split".
    pub leaves: Vec<Vec<usize>>,
}

/// Lowest word-set ratio at which two listing titles read as one work.
const SAME_WORK_TOKEN_RATIO: f32 = 0.8;
/// Lowest edit ratio at which two listing titles read as one work.
const SAME_WORK_EDIT_RATIO: f32 = 0.9;

/// Returns whether two listing titles plausibly name one work.
///
/// Generous on purpose: a false "same" only leaves a stray in place, a false "different" splits
/// a work in two. Differing numbers or editions are the exception, since those name another work
/// however close the rest of the title is.
#[must_use]
pub fn titles_plausibly_same(a: &str, b: &str) -> bool {
    if a.trim().is_empty() || b.trim().is_empty() {
        return false;
    }
    if numeric_signature(a) != numeric_signature(b) || editions_conflict(a, b) {
        return false;
    }
    let (ka, kb) = (compact_key(a), compact_key(b));
    ka == kb
        || doubled_last_letter(&ka, &kb)
        || doubled_last_letter(&kb, &ka)
        || token_set_ratio(a, b) >= SAME_WORK_TOKEN_RATIO
        || edit_ratio(a, b) >= SAME_WORK_EDIT_RATIO
}

/// Returns whether `long` is `short` with its last letter repeated, the stray character one
/// mirror family appends (`Spyfamilyy`, `Super Genee`).
fn doubled_last_letter(long: &str, short: &str) -> bool {
    long.strip_prefix(short)
        .is_some_and(|rest| rest.chars().count() == 1 && short.ends_with(rest))
}

/// Proposes a partition of one series' sources.
///
/// Sources join when their titles plausibly name one work or their live chapters land within
/// [`LIVE_AGREEMENT_HOURS`], unless the join would put titles with differing numbers or
/// editions together. A group holding a titleless source stays. The part that stays is
/// the one matching an anchor, else the one with the most chapters. A leaving group with no
/// chapters at all stays as well: it is a dead listing, not a work worth a series.
///
/// ```
/// use tankovault_matcher::partition::{PartitionInput, PartitionSource, partition};
///
/// let source = |title| PartitionSource { title, chapters: 10 };
/// let split = partition(&PartitionInput {
///     sources: vec![source("solo leveling"), source("sololeveling"), source("hunter guild")],
///     anchors: vec!["solo leveling"],
///     timing: vec![],
/// });
/// assert_eq!(split.stays, vec![0, 1]);
/// assert_eq!(split.leaves, vec![vec![2]]);
/// ```
#[must_use]
pub fn partition(input: &PartitionInput<'_>) -> Partition {
    let n = input.sources.len();
    let mut parent: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in (i + 1)..n {
            if titles_plausibly_same(input.sources[i].title, input.sources[j].title) {
                union(&mut parent, i, j);
            }
        }
    }
    for &(i, j, gap) in &input.timing {
        // Overlapping releases are no evidence against an explicit sequel or edition marker, and
        // a join through a third source would carry the conflict in all the same.
        if i < n
            && j < n
            && gap <= LIVE_AGREEMENT_HOURS
            && !components_conflict(input, &mut parent, i, j)
        {
            union(&mut parent, i, j);
        }
    }

    // Grouped by root over every source, so a titleless source keeps whatever it is joined to.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let root = find(&mut parent, i);
        if let Some(group) = groups.iter_mut().find(|g| find(&mut parent, g[0]) == root) {
            group.push(i);
        } else {
            groups.push(vec![i]);
        }
    }
    if groups.len() < 2 {
        return Partition {
            stays: (0..n).collect(),
            leaves: Vec::new(),
        };
    }

    let anchored = |g: &Vec<usize>| {
        g.iter().any(|&i| {
            input
                .anchors
                .iter()
                .any(|a| titles_plausibly_same(input.sources[i].title, a))
        })
    };
    let titleless = |g: &Vec<usize>| g.iter().any(|&i| input.sources[i].title.trim().is_empty());
    let chapters = |g: &Vec<usize>| g.iter().map(|&i| input.sources[i].chapters).sum::<i64>();
    let keep = groups
        .iter()
        .position(anchored)
        .or_else(|| {
            groups
                .iter()
                .enumerate()
                .max_by_key(|(_, g)| chapters(g))
                .map(|(k, _)| k)
        })
        .unwrap_or(0);

    let mut stays = groups.swap_remove(keep);
    let mut leaves = Vec::new();
    for group in groups {
        // A second anchored group is the tracker's own title under another spelling, not a
        // stray; a group holding a titleless source cannot be shown to be another work.
        if chapters(&group) == 0 || anchored(&group) || titleless(&group) {
            stays.extend(group);
        } else {
            leaves.push(group);
        }
    }
    stays.sort_unstable();
    leaves.sort();
    Partition { stays, leaves }
}

/// Returns whether joining the components of `i` and `j` would put two titles with differing
/// numbers or editions together.
fn components_conflict(
    input: &PartitionInput<'_>,
    parent: &mut [usize],
    i: usize,
    j: usize,
) -> bool {
    let (ri, rj) = (find(parent, i), find(parent, j));
    if ri == rj {
        return false;
    }
    let titles = |root: usize, parent: &mut [usize]| -> Vec<&str> {
        (0..input.sources.len())
            .filter(|&k| find(parent, k) == root)
            .map(|k| input.sources[k].title)
            .filter(|t| !t.trim().is_empty())
            .collect()
    };
    let (a, b) = (titles(ri, parent), titles(rj, parent));
    a.iter().any(|x| {
        b.iter()
            .any(|y| numeric_signature(x) != numeric_signature(y) || editions_conflict(x, y))
    })
}

fn find(parent: &mut [usize], i: usize) -> usize {
    let mut root = i;
    while parent[root] != root {
        root = parent[root];
    }
    let mut at = i;
    while parent[at] != root {
        let next = parent[at];
        parent[at] = root;
        at = next;
    }
    root
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (find(parent, a), find(parent, b));
    if ra != rb {
        parent[ra.max(rb)] = ra.min(rb);
    }
}

/// Partitions by a key each source carries: one part per key, an unkeyed source stays.
///
/// For the deterministic repairs (language, uncensored, gallery identity), where the key alone
/// says which work a source lists. The part that stays is `stay` when some source carries it,
/// else the keyed part with the most chapters. A leaving part with no chapters stays, as in
/// [`partition`].
///
/// ```
/// use tankovault_matcher::partition::partition_by_key;
///
/// let split = partition_by_key(&[Some("en"), Some("de"), None], &[90, 40, 5], None);
/// assert_eq!(split.stays, vec![0, 2]);
/// assert_eq!(split.leaves, vec![vec![1]]);
/// ```
#[must_use]
pub fn partition_by_key(keys: &[Option<&str>], chapters: &[i64], stay: Option<&str>) -> Partition {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let Some(key) = key else { continue };
        match groups.iter_mut().find(|(k, _)| k == key) {
            Some((_, members)) => members.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    let total = |g: &[usize]| {
        g.iter()
            .map(|&i| chapters.get(i).copied().unwrap_or(0))
            .sum::<i64>()
    };
    let kept = groups
        .iter()
        .position(|(k, _)| Some(*k) == stay)
        .or_else(|| {
            (0..groups.len()).max_by(|&x, &y| {
                total(&groups[x].1)
                    .cmp(&total(&groups[y].1))
                    .then_with(|| y.cmp(&x))
            })
        });
    let mut split = Partition::default();
    for (index, (_, members)) in groups.into_iter().enumerate() {
        if Some(index) == kept || total(&members) == 0 {
            split.stays.extend(members);
        } else {
            split.leaves.push(members);
        }
    }
    split.stays.extend(
        keys.iter()
            .enumerate()
            .filter(|(_, k)| k.is_none())
            .map(|(i, _)| i),
    );
    split.stays.sort_unstable();
    split
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(title: &str, chapters: i64) -> PartitionSource<'_> {
        PartitionSource { title, chapters }
    }

    /// **The traced SSS series splits one part per work, and the reader state stays with the
    /// Paladin part.** Matching plan v2, traced case: ten works under one series.
    #[test]
    fn the_traced_hub_splits_by_work() {
        let split = partition(&PartitionInput {
            sources: vec![
                src("sss ji chaoyue changli de sheng qishii", 230),
                src("sss ji chaoyue changli de sheng qishi", 217),
                src("super gene", 120),
                src("super genee", 120),
                src("hunter guild", 40),
                src("i shall seal the heavens", 300),
            ],
            anchors: vec!["sss ji chaoyue changli de shengqishi"],
            timing: vec![],
        });
        assert_eq!(split.stays, vec![0, 1]);
        assert_eq!(split.leaves, vec![vec![2, 3], vec![4], vec![5]]);
    }

    /// **A work listed under its English and romaji names is not split when its chapters land
    /// together.** The clean hubs are translation churn; title alone would split them.
    #[test]
    fn live_timing_keeps_translations_together() {
        let split = partition(&PartitionInput {
            sources: vec![src("solo leveling", 200), src("na honjaman level up", 200)],
            anchors: vec![],
            timing: vec![(0, 1, 5.0)],
        });
        assert_eq!(split.leaves, Vec::<Vec<usize>>::new());
    }

    /// The tracker's English title anchors a listing that shares no words with the canonical.
    #[test]
    fn an_anchor_keeps_a_translated_listing() {
        let split = partition(&PartitionInput {
            sources: vec![src("na honjaman level up", 10), src("solo leveling", 10)],
            anchors: vec!["na honjaman level up", "solo leveling"],
            timing: vec![],
        });
        assert_eq!(split.leaves, Vec::<Vec<usize>>::new());
    }

    /// Dead listings and titleless sources never leave on their own.
    #[test]
    fn dead_and_titleless_sources_stay() {
        let split = partition(&PartitionInput {
            sources: vec![src("berserk", 300), src("vagabond", 0), src("", 5)],
            anchors: vec![],
            timing: vec![],
        });
        assert_eq!(split.stays, vec![0, 1, 2]);
        assert_eq!(split.leaves, Vec::<Vec<usize>>::new());
    }

    /// **An uncensored listing leaves its censored twin.** Owner decision 2026-12-09.
    #[test]
    fn an_uncensored_listing_is_its_own_work() {
        let split = partition(&PartitionInput {
            sources: vec![
                src("secret class", 200),
                src("secret class uncensored", 150),
            ],
            anchors: vec!["secret class"],
            timing: vec![],
        });
        assert_eq!(split.leaves, vec![vec![1]]);
    }

    /// **Shared live timing does not join an uncensored listing to its censored twin.**
    ///
    /// The timing join ignored explicit markers, so overlapping releases kept the uncensored
    /// edition (or a numbered sequel) on the hub.
    #[test]
    fn live_timing_does_not_override_an_edition_or_sequel() {
        let split = partition(&PartitionInput {
            sources: vec![
                src("secret class", 200),
                src("secret class uncensored", 150),
                src("overlord 2", 50),
            ],
            anchors: vec!["secret class"],
            timing: vec![(0, 1, 5.0), (1, 2, 5.0)],
        });
        assert_eq!(split.leaves, vec![vec![1], vec![2]]);
    }

    /// **A titleless source keeps its live-timing partner in place.**
    ///
    /// Titleless sources were set aside before grouping, so a listing joined to one by timing
    /// could leave while its partner stayed.
    #[test]
    fn a_titleless_source_keeps_its_timing_group() {
        let split = partition(&PartitionInput {
            sources: vec![src("berserk", 300), src("hunter guild", 40), src("", 40)],
            anchors: vec!["berserk"],
            timing: vec![(1, 2, 5.0)],
        });
        assert_eq!(split.leaves, Vec::<Vec<usize>>::new());
    }

    /// Sequels are different works even when the rest of the title is identical.
    #[test]
    fn a_sequel_is_its_own_work() {
        assert!(!titles_plausibly_same("overlord", "overlord 2"));
        assert!(titles_plausibly_same("spyfamily", "spy family"));
    }

    #[test]
    fn a_preferred_key_stays_even_with_fewer_chapters() {
        let split = partition_by_key(
            &[Some("plain"), Some("uncensored"), Some("plain")],
            &[10, 400, 5],
            Some("plain"),
        );
        assert_eq!(split.stays, vec![0, 2]);
        assert_eq!(split.leaves, vec![vec![1]]);
    }

    #[test]
    fn one_key_never_splits() {
        let split = partition_by_key(&[Some("en"), None, Some("en")], &[1, 2, 3], None);
        assert_eq!(split.leaves, Vec::<Vec<usize>>::new());
        assert_eq!(split.stays, vec![0, 1, 2]);
    }

    #[test]
    fn a_dead_part_stays_instead_of_becoming_an_empty_series() {
        let split = partition_by_key(&[Some("en"), Some("de")], &[10, 0], None);
        assert_eq!(split.leaves, Vec::<Vec<usize>>::new());
    }
}
