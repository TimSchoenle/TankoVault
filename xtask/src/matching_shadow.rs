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

/// Parses the arguments and prints the matrix or one cell's sample.
///
/// # Errors
/// A malformed argument or a database failure.
pub(crate) async fn run(pool: &tankovault_db::PgPool, args: &[String]) -> anyhow::Result<()> {
    let mut flags = std::collections::HashMap::new();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        anyhow::ensure!(
            matches!(flag.as_str(), "--model" | "--sample" | "--limit"),
            "unknown argument {flag:?}; expected --model, --sample or --limit"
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
    let rows = tankovault_db::repo::matching::export_labels(pool).await?;
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1));
    let mut sink: Box<dyn Write> = match out {
        Some(path) => Box::new(std::fs::File::create(path)?),
        None => Box::new(std::io::stdout().lock()),
    };
    for row in &rows {
        writeln!(sink, "{row}")?;
    }
    eprintln!("{} labelled rows", rows.len());
    Ok(())
}
