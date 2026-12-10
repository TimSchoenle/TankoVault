//! Owns scorer v2's author comparison: which credits are names, when two credit lists agree, and
//! when their disagreement is evidence at all.

use std::collections::BTreeSet;

use tankovault_domain::normalize_name;
use tankovault_domain::title_keys::{Script, title_script};

/// Distinct names past which a credit list is a bag merged from many listings, not a credit.
///
/// The shadow sweep of 2026-12-10 showed lists of 13 to 18 entries (translators, studios, every
/// spelling of every name) on series sourced from a dozen mirrors; any second list "conflicts"
/// with such a bag as readily as it agrees.
const MAX_CLEAN_NAMES: usize = 6;

/// Credits a provider prints in place of a name.
const PLACEHOLDER_CREDITS: &[&str] = &[
    "unknown",
    "updating",
    "none",
    "na",
    "tba",
    "tbd",
    "various",
    "anonymous",
    "author",
    "artist",
    "null",
];

/// How two credit lists compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Credits {
    /// A name appears on both sides.
    Agree,
    /// Both lists are clean and share no name.
    Conflict,
    /// They share no name, but at least one list is too noisy for that to mean anything.
    Unverified,
    /// At least one side has no usable name.
    Missing,
}

/// Where a candidate name came from within its credit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// The credit as written, which held no delimiter.
    Whole,
    /// The credit as written, which also split into pieces: a candidate, not a person.
    Joined,
    /// One delimited piece of a credit.
    Piece,
}

/// One cleaned name: its folded parts, and the parts run together in both orders.
struct Name {
    parts: BTreeSet<String>,
    forward: String,
    backward: String,
    origin: Origin,
}

impl Name {
    fn parse(raw: &str, origin: Origin) -> Option<Self> {
        let normalized = normalize_name(raw);
        let parts: Vec<String> = normalized.split_whitespace().map(fold_part).collect();
        let forward: String = parts.concat();
        if forward.chars().count() < 3 {
            return None;
        }
        let backward: String = parts.iter().rev().map(String::as_str).collect();
        Some(Self {
            parts: parts.into_iter().collect(),
            forward,
            backward,
            origin,
        })
    }

    fn script(&self) -> Script {
        title_script(&self.forward)
    }

    /// The same person: equal part sets (`Oda Eiichiro`, `Eiichiro Oda`), the same letters
    /// across a hyphen or space in either order (`Sae-Nal Park`, `PARK Saenal`), or one
    /// multi-part name inside another. Symmetric, so the side a pair is read from cannot change
    /// the answer.
    fn same_as(&self, other: &Self) -> bool {
        // `Ito, Junji` and `Ito, Osamu` both yield the piece `Ito`; a lone surname split off two
        // credits is no evidence that the people are one.
        if self.parts.len() == 1
            && other.parts.len() == 1
            && self.origin == Origin::Piece
            && other.origin == Origin::Piece
        {
            return false;
        }
        self.parts == other.parts
            || self.forward == other.forward
            || self.forward == other.backward
            || self.backward == other.forward
            || (self.parts.len() >= 2
                && other.parts.len() >= 2
                && (self.parts.is_subset(&other.parts) || other.parts.is_subset(&self.parts)))
    }
}

/// Folds the romanisation variants of one name part: `Itou`/`Ito`, `Yuuki`/`Yuki`.
fn fold_part(part: &str) -> String {
    part.replace("ou", "o")
        .replace("oo", "o")
        .replace("uu", "u")
}

/// One side's credits, cleaned.
struct CreditList {
    names: Vec<Name>,
    /// A credit was dropped as junk, so the list was scraped from somewhere that prints junk.
    noisy: bool,
}

impl CreditList {
    fn parse(raw: &[String]) -> Self {
        let mut names = Vec::new();
        let mut noisy = false;
        for credit in raw {
            // The whole credit and each delimited piece are candidates: `Ito, Junji` is one
            // person, `Atenmaru, nicoliedc` is two, and only agreement can tell them apart.
            let pieces: Vec<&str> = credit
                .split([',', '/', ';', '|', '(', ')', '[', ']', '、', '・'])
                .filter(|p| !p.trim().is_empty())
                .collect();
            let whole = if pieces.len() > 1 {
                Origin::Joined
            } else {
                Origin::Whole
            };
            let candidates = std::iter::once((credit.as_str(), whole)).chain(
                pieces
                    .iter()
                    .filter(|_| pieces.len() > 1)
                    .map(|p| (*p, Origin::Piece)),
            );
            for (candidate, origin) in candidates {
                if is_junk(candidate) {
                    noisy = true;
                } else if let Some(name) = Name::parse(candidate, origin) {
                    names.push(name);
                }
            }
        }
        Self { names, noisy }
    }

    /// Distinct people, counted on the run-together key; a joined credit is not a person.
    fn distinct(&self) -> usize {
        self.names
            .iter()
            .filter(|n| n.origin != Origin::Joined)
            .map(|n| n.forward.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    }

    fn scripts(&self) -> BTreeSet<ScriptKey> {
        self.names.iter().map(|n| ScriptKey(n.script())).collect()
    }
}

/// [`Script`] with an order, so a list's scripts can be collected into a set.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ScriptKey(Script);

impl ScriptKey {
    const fn rank(self) -> u8 {
        match self.0 {
            Script::Latin => 0,
            Script::Kana => 1,
            Script::Han => 2,
            Script::Hangul => 3,
            Script::Mixed => 4,
        }
    }
}

impl PartialOrd for ScriptKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ScriptKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.rank().cmp(&other.rank())
    }
}

/// A credit that is a date, a truncation or a placeholder rather than a name.
///
/// Dates are caught by their digits (`November 27, 2026` and both its halves); a month name alone
/// is not junk, since `May Chen` is a name.
fn is_junk(piece: &str) -> bool {
    let trimmed = piece.trim();
    if trimmed.ends_with("...") || trimmed.ends_with('…') {
        return true;
    }
    if trimmed.bytes().any(|b| b.is_ascii_digit()) {
        return true;
    }
    let normalized = normalize_name(trimmed);
    let compact: String = normalized.split_whitespace().collect();
    PLACEHOLDER_CREDITS.contains(&compact.as_str())
}

/// Compares two credit lists for scorer v2.
///
/// Agreement is taken from any name, however noisy the list. A disagreement counts as a
/// [`Credits::Conflict`] only between two clean lists of comparable script: a list that carried
/// a junk credit, holds more than [`MAX_CLEAN_NAMES`] people, shares no script with the other, or
/// holds a name in a script [`title_script`] cannot classify is [`Credits::Unverified`].
pub(crate) fn compare_credits(a: &[String], b: &[String]) -> Credits {
    let (a, b) = (CreditList::parse(a), CreditList::parse(b));
    if a.names.is_empty() || b.names.is_empty() {
        return Credits::Missing;
    }
    if a.names.iter().any(|x| b.names.iter().any(|y| x.same_as(y))) {
        return Credits::Agree;
    }
    // `Mixed` is "not classifiable" (Cyrillic and Arabic both land there), so it is never
    // evidence that two lists are comparable.
    let (sa, sb) = (a.scripts(), b.scripts());
    let unclassified = ScriptKey(Script::Mixed);
    let mixed_script =
        sa.is_disjoint(&sb) || sa.contains(&unclassified) || sb.contains(&unclassified);
    if a.noisy
        || b.noisy
        || a.distinct() > MAX_CLEAN_NAMES
        || b.distinct() > MAX_CLEAN_NAMES
        || mixed_script
    {
        Credits::Unverified
    } else {
        Credits::Conflict
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn name_order_hyphens_and_long_vowels_agree() {
        for (a, b) in [
            ("Itou Junji", "Junji Ito"),
            ("Sae-Nal Park", "PARK Saenal"),
            ("LEE Dong Wook", "Dong Wook Lee"),
            ("Ito, Junji", "Junji Ito"),
        ] {
            assert_eq!(
                compare_credits(&list(&[a]), &list(&[b])),
                Credits::Agree,
                "{a} / {b}"
            );
        }
    }

    /// Only `forward == backward` was checked, so `Sae-Nal Park` / `Park Saenal` agreed read one
    /// way and conflicted read the other, and a pair's score depended on its id order.
    #[test]
    fn agreement_does_not_depend_on_which_side_is_read_first() {
        for (a, b) in [
            ("Sae-Nal Park", "Park Saenal"),
            ("Park Saenal", "Sae-Nal Park"),
        ] {
            assert_eq!(
                compare_credits(&list(&[a]), &list(&[b])),
                Credits::Agree,
                "{a} / {b}"
            );
        }
    }

    /// Splitting `Ito, Junji` and `Ito, Osamu` left the piece `Ito` on both sides, which agreed
    /// and could lift two different people's works to a merge.
    #[test]
    fn a_shared_surname_split_off_two_credits_does_not_agree() {
        assert_eq!(
            compare_credits(&list(&["Ito, Junji"]), &list(&["Ito, Osamu"])),
            Credits::Conflict
        );
    }

    /// A month-first rule dropped `May Chen` as a date, turning a real disagreement into
    /// `Missing`, which escapes the review cap.
    #[test]
    fn a_month_name_is_still_a_name() {
        assert_eq!(
            compare_credits(&list(&["May Chen"]), &list(&["Junji Ito"])),
            Credits::Conflict
        );
    }

    /// The joined whole credit was counted beside its six pieces, so six people read as seven and
    /// the list was wrongly treated as a bag.
    #[test]
    fn six_people_in_one_credit_count_as_six() {
        let joined = list(&["A One, B Two, C Three, D Four, E Five, F Six"]);
        assert_eq!(
            compare_credits(&joined, &list(&["Someone Else"])),
            Credits::Conflict
        );
    }

    /// Only Latin against native script was caught, so kana against hangul still conflicted.
    #[test]
    fn two_native_scripts_cannot_conflict() {
        assert_eq!(
            compare_credits(&list(&["たなかひろし"]), &list(&["다나카히로시"])),
            Credits::Unverified
        );
    }

    /// Cyrillic and Arabic both classify as `Mixed`, which compared as the same script and so
    /// conflicted.
    #[test]
    fn unclassifiable_scripts_cannot_conflict() {
        assert_eq!(
            compare_credits(&list(&["иванов"]), &list(&["محمد"])),
            Credits::Unverified
        );
    }

    #[test]
    fn a_name_inside_a_delimited_credit_agrees() {
        assert_eq!(
            compare_credits(
                &list(&["Jeoksae, The Eun, Geulihwimori"]),
                &list(&["Geulihwimori"])
            ),
            Credits::Agree
        );
    }

    /// Scraped dates ("November 27, 2026") sat in credit lists beside the real names, so a
    /// list carrying them conflicted with every clean list that spelled the author differently,
    /// and v2 withdrew same-work pairs from the queue on that conflict alone (shadow sweep,
    /// 2026-12-10).
    #[test]
    fn a_list_carrying_dates_cannot_conflict() {
        assert_eq!(
            compare_credits(
                &list(&["Kkwiok", "November 27, 2026", "December 3, 2026"]),
                &list(&["Someone Else"])
            ),
            Credits::Unverified
        );
    }

    #[test]
    fn a_bag_of_names_cannot_conflict() {
        let bag = list(&[
            "A One", "B Two", "C Three", "D Four", "E Five", "F Six", "G Seven",
        ]);
        assert_eq!(
            compare_credits(&bag, &list(&["Someone Else"])),
            Credits::Unverified
        );
    }

    #[test]
    fn native_script_against_romanised_cannot_conflict() {
        assert_eq!(
            compare_credits(&list(&["글적새"]), &list(&["Jeoksae"])),
            Credits::Unverified
        );
    }

    #[test]
    fn two_clean_lists_with_different_names_conflict() {
        assert_eq!(
            compare_credits(
                &list(&["Yamata Nagato"]),
                &list(&["Koidanuki", "Mori Miki"])
            ),
            Credits::Conflict
        );
    }

    #[test]
    fn placeholders_alone_are_missing() {
        assert_eq!(
            compare_credits(&list(&["Unknown"]), &list(&["Junji Ito"])),
            Credits::Missing
        );
    }
}
