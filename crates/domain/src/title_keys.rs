//! Secondary matching keys derived from a [`crate::normalize_title`] key, each with one role.
//!
//! The normalized key itself stays byte-compatible because it is persisted. These keys are
//! computed beside it: [`folded_key`] for blocking romanisation variants, [`base_and_markers`] for
//! telling a sequel or edition from the same work, [`title_script`] for deciding which two titles
//! are comparable at all.

/// The writing system a title is in, which decides whether two titles can be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    /// Latin letters and digits only.
    Latin,
    /// Hiragana or katakana, with or without Han.
    Kana,
    /// Han ideographs only.
    Han,
    /// Hangul, with or without Han.
    Hangul,
    /// Latin beside a native script, or nothing classifiable.
    Mixed,
}

/// Returns the script of a title, raw or normalized.
///
/// ```
/// use tankovault_domain::title_keys::{Script, title_script};
///
/// assert_eq!(title_script("Solo Leveling"), Script::Latin);
/// assert_eq!(title_script("俺だけレベルアップな件"), Script::Kana);
/// assert_eq!(title_script("나 혼자만 레벨업"), Script::Hangul);
/// assert_eq!(title_script("我独自升级"), Script::Han);
/// assert_eq!(title_script("SSS급"), Script::Mixed);
/// ```
#[must_use]
pub fn title_script(title: &str) -> Script {
    let (mut latin, mut kana, mut han, mut hangul) = (false, false, false, false);
    for c in title.chars().filter(|c| c.is_alphanumeric()) {
        match c {
            '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}' => {
                kana = true;
            }
            '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '\u{f900}'..='\u{faff}' => {
                han = true;
            }
            '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' => {
                hangul = true;
            }
            _ if c.is_ascii_alphanumeric() || c.is_alphabetic() && (c as u32) < 0x0250 => {
                latin = true;
            }
            _ => return Script::Mixed,
        }
    }
    match (latin, kana, han, hangul) {
        (true, false, false, false) => Script::Latin,
        (false, true, _, false) => Script::Kana,
        (false, false, true, false) => Script::Han,
        (false, false, _, true) => Script::Hangul,
        _ => Script::Mixed,
    }
}

/// Leading articles a romanisation or translation adds or drops.
const ARTICLES: &[&str] = &["the", "a", "an"];

/// Returns the romanisation-folded, whitespace-free form of a normalized Latin key.
///
/// Folds what romanisation schemes disagree on: a leading article and a trailing `the` (from
/// `X, The`), the particle `wo` against `o`, and long vowels written `ou`/`oo`/`uu`. A key with
/// anything outside `[a-z0-9 ]` is not Latin and comes back only compacted.
///
/// Migration 0082's `title_folded(text)` is the SQL twin the blocking indexes use, and
/// `repo_matching`'s parity test holds the two to the same output; change both or neither.
///
/// ```
/// use tankovault_domain::title_keys::folded_key;
///
/// assert_eq!(folded_key("shoujo"), folded_key("shojo"));
/// assert_eq!(folded_key("koukou"), folded_key("koko"));
/// assert_eq!(folded_key("the beginning after the end"), folded_key("beginning after the end"));
/// assert_eq!(folded_key("kimi wo aishiteru"), folded_key("kimi o aishiteru"));
/// assert_eq!(folded_key("the"), "the");
/// assert_eq!(folded_key("나 혼자만 레벨업"), "나혼자만레벨업");
/// ```
#[must_use]
pub fn folded_key(normalized: &str) -> String {
    if !normalized
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b' ')
    {
        return crate::compact_key(normalized);
    }
    let mut tokens: Vec<&str> = normalized.split(' ').filter(|t| !t.is_empty()).collect();
    if tokens.len() > 1 && ARTICLES.contains(&tokens[0]) {
        tokens.remove(0);
    }
    if tokens.len() > 1 && tokens.last() == Some(&"the") {
        tokens.pop();
    }
    let joined: String = tokens
        .iter()
        .map(|t| if *t == "wo" { "o" } else { t })
        .collect();
    joined
        .replace("ou", "o")
        .replace("oo", "o")
        .replace("uu", "u")
}

/// Edition markers that name a different release of the same work.
const EDITION_MARKERS: &[&str] = &["colored", "coloured", "uncensored", "novel", "ln", "wn"];

/// Words that introduce a sequel number.
const SEQUEL_WORDS: &[&str] = &["season", "part", "vol", "volume", "arc", "chapter"];

/// Roman numerals a sequel title ends in, from two up.
const ROMAN: &[&str] = &["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];

/// Splits a normalized key into its base title and the trailing sequel and edition markers.
///
/// Markers are only taken off the end, and the base keeps at least one token, so `Season`
/// or `Part 2` alone stays a title. Each marker comes back in a canonical spelling
/// (`season 2`, `2` for `ii` or `02`, `colored`), in title order.
///
/// ```
/// use tankovault_domain::title_keys::base_and_markers;
///
/// assert_eq!(base_and_markers("overlord ii"), ("overlord".into(), vec!["2".into()]));
/// assert_eq!(
///     base_and_markers("tower of god season 2 colored"),
///     ("tower of god".into(), vec!["season 2".into(), "colored".into()]),
/// );
/// assert_eq!(base_and_markers("solo leveling 2"), ("solo leveling".into(), vec!["2".into()]));
/// assert_eq!(base_and_markers("part 2"), ("part 2".into(), vec![]));
/// assert_eq!(base_and_markers("berserk"), ("berserk".into(), vec![]));
/// ```
#[must_use]
pub fn base_and_markers(normalized: &str) -> (String, Vec<String>) {
    let tokens: Vec<&str> = normalized.split(' ').filter(|t| !t.is_empty()).collect();
    let mut end = tokens.len();
    let mut markers = Vec::new();
    while end > 1 {
        let last = tokens[end - 1];
        let numeric = last.bytes().all(|b| b.is_ascii_digit());
        if numeric && SEQUEL_WORDS.contains(&tokens[end - 2]) {
            if end == 2 {
                break;
            }
            markers.push(format!(
                "{} {}",
                canonical_sequel(tokens[end - 2]),
                canonical_number(last)
            ));
            end -= 2;
        } else if numeric || ROMAN.contains(&last) {
            markers.push(canonical_number(last));
            end -= 1;
        } else if EDITION_MARKERS.contains(&last) {
            markers.push(canonical_edition(last).to_owned());
            end -= 1;
        } else {
            break;
        }
    }
    markers.reverse();
    (tokens[..end].join(" "), markers)
}

/// A sequel number in one spelling: `02` and `ii` are both `2`, as `numbers_conflict` reads them.
fn canonical_number(token: &str) -> String {
    if let Some(i) = ROMAN.iter().position(|r| *r == token) {
        return (i + 2).to_string();
    }
    let trimmed = token.trim_start_matches('0');
    if trimmed.is_empty() { "0" } else { trimmed }.to_owned()
}

fn canonical_sequel(word: &str) -> &str {
    match word {
        "vol" => "volume",
        other => other,
    }
}

fn canonical_edition(word: &str) -> &str {
    match word {
        "coloured" => "colored",
        "ln" | "wn" => "novel",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_repeats_left_to_right_like_sql_replace() {
        // `replace` is non-overlapping and left to right in both Rust and Postgres; the SQL twin
        // depends on that.
        assert_eq!(folded_key("ooo"), "oo");
        assert_eq!(folded_key("wo wo"), "o");
    }

    /// `overlord 02` and `overlord 2` stored `["02"]` and `["2"]`, so v2 read one sequel number
    /// as two and closed the pair as distinct over a shared trusted id.
    #[test]
    fn equal_sequel_numbers_are_one_marker_and_different_ones_stay_apart() {
        let markers = |t| base_and_markers(t).1;
        assert_eq!(markers("overlord 02"), markers("overlord 2"));
        assert_eq!(markers("overlord ii"), markers("overlord 2"));
        assert_eq!(
            markers("tower of god season 02"),
            markers("tower of god season 2")
        );
        assert_ne!(markers("overlord 2"), markers("overlord 3"));
        assert_ne!(markers("overlord iii"), markers("overlord 2"));
    }

    #[test]
    fn a_title_that_is_only_a_number_keeps_it() {
        assert_eq!(base_and_markers("2"), ("2".into(), vec![]));
        assert_eq!(base_and_markers(""), (String::new(), vec![]));
    }
}
