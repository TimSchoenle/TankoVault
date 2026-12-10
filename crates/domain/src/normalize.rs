//! Reduces a provider title to the matching key stored in `normalized_title`.
//!
//! Pure and deterministic: lowercase, fold diacritics and width variants, elide apostrophes
//! and combining marks, drop noise words, collapse whitespace.

/// Noise tokens that carry no discriminating signal across provider titles.
const NOISE_WORDS: &[&str] = &[
    "manga",
    "mangas",
    "manhwa",
    "manhwas",
    "manhua",
    "manhuas",
    "webtoon",
    "webtoons",
    "webcomic",
    "webcomics",
    "comic",
    "comics",
    "official",
    "raw",
    "raws",
    "scan",
    "scans",
    "scanlation",
];

/// Produces the normalized matching key for a title.
///
/// The result is lowercase ASCII-ish, punctuation-free, noise-word-free, and
/// single-spaced.
///
/// A title with no content left after folding yields an empty key, and callers check for it
/// instead of assuming non-empty input gives a non-empty key. "No content left" is wider than it
/// looks: [`char::is_alphanumeric`] is true for combining marks and for the modifier letters used
/// as apostrophes, all of which are elided, so a title of nothing but those is empty too.
/// `crates/domain/tests/prop_normalize.rs` pins the exact set.
///
/// This key decides whether two providers' listings are the same work, so the examples below are
/// the contract: each is a pair a real catalogue produces, and each would be two series without
/// the rule it shows.
///
/// ```
/// use tankovault_domain::normalize_title;
///
/// // Case, punctuation and repeated spacing are noise.
/// assert_eq!(normalize_title("Solo Leveling"), "solo leveling");
/// assert_eq!(normalize_title("Re:Zero  -  Starting Life"), "re zero starting life");
///
/// // Apostrophes are elided, not separated, in every spelling a provider uses, so a
/// // possessive or a contraction matches the same title typed without one.
/// assert_eq!(normalize_title("Sorry but I’m not Yuri"), "sorry but im not yuri");
/// assert_eq!(normalize_title("Sorry But Im Not Yuri"),  "sorry but im not yuri");
/// assert_eq!(normalize_title("The Witch's Tears"), normalize_title("The Witchs Tears"));
///
/// // Latin diacritics fold, so an accented release matches its ASCII listing, whether the
/// // accent is a precomposed character or a base letter plus a combining mark.
/// assert_eq!(normalize_title("Ōoku"), "ooku");
/// assert_eq!(normalize_title("Be\u{0301}rserk"), "berserk");
///
/// // Full-width forms are the same letters typed on a Japanese keyboard.
/// assert_eq!(normalize_title("ＳＰＹ×ＦＡＭＩＬＹ"), "spy family");
///
/// // An ampersand is a word, and providers disagree about which spelling to use.
/// assert_eq!(normalize_title("Ao & Haru"), "ao and haru");
///
/// // Medium words are noise too: providers append them inconsistently, and a work does not
/// // stop being the same work because one site calls it a manhwa.
/// assert_eq!(normalize_title("Solo Leveling Manhwa"), "solo leveling");
/// assert_eq!(normalize_title("Berserk (Official Scan)"), "berserk");
///
/// // A title made entirely of noise words keeps them, since an empty key would collide with
/// // every other empty key.
/// assert_eq!(normalize_title("Manga"), "manga");
///
/// // Input with nothing left after folding yields an empty key: whitespace, and a title made
/// // only of elided characters.
/// assert_eq!(normalize_title("   "), "");
/// assert_eq!(normalize_title("\u{0363}"), "");
/// ```
#[must_use]
pub fn normalize_title(title: &str) -> String {
    // Lowercasing can expand a character (`İ` becomes `i` plus U+0307), so each resulting char
    // is folded in the same pass.
    let mut folded = String::with_capacity(title.len());
    for c in title.chars().flat_map(char::to_lowercase) {
        fold_into(widen(c), &mut folded);
    }

    let mut tokens: Vec<&str> = folded
        .split_whitespace()
        .filter(|tok| !NOISE_WORDS.contains(tok))
        .collect();

    // If filtering removed everything (e.g. title was literally "Manga"), fall back to
    // the un-filtered tokens so we never produce an empty key from a non-empty title.
    if tokens.is_empty() {
        tokens = folded.split_whitespace().collect();
    }

    tokens.join(" ")
}

/// Folds a person or studio name like [`normalize_title`], but keeps every word.
///
/// The title noise list (`manga`, `comic`, `raw`, ...) are real name parts in a credit: dropping
/// them made `Manga Studio` and `Studio` the same author.
///
/// ```
/// use tankovault_domain::normalize_name;
///
/// assert_eq!(normalize_name("Manga Studio"), "manga studio");
/// assert_eq!(normalize_name("Oda, Eiichirō"), "oda eiichiro");
/// ```
#[must_use]
pub fn normalize_name(name: &str) -> String {
    let mut folded = String::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        fold_into(widen(c), &mut folded);
    }
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Returns the whitespace-insensitive form of an already-[`normalize_title`]d key.
///
/// A missing space between two inline elements is the most common way one provider's listing
/// differs from another's for the same work (`Spy X Family` and `Spyxfamily`), and trigram and
/// token-set matching both miss it. Derived from the normalized key, not the raw title, so it
/// inherits case and diacritic folding and adds one rule of its own.
///
/// ```
/// use tankovault_domain::{compact_key, normalize_title};
///
/// assert_eq!(
///     compact_key(&normalize_title("Spy X Family")),
///     compact_key(&normalize_title("Spyxfamily")),
/// );
/// assert_eq!(compact_key("hana kimi"), "hanakimi");
/// assert_eq!(compact_key(""), "");
/// ```
#[must_use]
pub fn compact_key(normalized: &str) -> String {
    normalized.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Normalized alternative titles that name no work, compared on their compact key.
///
/// Every entry was a production alias key that joined unrelated series: placeholders scraped from
/// an empty metadata cell (`unknown`, `none`, `no alternative titles`, `updating`), words a site
/// template prints beside the title (`status`, `sorry`, `please`, `delete`, `encode`, `right`),
/// medium and genre labels, and language names.
const PLACEHOLDER_ALIASES: &[&str] = &[
    "unknown",
    "status",
    "none",
    "untitled",
    "noalternativetitles",
    "noalternativetitle",
    "alternativetitles",
    "updating",
    "tba",
    "tbd",
    "null",
    "na",
    "i",
    "sorry",
    "please",
    "delete",
    "season2",
    "manhwa",
    "manga",
    "fantasy",
    "encode",
    "right",
];

/// Language names a provider prints in its alternative-title cell, compact, in every script seen
/// in production (`한국어韓國語` on 139 series, `日本語にほんごにっぽんご` on 17). A title that is
/// nothing but these is a label, not a title.
const LANGUAGE_LABELS: &[&str] = &[
    "nihongo",
    "nihonggo",
    "english",
    "japanese",
    "korean",
    "chinese",
    "vietnamese",
    "hangugeo",
    "zhongwen",
    "한국어",
    "한국말",
    "조선말",
    "조선어",
    "韓國語",
    "韓国語",
    "朝鮮語",
    "日本語",
    "にほんご",
    "にっぽんご",
    "ニホンゴ",
    "中文",
    "汉语",
    "漢語",
    "华语",
    "華語",
    "普通话",
    "普通話",
    "简体中文",
    "繁體中文",
    "繁体中文",
];

/// Compact length past which an alias is several titles joined into one string, not a title.
const MAX_ALIAS_COMPACT_CHARS: usize = 160;

/// Returns whether an already-[`normalize_title`]d alternative title is junk, not a title.
///
/// Empty, one of the scraped placeholders and template words that joined unrelated series in
/// production, a language label, or several titles concatenated into one cell (too long, or
/// whole Latin words beside native script). Such a title is never stored, and the key rebuild
/// purges the rows already stored.
///
/// ```
/// use tankovault_domain::normalize::alias_is_placeholder;
///
/// assert!(alias_is_placeholder("unknown"));
/// assert!(alias_is_placeholder("no alternative titles"));
/// assert!(alias_is_placeholder("noalternativetitles"));
/// assert!(alias_is_placeholder("updating"));
/// assert!(alias_is_placeholder("한국어韓國語"));
/// assert!(alias_is_placeholder("日本語にほんごにっぽんご"));
/// assert!(alias_is_placeholder("an awkward relationship 불편한관계"));
/// assert!(alias_is_placeholder(""));
/// assert!(!alias_is_placeholder("kureimoa"));
/// assert!(!alias_is_placeholder("sss급으로는 부족했다"));
/// assert!(!alias_is_placeholder("進撃の巨人"));
/// assert!(!alias_is_placeholder("機動戦士ガンダム the origin"));
/// ```
#[must_use]
pub fn alias_is_placeholder(normalized: &str) -> bool {
    let compact = compact_key(normalized);
    compact.is_empty()
        || PLACEHOLDER_ALIASES.contains(&compact.as_str())
        || is_language_label(&compact)
        || compact.chars().count() > MAX_ALIAS_COMPACT_CHARS
        || is_concatenated_across_scripts(normalized)
}

/// Returns whether `compact` is made only of language names.
fn is_language_label(compact: &str) -> bool {
    let mut rest = compact;
    'strip: while !rest.is_empty() {
        for label in LANGUAGE_LABELS {
            if let Some(tail) = rest.strip_prefix(label) {
                rest = tail;
                continue 'strip;
            }
        }
        return false;
    }
    true
}

/// Returns whether a title holds three or more whole Latin words beside native-script text: one
/// provider cell holding an english title and a native one, joined (`an awkward relationship
/// 불편한관계`). A Latin rank letter or short tag inside a native title (`SSS급`), or a short
/// Latin subtitle (`機動戦士ガンダム the origin`), is not that: one real title spans both scripts.
fn is_concatenated_across_scripts(normalized: &str) -> bool {
    let mut latin_words = 0_usize;
    let mut latin_letters = 0_usize;
    let mut native_letters = 0_usize;
    for word in normalized.split_whitespace() {
        let latin = word.chars().filter(|&c| is_latin_letter(c)).count();
        let native = word
            .chars()
            .filter(|&c| c.is_alphabetic() && !is_latin_letter(c))
            .count();
        if latin >= 2 && native == 0 {
            latin_words += 1;
        }
        latin_letters += latin;
        native_letters += native;
    }
    latin_words >= 3 && latin_letters >= 6 && native_letters >= 2
}

/// Returns whether `c` is a letter of the Latin script, accented ones (`ș`, `é`, `ạ`) included.
fn is_latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic()
        || (c.is_alphabetic()
            && matches!(u32::from(c), 0x00C0..=0x024F | 0x1E00..=0x1EFF | 0x2C60..=0x2C7F))
}

/// Shortest compact Latin-script key an alias may have and still identify a work.
const MIN_ALIAS_CHARS: usize = 8;

/// Shortest compact key a *single-word* Latin-script alias may have: one word is a franchise
/// (`kaiji`, `overlord`, `boruto`) far more often than it is a whole title.
const MIN_SINGLE_WORD_ALIAS_CHARS: usize = 10;

/// Shortest compact key an alias in a non-Latin script may have. A CJK or Hangul character
/// carries a syllable or a morpheme, not a letter, so the Latin floors would refuse most native
/// titles (`進撃の巨人` is five characters).
const MIN_NON_LATIN_ALIAS_CHARS: usize = 3;

/// Returns whether an already-[`normalize_title`]d alternative title is specific enough to identify
/// a work.
///
/// An alias that fails this never counts as an identity match. Production merged unrelated series
/// through `unknown` (11 merges into 9 survivors), `status`, `sao` and `x`, and every merge copied
/// the absorbed side's aliases onto the survivor, so one junk key pulled in the next. A short
/// alias that is a real title (`Kureimoa` for *Claymore*) is still stored, for search; see
/// [`alias_is_placeholder`] for what is not.
///
/// ```
/// use tankovault_domain::normalize::alias_is_distinctive;
///
/// assert!(alias_is_distinctive("na honjaman level up"));
/// assert!(alias_is_distinctive("進撃の巨人"));
/// assert!(!alias_is_distinctive("unknown"));
/// assert!(!alias_is_distinctive("no alternative titles"));
/// assert!(!alias_is_distinctive("sao"));
/// assert!(!alias_is_distinctive("overlord"));
/// assert!(!alias_is_distinctive("ab cd ef"));
/// ```
#[must_use]
pub fn alias_is_distinctive(normalized: &str) -> bool {
    if alias_is_placeholder(normalized) {
        return false;
    }
    let compact = compact_key(normalized);
    let chars = compact.chars().count();
    if !compact.is_ascii() {
        return chars >= MIN_NON_LATIN_ALIAS_CHARS;
    }
    let single_word = normalized.split_whitespace().nth(1).is_none();
    chars >= MIN_ALIAS_CHARS && !(single_word && chars < MIN_SINGLE_WORD_ALIAS_CHARS)
}

/// Maps a full-width or ideographic character onto its ASCII equivalent, leaving everything else
/// alone.
///
/// Runs *before* [`fold_into`] so full-width apostrophes and ampersands hit the same rules as
/// their ASCII forms, instead of needing a duplicate arm each.
fn widen(c: char) -> char {
    match c {
        // U+FF01..=U+FF5E are ASCII U+0021..=U+007E shifted by 0xFEE0.
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        // Ideographic space.
        '\u{3000}' => ' ',
        other => other,
    }
}

/// Folds one lowercased character into the key being built.
///
/// Three outcomes, and which one a character gets is the whole of the normalization policy:
/// elided (contributes nothing and does **not** break the word), expanded to one or more ASCII
/// letters, or treated as a word boundary.
#[expect(
    clippy::match_same_arms,
    reason = "the two elided arms have the same *body* and different reasons — apostrophes sit \
              inside a word, combining marks belong to the letter before them — and each \
              carries the comment explaining which duplicate class it exists to prevent. \
              Merging them into one arm would leave one comment describing two rules."
)]
fn fold_into(c: char, out: &mut String) {
    match c {
        // Every apostrophe spelling a provider emits (straight, curly, modifier letter,
        // backtick, acute as apostrophe, prime) is elided, so a possessive or contraction
        // matches the same title spelled without one.
        '\'' | '\u{2018}' | '\u{2019}' | '\u{02BC}' | '\u{02B9}' | '`' | '\u{00B4}'
        | '\u{2032}' => {}
        // Combining marks. Dropping them folds an NFD-encoded title onto its NFC twin;
        // separating on them split `İstanbul` (which lowercases to `i` + U+0307) into two words.
        '\u{0300}'..='\u{036F}'
        | '\u{1AB0}'..='\u{1AFF}'
        | '\u{20D0}'..='\u{20F0}'
        | '\u{FE20}'..='\u{FE2F}' => {}

        // Surrounded by spaces because an ampersand *is* a word: providers write "Ao & Haru"
        // and "Ao and Haru" for the same series, and `x&y` is two words either way.
        '&' => out.push_str(" and "),
        'æ' => out.push_str("ae"),
        'œ' => out.push_str("oe"),
        'ĳ' => out.push_str("ij"),
        // `ß` is `ss`, not `s`: the German spelling reform swaps the two, so folding to a
        // single `s` would leave `Straße` and `Strasse` on different keys.
        'ß' => out.push_str("ss"),
        'þ' => out.push_str("th"),
        // Latin ligatures a PDF-sourced or OCR'd listing carries through.
        '\u{FB00}' => out.push_str("ff"),
        '\u{FB01}' => out.push_str("fi"),
        '\u{FB02}' => out.push_str("fl"),
        '\u{FB03}' => out.push_str("ffi"),
        '\u{FB04}' => out.push_str("ffl"),

        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ȧ' => out.push('a'),
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => out.push('c'),
        'ď' | 'đ' | 'ð' => out.push('d'),
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => out.push('e'),
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => out.push('g'),
        'ĥ' | 'ħ' => out.push('h'),
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => out.push('i'),
        'ĵ' => out.push('j'),
        'ķ' => out.push('k'),
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => out.push('l'),
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŋ' => out.push('n'),
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => out.push('o'),
        'ŕ' | 'ŗ' | 'ř' => out.push('r'),
        'ś' | 'ŝ' | 'ş' | 'š' => out.push('s'),
        'ţ' | 'ť' | 'ŧ' => out.push('t'),
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => out.push('u'),
        'ŵ' => out.push('w'),
        'ý' | 'ÿ' | 'ŷ' => out.push('y'),
        'ź' | 'ż' | 'ž' => out.push('z'),

        // Alphanumeric survives verbatim, which is what keeps CJK and Hangul titles intact;
        // any other character is a word boundary.
        other if other.is_alphanumeric() => out.push(other),
        _ => out.push(' '),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Accented Latin letters counted as a second script, so a Romanian title was refused as an
    /// english-plus-native concatenation and its alias silently dropped.
    #[test]
    fn an_accented_latin_title_is_not_a_cross_script_concatenation() {
        let romanian = normalize_title("Viața și moartea lui Superman");
        assert!(!is_concatenated_across_scripts(&romanian), "{romanian}");
        assert!(is_concatenated_across_scripts(
            "an awkward relationship 불편한관계"
        ));
    }

    /// Two Latin words beside native script counted as two joined titles, so a real title with a
    /// Latin subtitle was never stored as an alias and the key rebuild deleted it.
    #[test]
    fn a_native_title_with_a_short_latin_subtitle_is_one_title() {
        let gundam = normalize_title("機動戦士ガンダム THE ORIGIN");
        assert!(!is_concatenated_across_scripts(&gundam), "{gundam}");
        assert!(!alias_is_placeholder(&gundam), "{gundam}");
    }

    #[test]
    fn lowercases_and_collapses_whitespace() {
        assert_eq!(normalize_title("  Solo   Leveling  "), "solo leveling");
    }

    #[test]
    fn strips_punctuation() {
        assert_eq!(
            normalize_title("Re:Zero - Starting Life!"),
            "re zero starting life"
        );
    }

    #[test]
    fn drops_noise_words() {
        assert_eq!(normalize_title("Tower of God (Webtoon)"), "tower of god");
    }

    #[test]
    fn folds_diacritics() {
        assert_eq!(normalize_title("Bërserk"), "berserk");
    }

    #[test]
    fn noise_only_title_is_not_emptied() {
        assert_eq!(normalize_title("Manga"), "manga");
    }

    #[test]
    fn empty_stays_empty() {
        assert_eq!(normalize_title("   "), "");
    }

    /// A title of nothing but elided characters is empty, even though `char::is_alphanumeric`
    /// is true for combining marks. Keeping such a character would index a key made of a bare
    /// combining mark, and no provider lists a title that is only marks.
    #[test]
    fn a_title_of_only_elided_characters_normalizes_to_an_empty_key() {
        assert_eq!(normalize_title("\u{0363}"), "");
        assert_eq!(normalize_title("\u{02BC}"), "");
        // The same characters attached to a letter fold into it instead of vanishing.
        assert_eq!(normalize_title("a\u{0363}"), "a");
        assert_eq!(normalize_title("i\u{02BC}m"), "im");
    }

    /// An apostrophe joins a word and does not split one. As a separator it would leave
    /// `Sorry but I'm not Yuri` and `Sorry But Im Not Yuri` in the review band instead of
    /// matching them as one series.
    #[test]
    fn apostrophes_join_a_word_rather_than_splitting_it() {
        let expected = "sorry but im not yuri";
        for spelling in [
            "Sorry but I'm not Yuri",
            "Sorry but I\u{2019}m not Yuri",
            "Sorry but I\u{02BC}m not Yuri",
            "Sorry but I`m not Yuri",
            "Sorry But Im Not Yuri",
            // Full-width apostrophe, as a Japanese input method emits it.
            "Sorry but I\u{FF07}m not Yuri",
        ] {
            assert_eq!(normalize_title(spelling), expected, "from {spelling:?}");
        }
        assert_eq!(
            normalize_title("The Witch's Tears Become Poison"),
            normalize_title("The Witchs Tears Become Poison")
        );
    }

    /// Combining marks fold into the letter they sit on. As separators they would split
    /// `İstanbul`, which lowercases to `i` plus U+0307, into two tokens.
    #[test]
    fn combining_marks_are_elided_not_separated() {
        assert_eq!(normalize_title("\u{0130}stanbul"), "istanbul");
        assert_eq!(normalize_title("Be\u{0301}rserk"), "berserk");
        assert_eq!(
            normalize_title("Bérserk"),
            normalize_title("Be\u{0301}rserk")
        );
    }

    /// Full-width forms are the same characters as their ASCII twins, so `ＳＰＹ` and `SPY`
    /// share a key.
    #[test]
    fn full_width_forms_fold_to_ascii() {
        assert_eq!(normalize_title("ＳＰＹ×ＦＡＭＩＬＹ"), "spy family");
        assert_eq!(normalize_title("ＶＯＬ．１２"), "vol 12");
        assert_eq!(normalize_title("Ａ＆Ｂ"), "a and b");
    }

    /// An ampersand is a word, and it is the word "and".
    #[test]
    fn an_ampersand_is_the_word_and() {
        assert_eq!(normalize_title("Ao & Haru"), "ao and haru");
        assert_eq!(normalize_title("Ao and Haru"), normalize_title("Ao & Haru"));
        // No space around it in the source is still two words plus a conjunction.
        assert_eq!(normalize_title("Tom&Jerry"), "tom and jerry");
    }

    /// Multi-letter folds keep both letters: folding `ß` to a single `s` would put `Straße` and
    /// `Strasse` on different keys.
    #[test]
    fn multi_letter_folds_expand_rather_than_truncate() {
        assert_eq!(normalize_title("Straße"), "strasse");
        assert_eq!(normalize_title("Strasse"), normalize_title("Straße"));
        assert_eq!(normalize_title("Æon"), "aeon");
        assert_eq!(normalize_title("\u{FB01}nal"), "final");
    }

    /// CJK and Hangul survive normalization, because the catch-all arm keeps every
    /// alphanumeric character, not only ASCII ones.
    #[test]
    fn cjk_titles_survive() {
        assert_eq!(normalize_title("ワンピース"), "ワンピース");
        assert_eq!(normalize_title("나 혼자만 레벨업"), "나 혼자만 레벨업");
    }

    /// The compact key differs from the normalized key by exactly one rule.
    #[test]
    fn the_compact_key_is_the_normalized_key_without_spaces() {
        assert_eq!(
            compact_key(&normalize_title("Spy X Family")),
            compact_key(&normalize_title("Spyxfamily"))
        );
        assert_eq!(
            compact_key(&normalize_title("Wants to Be Free")),
            compact_key(&normalize_title("Wantsto Be Free"))
        );
        // It inherits every other rule without restating any of them.
        assert_eq!(
            compact_key(&normalize_title("It's Love")),
            compact_key(&normalize_title("Its Love"))
        );
    }
}
