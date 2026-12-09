//! Owns the automatic hub split (matching plan v2, section 4 step 4).
//!
//! Hub survivors, most distinct merged title pairs first, are partitioned by
//! `tankovault_matcher::partition` and split without review. The rails replace approval:
//!
//! ```text
//! cargo run -p xtask -- repair-split                         # shadow run: journals proposals only
//! cargo run -p xtask -- repair-split --apply [--limit 50]    # applied run, at most 50 series
//! cargo run -p xtask -- repair-split --audit <run>           # print a 50-split sample to label
//! cargo run -p xtask -- repair-split --record-audit <run> --wrong <k> [--sampled 50]
//! cargo run -p xtask -- repair-split --revert-run <run>
//! ```
//!
//! An applied run refuses to start while an earlier one is unaudited or below 99 % sample
//! precision, and recording an audit below the floor reverts that run at once.

use tankovault_db::repo::matching::{self, PartitionFacts, Reverted, SplitContext};
use tankovault_matcher::partition::{PartitionInput, PartitionSource, partition};
use uuid::Uuid;

/// Most series one run may split.
const MAX_RUN_CAP: i32 = 50;
/// The sample size of the after-the-fact audit.
const AUDIT_SAMPLE: i64 = 50;
/// Distinct merged title pairs that make a survivor a hub worth partitioning.
const DEFAULT_MIN_PAIRS: i64 = 10;

/// Parses the arguments and runs the requested step.
///
/// # Errors
/// A malformed argument, any database failure, or an applied run the audit gate refuses.
pub(crate) async fn run(pool: &tankovault_db::PgPool, args: &[String]) -> anyhow::Result<()> {
    let value = |flag: &str| -> Option<&str> {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
    };
    if let Some(run_id) = value("--audit") {
        return print_audit(pool, run_id.parse()?).await;
    }
    if let Some(run_id) = value("--record-audit") {
        let wrong: i32 = value("--wrong")
            .ok_or_else(|| anyhow::anyhow!("--record-audit needs --wrong <k>"))?
            .parse()?;
        let sampled: i32 = value("--sampled").map_or(Ok(50), str::parse)?;
        return record_audit(pool, run_id.parse()?, sampled, wrong).await;
    }
    if let Some(run_id) = value("--revert-run") {
        return revert_run(pool, run_id.parse()?).await;
    }
    let apply = args.iter().any(|a| a == "--apply");
    let cap: i32 = value("--limit").map_or(Ok(MAX_RUN_CAP), str::parse)?;
    if !(1..=MAX_RUN_CAP).contains(&cap) {
        anyhow::bail!("--limit must be between 1 and {MAX_RUN_CAP}");
    }
    let min_pairs: i64 = value("--min-pairs").map_or(Ok(DEFAULT_MIN_PAIRS), str::parse)?;
    split_hubs(pool, apply, cap, min_pairs).await
}

async fn split_hubs(
    pool: &tankovault_db::PgPool,
    apply: bool,
    cap: i32,
    min_pairs: i64,
) -> anyhow::Result<()> {
    let run = matching::start_repair_run(pool, !apply, cap, None).await?;
    // Most hubs turn out to be one work under many spellings, so far more are read than split.
    let candidates = matching::split_candidates(pool, min_pairs, i64::from(cap) * 8).await?;
    let mut split = 0;
    for series in candidates {
        if split >= cap {
            break;
        }
        let Some(facts) = matching::partition_facts(pool, series).await? else {
            println!("skip {series}: more sources than the partitioner reads");
            continue;
        };
        let leaving = leaving_groups(&facts);
        if leaving.is_empty() {
            continue;
        }
        let outcome = matching::split_series(
            pool,
            series,
            &leaving,
            SplitContext {
                run_id: Some(run),
                actor: None,
                reason: "repair_hub_split",
                shadow: !apply,
            },
        )
        .await?;
        split += 1;
        println!(
            "{} {series}: {} part(s) leave, decision {}",
            if apply { "split" } else { "would split" },
            leaving.len(),
            outcome.decision_id
        );
    }
    matching::finish_repair_run(pool, run, split).await?;
    println!(
        "\nrun {run}: {split} series {}. Audit with `repair-split --audit {run}`.",
        if apply { "split" } else { "proposed (shadow)" }
    );
    Ok(())
}

/// The source-id groups the partitioner says should leave `facts`' series.
fn leaving_groups(facts: &PartitionFacts) -> Vec<Vec<Uuid>> {
    let index = |id: Uuid| facts.sources.iter().position(|(s, ..)| *s == id);
    let input = PartitionInput {
        sources: facts
            .sources
            .iter()
            .map(|(_, title, chapters)| PartitionSource {
                title,
                chapters: *chapters,
            })
            .collect(),
        anchors: facts.anchors.iter().map(String::as_str).collect(),
        timing: facts
            .timing
            .iter()
            .filter_map(|&(a, b, gap)| Some((index(a)?, index(b)?, gap)))
            .collect(),
    };
    partition(&input)
        .leaves
        .into_iter()
        .map(|group| group.into_iter().map(|i| facts.sources[i].0).collect())
        .collect()
}

async fn print_audit(pool: &tankovault_db::PgPool, run: Uuid) -> anyhow::Result<()> {
    let sample = matching::audit_sample(pool, run, AUDIT_SAMPLE).await?;
    println!(
        "{} split(s) sampled from run {run}. Count the wrong ones, then:\n  \
         repair-split --record-audit {run} --sampled {} --wrong <k>\n",
        sample.len(),
        sample.len()
    );
    for (decision, evidence) in sample {
        let parent = evidence["parent"].as_str().unwrap_or_default();
        println!("decision {decision}, series {parent}");
        for (k, part) in evidence["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let ids: Vec<Uuid> = part["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str()?.parse().ok())
                .collect();
            let titles: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT provider_title FROM series_sources WHERE id = ANY($1)",
            )
            .bind(&ids)
            .fetch_all(pool)
            .await?;
            println!("  part {k}: {}", titles.join(" | "));
        }
        let stays: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT provider_title FROM series_sources WHERE series_id = $1::uuid",
        )
        .bind(parent)
        .fetch_all(pool)
        .await?;
        println!("  stays:  {}", stays.join(" | "));
    }
    Ok(())
}

async fn record_audit(
    pool: &tankovault_db::PgPool,
    run: Uuid,
    sampled: i32,
    wrong: i32,
) -> anyhow::Result<()> {
    if matching::record_repair_audit(pool, run, sampled, wrong, None).await? {
        println!("run {run} cleared the precision floor; the next applied run may start");
        return Ok(());
    }
    println!(
        "run {run} audited below {:.0} % precision; reverting it",
        matching::AUDIT_PRECISION_FLOOR * 100.0
    );
    revert_run(pool, run).await
}

async fn revert_run(pool: &tankovault_db::PgPool, run: Uuid) -> anyhow::Result<()> {
    let decisions = matching::run_split_decisions(pool, run).await?;
    let mut refused = 0;
    for decision in &decisions {
        match matching::revert_merge_decision(pool, *decision, None, "repair run reverted").await {
            Ok(Reverted::Split(split)) => println!(
                "reverted {decision}: {} source(s) back on {}",
                split.sources_returned, split.parent
            ),
            Ok(Reverted::Merge(..)) => anyhow::bail!("{decision} is a merge, not a split"),
            Err(tankovault_db::DbError::Conflict(why)) => {
                refused += 1;
                println!("refused {decision}: {why}");
            }
            Err(e) => return Err(e.into()),
        }
    }
    matching::mark_repair_run_reverted(pool, run).await?;
    println!(
        "run {run}: {} reverted, {refused} refused",
        decisions.len() - refused
    );
    Ok(())
}
