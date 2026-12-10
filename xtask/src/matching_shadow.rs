//! Owns the shadow diff report (matching plan v2, WP9): how scorer v2's verdicts differ from
//! v1's on the pairs the sweep judged while `matching.model = shadow`.
//!
//! ```text
//! cargo run -p xtask -- matching-shadow-diff                    # the v1-by-v2 verdict matrix
//! cargo run -p xtask -- matching-shadow-diff --sample auto,review [--limit 50]
//! ```
//!
//! The matrix only counts pairs where the two scorers disagree; agreement is not recorded.
//! `matching-labels [--out <jsonl>]` exports the operator labels the review queue records.

use std::io::Write;

use tankovault_db::repo::matching::{shadow_diff, shadow_sample};
use tankovault_matcher::v2::MODEL_VERSION;

/// Default rows printed by `--sample`.
const DEFAULT_SAMPLE: i64 = 50;

/// Flags `matching-shadow-diff` takes.
const SHADOW_FLAGS: &[&str] = &["--model", "--sample", "--limit"];

/// Reads each of `allowed` at most once, each with a value; anything else is an error.
fn parse_flags<'a>(
    args: &'a [String],
    allowed: &[&str],
) -> anyhow::Result<std::collections::HashMap<&'a str, &'a str>> {
    let mut flags = std::collections::HashMap::new();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        anyhow::ensure!(
            allowed.contains(&flag.as_str()),
            "unknown argument {flag:?}; expected one of {}",
            allowed.join(", ")
        );
        let value = rest
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or_else(|| anyhow::anyhow!("{flag} needs a value"))?;
        anyhow::ensure!(
            flags.insert(flag.as_str(), value.as_str()).is_none(),
            "{flag} given twice"
        );
    }
    Ok(flags)
}

/// Parses the arguments and prints the matrix or one cell's sample.
///
/// # Errors
/// A malformed argument or a database failure.
pub(crate) async fn run(pool: &tankovault_db::PgPool, args: &[String]) -> anyhow::Result<()> {
    let flags = parse_flags(args, SHADOW_FLAGS)?;
    let value = |flag: &str| flags.get(flag).copied();
    let version = value("--model").unwrap_or(MODEL_VERSION);
    if let Some(cell) = value("--sample") {
        let (v1, v2) = cell
            .split_once(',')
            .ok_or_else(|| anyhow::anyhow!("--sample takes <v1 verdict>,<v2 verdict>"))?;
        let limit: i64 = value("--limit").map_or(Ok(DEFAULT_SAMPLE), str::parse)?;
        for s in shadow_sample(pool, version, (v1, v2), limit).await? {
            println!(
                "{} {} | {} | {} | v1 {} | v2 {} {:.1} | {}",
                s.pair.0,
                s.pair.1,
                s.titles.0.as_deref().unwrap_or("(gone)"),
                s.titles.1.as_deref().unwrap_or("(gone)"),
                s.v1_reason,
                s.v2.0,
                s.v2.1,
                s.comparison,
            );
        }
        return Ok(());
    }
    println!("model {version}: pairs where v1 and v2 disagree");
    println!("{:<10} {:<10} {:>8}", "v1", "v2", "pairs");
    for cell in shadow_diff(pool, version).await? {
        println!("{:<10} {:<10} {:>8}", cell.v1, cell.v2, cell.pairs);
    }
    Ok(())
}

/// Writes every operator label as one labelled replay row per line, to `--out` or stdout.
///
/// The output is what `matching-eval --input` and the eval fixtures read, so queue decisions
/// grow the labelled set without hand-written rows.
///
/// # Errors
/// A database failure or an unwritable `--out`.
pub(crate) async fn export_labels(
    pool: &tankovault_db::PgPool,
    args: &[String],
) -> anyhow::Result<()> {
    let flags = parse_flags(args, &["--out"])?;
    let rows = tankovault_db::repo::matching::export_labels(pool).await?;
    let mut sink: Box<dyn Write> = match flags.get("--out") {
        Some(path) => Box::new(std::fs::File::create(path)?),
        None => Box::new(std::io::stdout().lock()),
    };
    for row in &rows {
        writeln!(sink, "{row}")?;
    }
    eprintln!("{} labelled rows", rows.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> anyhow::Result<Vec<(String, String)>> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let mut flags: Vec<_> = parse_flags(&args, SHADOW_FLAGS)?
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        flags.sort();
        Ok(flags)
    }

    /// `--sample` with no value printed the matrix and exited 0, and a bare `--model` silently
    /// used the default model, instead of reporting the missing value.
    #[test]
    fn a_flag_without_its_value_is_an_error() {
        assert!(parse(&["--sample"]).is_err());
        assert!(parse(&["--model", "--sample", "auto,review"]).is_err());
        assert!(parse(&["--limit", "5", "--limit", "6"]).is_err());
        assert!(parse(&["--verbose"]).is_err());
        assert_eq!(
            parse(&[]).expect("no flags"),
            Vec::<(String, String)>::new()
        );
        assert_eq!(
            parse(&["--sample", "auto,review", "--limit", "5"]).expect("flags"),
            [
                ("--limit".to_owned(), "5".to_owned()),
                ("--sample".to_owned(), "auto,review".to_owned())
            ]
        );
    }

    /// `matching-labels --out` with no path wrote to stdout and exited 0, and unknown or repeated
    /// arguments were ignored. Review of PR 852.
    #[test]
    fn matching_labels_rejects_a_bare_or_unknown_flag() {
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(parse_flags(&args(&["--out"]), &["--out"]).is_err());
        assert!(parse_flags(&args(&["--out", "a", "--out", "b"]), &["--out"]).is_err());
        assert!(parse_flags(&args(&["--limit", "5"]), &["--out"]).is_err());
        let ok = args(&["--out", "labels.jsonl"]);
        assert_eq!(
            parse_flags(&ok, &["--out"]).expect("flags").get("--out"),
            Some(&"labels.jsonl")
        );
    }
}
