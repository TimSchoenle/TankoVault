//! The accuracy gate: the hand-labelled pairs in `fixtures/labelled.jsonl`, replayed and scored
//! against `fixtures/eval_baseline.json`.
//!
//! Gates, all against the committed baseline:
//! - no pair labelled different replays `auto`, except the ones the baseline names as known
//!   failures, and a known failure that stops being `auto` must leave the list (a ratchet);
//! - the auto-band precision lower bound does not fall below the baseline's;
//! - recall does not fall more than 1 point, and the review rate does not rise more than 2.
//!
//! Each row's `case` names the production pair it stands for (rule 8). See `fixtures/README.md`.

use std::collections::BTreeSet;

use serde::Deserialize;
use tankovault_matcher::replay::{Metrics, parse_row, replay};

#[derive(Debug, Deserialize)]
struct Baseline {
    auto_precision_lower_bound: f64,
    recall: f64,
    review_rate: f64,
    known_wrong_auto: Vec<String>,
}

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn metrics() -> Metrics {
    let mut metrics = Metrics::default();
    for (i, line) in fixture("labelled.jsonl").lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let row = parse_row(line).unwrap_or_else(|e| panic!("labelled.jsonl:{}: {e}", i + 1));
        assert!(row.label.is_some(), "labelled.jsonl:{} has no label", i + 1);
        metrics.add(&row, &replay(&row));
    }
    metrics
}

fn baseline() -> Baseline {
    serde_json::from_str(&fixture("eval_baseline.json")).expect("eval_baseline.json")
}

#[test]
fn no_pair_labelled_different_merges_automatically() {
    let metrics = metrics();
    let baseline = baseline();
    let known: BTreeSet<&str> = baseline
        .known_wrong_auto
        .iter()
        .map(String::as_str)
        .collect();
    let actual: BTreeSet<&str> = metrics
        .different_but_auto()
        .iter()
        .map(String::as_str)
        .collect();
    let new: Vec<_> = actual.difference(&known).collect();
    assert!(
        new.is_empty(),
        "labelled different, replayed auto: {new:#?}"
    );
    let fixed: Vec<_> = known.difference(&actual).collect();
    assert!(
        fixed.is_empty(),
        "no longer auto, remove from known_wrong_auto in eval_baseline.json: {fixed:#?}"
    );
}

#[test]
fn precision_recall_and_review_rate_hold_the_baseline() {
    let metrics = metrics();
    let baseline = baseline();
    let overall = metrics.overall();
    for (stratum, c) in metrics.by_stratum() {
        println!(
            "{stratum}: precision {:.3} recall {:.3} review {:.3} (n = {})",
            c.auto_precision(),
            c.recall(),
            c.review_rate(),
            c.total()
        );
    }
    let bound = metrics.auto_precision_lower_bound();
    println!(
        "overall: precision bound {bound:.4} recall {:.4} review {:.4}",
        overall.recall(),
        overall.review_rate()
    );
    assert!(
        bound + 1e-9 >= baseline.auto_precision_lower_bound,
        "auto precision lower bound {bound:.4} < baseline {:.4}",
        baseline.auto_precision_lower_bound
    );
    assert!(
        overall.recall() + 0.01 + 1e-9 >= baseline.recall,
        "recall {:.4} fell more than a point below {:.4}",
        overall.recall(),
        baseline.recall
    );
    assert!(
        overall.review_rate() <= baseline.review_rate + 0.02 + 1e-9,
        "review rate {:.4} rose more than two points above {:.4}",
        overall.review_rate(),
        baseline.review_rate
    );
}

/// Pairs labelled different that v2 still replays `auto`, for a reason the fixture cannot carry.
const V2_KNOWN_WRONG_AUTO: &[&str] = &[
    "saymanhwa galleries under one generated title on two paths are different works (path identity, 2.9)",
];

/// Scorer v2 on the same labelled set: no pair labelled different may replay `auto`. v2 runs in
/// shadow first, so this gate is the floor it has to hold before it can decide anything.
#[test]
fn scorer_v2_merges_no_pair_labelled_different() {
    use tankovault_matcher::replay::replay_v2;

    let mut metrics = Metrics::default();
    for line in fixture("labelled.jsonl")
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        let row = parse_row(line).expect("labelled row");
        metrics.add(&row, &replay_v2(&row));
    }
    let overall = metrics.overall();
    println!(
        "v2: precision bound {:.4} recall {:.4} review {:.4}",
        metrics.auto_precision_lower_bound(),
        overall.recall(),
        overall.review_rate()
    );
    // v2's own list, not v1's: v2 already refuses v1's listing failures, so allowing them here
    // would let a regression back in unnoticed. The one left is a fixture that cannot express its
    // fix (a gallery's path identity lives in the database, not in the exported facts).
    let new: Vec<&String> = metrics
        .different_but_auto()
        .iter()
        .filter(|case| !V2_KNOWN_WRONG_AUTO.contains(&case.as_str()))
        .collect();
    assert!(
        new.is_empty(),
        "v2 labelled different, replayed auto: {new:#?}"
    );
}
