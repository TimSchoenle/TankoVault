//! Owns `matching-eval`, which scores the current matcher against a hand-labelled pair set,
//! offline.
//!
//! The input is the labelled JSONL shape of `crates/matcher/tests/fixtures/labelled.jsonl`: an
//! exported decision row plus `label`, `stratum` and `weight`. The report is a Markdown table of
//! precision, recall and review rate per stratum, the auto-band precision lower bound, and every
//! pair labelled different that the matcher would merge.
//!
//! ```text
//! cargo run -p xtask -- matching-eval --input labelled.jsonl
//! ```

use std::fmt::Write as _;
use std::io::BufRead as _;
use std::path::PathBuf;

use anyhow::Context as _;
use tankovault_matcher::replay::{Metrics, parse_row, replay};

const USAGE: &str = "usage: xtask matching-eval --input <labelled.jsonl>";

/// Reads `--input <path>`.
///
/// # Errors
/// A missing `--input`, a flag without its value, or an unknown argument.
pub(crate) fn parse(args: &[String]) -> anyhow::Result<PathBuf> {
    match args {
        [flag, path] if flag == "--input" => Ok(PathBuf::from(path)),
        _ => anyhow::bail!("{USAGE}"),
    }
}

/// Scores every labelled row of `input` and prints the report.
///
/// # Errors
/// An unreadable input, a line that is not a decision row, or a negative weight (named by line
/// number).
pub(crate) fn run(input: &PathBuf) -> anyhow::Result<()> {
    let file =
        std::fs::File::open(input).with_context(|| format!("opening {}", input.display()))?;
    let mut metrics = Metrics::default();
    for (index, line) in std::io::BufReader::new(file).lines().enumerate() {
        let line = line.with_context(|| format!("reading line {}", index + 1))?;
        if line.trim().is_empty() {
            continue;
        }
        let row = parse_row(&line).with_context(|| format!("line {}", index + 1))?;
        if let Some(weight) = row.weight
            && !(weight.is_finite() && weight >= 0.0)
        {
            anyhow::bail!(
                "line {}: weight {weight} is not a non-negative number",
                index + 1
            );
        }
        metrics.add(&row, &replay(&row));
    }
    print!("{}", render(&metrics));
    Ok(())
}

fn render(metrics: &Metrics) -> String {
    let mut out = String::from(
        "| stratum | pairs | auto precision | recall | review rate |\n|---|---|---|---|---|\n",
    );
    let mut line = |name: &str, c: tankovault_matcher::replay::Confusion| {
        let _ = writeln!(
            out,
            "| {name} | {:.0} | {:.3} | {:.3} | {:.3} |",
            c.total(),
            c.auto_precision(),
            c.recall(),
            c.review_rate()
        );
    };
    for (stratum, confusion) in metrics.by_stratum() {
        line(stratum, confusion);
    }
    line("**overall**", metrics.overall());
    let _ = writeln!(
        out,
        "\nAuto-band precision, Wilson 95 % lower bound: {:.4}",
        metrics.auto_precision_lower_bound()
    );
    let wrong = metrics.different_but_auto();
    if !wrong.is_empty() {
        let _ = writeln!(out, "\nLabelled different, would merge ({}):", wrong.len());
        for case in wrong {
            let _ = writeln!(out, "- {case}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_need_exactly_an_input() {
        let args = |a: &[&str]| parse(&a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            args(&["--input", "a.jsonl"]).unwrap(),
            PathBuf::from("a.jsonl")
        );
        assert!(args(&[]).is_err());
        assert!(args(&["--input"]).is_err());
        assert!(args(&["--out", "a"]).is_err());
    }
}
