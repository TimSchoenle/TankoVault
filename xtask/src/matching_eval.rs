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
    let metrics = score(std::io::BufReader::new(file))?;
    print!("{}", render(&metrics));
    Ok(())
}

/// Replays every labelled row of `lines` into weighted metrics.
fn score(lines: impl std::io::BufRead) -> anyhow::Result<Metrics> {
    let mut metrics = Metrics::default();
    for (index, line) in lines.lines().enumerate() {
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
    Ok(metrics)
}

fn render(metrics: &Metrics) -> String {
    let mut out = String::from(
        "| stratum | weighted pairs | auto precision | recall | review rate |\n|---|---|---|---|---|\n",
    );
    let mut line = |name: &str, c: tankovault_matcher::replay::Confusion| {
        let _ = writeln!(
            out,
            "| {name} | {:.2} | {:.3} | {:.3} | {:.3} |",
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

    const FIXTURE: &str = include_str!("../../crates/matcher/tests/fixtures/labelled.jsonl");

    fn weighted(weight: Option<serde_json::Value>) -> String {
        let mut row: serde_json::Value =
            serde_json::from_str(FIXTURE.lines().next().expect("a fixture row")).expect("json");
        match weight {
            Some(w) => row["weight"] = w,
            None => {
                row.as_object_mut().expect("object").remove("weight");
            }
        }
        row.to_string()
    }

    /// A negative weight was only refused by a check nothing tested; without it the row would
    /// subtract from the totals and make precision look better than it is.
    #[test]
    fn a_negative_weight_is_refused_before_it_is_counted() {
        let err = score(weighted(Some((-1.0).into())).as_bytes()).unwrap_err();
        assert!(err.to_string().contains("line 1"), "{err:#}");
        for ok in [Some(0.0.into()), Some(2.5.into()), None] {
            score(weighted(ok).as_bytes()).expect("an accepted weight");
        }
    }

    /// A row weighted 0.25 printed as `0` pairs: the column is a weighted sum, not a count.
    #[test]
    fn the_report_keeps_fractional_weights() {
        let metrics = score(weighted(Some(0.25.into())).as_bytes()).expect("score");
        assert!(
            render(&metrics).contains("| 0.25 |"),
            "{}",
            render(&metrics)
        );
    }
}
