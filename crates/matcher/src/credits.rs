//! Owns scorer v2's author comparison: which credits are names, when two credit lists agree, and
//! when their disagreement is evidence at all.

use std::collections::BTreeSet;

use tankovault_domain::normalize_name;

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

/// Month names, which reach credit lists as halves of a scraped date (`November 27, 2026`).
const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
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

/// One cleaned name: its folded parts, and the parts run together in both orders.
struct Name {
    parts: BTreeSet<String>,
    forward: String,
    backward: String,
}

impl Name {
    fn parse(raw: &str) -> Option<Self> {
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
        })
    }

    fn is_latin(&self) -> bool {
        self.forward.is_ascii()
    }

    /// The same person: equal part sets (`Oda Eiichiro`, `Eiichiro Oda`), the same letters
    /// across a hyphen or space in either order (`Sae-Nal Park`, `PARK Saenal`), or one
    /// multi-part name inside another.
    fn same_as(&self, other: &Self) -> bool {
        self.parts == other.parts
            || self.forward == other.forward
            || self.forward == other.backward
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
            let pieces = std::iter::once(credit.as_str()).chain(
                credit
                    .split([',', '/', ';', '|', '(', ')', '[', ']', '、', '・'])
                    .filter(|p| !p.trim().is_empty()),
            );
            for piece in pieces {
                if is_junk(piece) {
                    noisy = true;
                } else if let Some(name) = Name::parse(piece) {
                    names.push(name);
                }
            }
        }
        Self { names, noisy }
    }

    /// Distinct people, counted on the run-together key.
    fn distinct(&self) -> usize {
        self.names
            .iter()
            .map(|n| n.forward.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    }

    fn all_latin(&self) -> bool {
        self.names.iter().all(Name::is_latin)
    }

    fn none_latin(&self) -> bool {
        !self.names.iter().any(Name::is_latin)
    }
}

/// A credit that is a date, a truncation or a placeholder rather than a name.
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
        || normalized
            .split_whitespace()
            .next()
            .is_some_and(|w| MONTHS.contains(&w))
}

/// Compares two credit lists for scorer v2.
///
/// Agreement is taken from any name, however noisy the list. A disagreement counts as a
/// [`Credits::Conflict`] only between two clean lists of comparable script: a list that carried
/// a junk credit, holds more than [`MAX_CLEAN_NAMES`] people, or is written in a different script
/// from the other is [`Credits::Unverified`].
pub(crate) fn compare_credits(a: &[String], b: &[String]) -> Credits {
    let (a, b) = (CreditList::parse(a), CreditList::parse(b));
    if a.names.is_empty() || b.names.is_empty() {
        return Credits::Missing;
    }
    if a.names.iter().any(|x| b.names.iter().any(|y| x.same_as(y))) {
        return Credits::Agree;
    }
    let mixed_script = (a.all_latin() && b.none_latin()) || (a.none_latin() && b.all_latin());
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
