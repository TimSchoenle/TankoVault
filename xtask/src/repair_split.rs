//! Owns the automatic hub split (matching plan v2, section 4 step 4).
//!
//! Hub survivors, most distinct merged title pairs first, are partitioned by
//! `tankovault_matcher::partition` and split without review. The rails replace approval:
//!
//! ```text
//! cargo run -p xtask -- repair-split                         # shadow run: journals proposals only
//! cargo run -p xtask -- repair-split --apply [--limit 50]    # applied run, at most 50 series
//! cargo run -p xtask -- repair-split --kind language          # also: uncensored, gallery
//! cargo run -p xtask -- repair-split --audit <run>           # print a 50-split sample to label
//! cargo run -p xtask -- repair-split --record-audit <run> --sampled <n> --wrong <k>
//! cargo run -p xtask -- repair-split --revert-run <run>
//! ```
//!
//! `--kind` picks a deterministic repair instead of the hub partitioner: sources in two known
//! languages split by language, uncensored listings leave their plain series, and generated-title
//! galleries of one provider leave one per series.
//!
//! An applied run refuses to start while an earlier one is unaudited or below 99 % sample
//! precision, and recording an audit below the floor reverts that run at once.

use tankovault_db::repo::matching::{
    self, KeyedSource, PartitionFacts, Reverted, SplitContext, SplitKind,
};
use tankovault_domain::SeriesId;
use tankovault_matcher::partition::{PartitionInput, PartitionSource, partition, partition_by_key};
use uuid::Uuid;

/// Most series one run may split.
const MAX_RUN_CAP: i32 = 50;
/// Distinct merged title pairs that make a survivor a hub worth partitioning.
const DEFAULT_MIN_PAIRS: i64 = 10;

/// Flags that take a value; `--apply` is the one bare flag.
const VALUE_FLAGS: [&str; 8] = [
    "--audit",
    "--record-audit",
    "--revert-run",
    "--wrong",
    "--sampled",
    "--limit",
    "--min-pairs",
    "--kind",
];

/// Parses the arguments and runs the requested step.
///
/// # Errors
/// A malformed, unknown or missing argument, two operations at once, any database failure, or an
/// applied run the audit gate refuses.
pub(crate) async fn run(pool: &tankovault_db::PgPool, args: &[String]) -> anyhow::Result<()> {
    let mut values: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    let mut apply = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let arg = arg.as_str();
        if arg == "--apply" {
            apply = true;
        } else if VALUE_FLAGS.contains(&arg) {
            let value = it
                .next()
                .filter(|v| !v.starts_with("--"))
                .ok_or_else(|| anyhow::anyhow!("{arg} needs a value"))?;
            anyhow::ensure!(
                values.insert(arg, value.as_str()).is_none(),
                "{arg} is given twice"
            );
        } else {
            anyhow::bail!("unknown argument `{arg}`");
        }
    }
    let operations: Vec<&str> = ["--audit", "--record-audit", "--revert-run"]
        .into_iter()
        .filter(|op| values.contains_key(op))
        .collect();
    anyhow::ensure!(
        operations.len() + usize::from(apply) <= 1,
        "choose one of --apply, --audit, --record-audit, --revert-run"
    );
    let only = |allowed: &[&str]| -> anyhow::Result<()> {
        match values.keys().find(|k| !allowed.contains(k)) {
            Some(extra) => anyhow::bail!("{extra} does not apply here"),
            None => Ok(()),
        }
    };
    if let Some(run_id) = values.get("--audit") {
        only(&["--audit"])?;
        return print_audit(pool, run_id.parse()?).await;
    }
    if let Some(run_id) = values.get("--record-audit") {
        only(&["--record-audit", "--wrong", "--sampled"])?;
        let wrong: i32 = values
            .get("--wrong")
            .ok_or_else(|| anyhow::anyhow!("--record-audit needs --wrong <k>"))?
            .parse()?;
        let sampled: i32 = values
            .get("--sampled")
            .ok_or_else(|| anyhow::anyhow!("--record-audit needs --sampled <n>"))?
            .parse()?;
        return record_audit(pool, run_id.parse()?, sampled, wrong).await;
    }
    if let Some(run_id) = values.get("--revert-run") {
        only(&["--revert-run"])?;
        return revert_run(pool, run_id.parse()?).await;
    }
    only(&["--limit", "--min-pairs", "--kind"])?;
    let cap: i32 = values
        .get("--limit")
        .map_or(Ok(MAX_RUN_CAP), |v| v.parse())?;
    if !(1..=MAX_RUN_CAP).contains(&cap) {
        anyhow::bail!("--limit must be between 1 and {MAX_RUN_CAP}");
    }
    let kind = match values.get("--kind").copied() {
        None | Some("hub") => None,
        Some("language") => Some(SplitKind::Language),
        Some("uncensored") => Some(SplitKind::Uncensored),
        Some("gallery") => Some(SplitKind::Gallery),
        Some(other) => anyhow::bail!("unknown --kind {other}: hub, language, uncensored, gallery"),
    };
    let min_pairs: i64 = values
        .get("--min-pairs")
        .map_or(Ok(DEFAULT_MIN_PAIRS), |v| v.parse())?;
    split_hubs(pool, apply, cap, min_pairs, kind).await
}

async fn split_hubs(
    pool: &tankovault_db::PgPool,
    apply: bool,
    cap: i32,
    min_pairs: i64,
    kind: Option<SplitKind>,
) -> anyhow::Result<()> {
    let run = matching::start_repair_run(pool, !apply, cap, None).await?;
    // Most hubs turn out to be one work under many spellings, so far more are read than split.
    let read = i64::from(cap) * 8;
    let reason = match kind {
        None => "repair_hub_split",
        Some(SplitKind::Language) => "repair_language_split",
        Some(SplitKind::Uncensored) => "repair_uncensored_split",
        Some(SplitKind::Gallery) => "repair_gallery_split",
    };
    let split = page_until_cap(
        cap,
        kind.is_none(),
        async |seen: &[SeriesId]| -> anyhow::Result<Vec<SeriesId>> {
            Ok(match kind {
                None => matching::split_candidates(pool, min_pairs, read).await?,
                Some(kind) => matching::split_candidates_by_kind(pool, kind, seen, read).await?,
            })
        },
        async |series: SeriesId| -> anyhow::Result<bool> {
            let leaving = match kind {
                None => matching::partition_facts(pool, series)
                    .await?
                    .map(|facts| leaving_groups(&facts)),
                Some(kind) => matching::keyed_sources(pool, series)
                    .await?
                    .map(|sources| keyed_leaving_groups(kind, &sources)),
            };
            let Some(leaving) = leaving else {
                println!("skip {series}: more sources than the partitioner reads");
                return Ok(false);
            };
            if leaving.is_empty() {
                return Ok(false);
            }
            if !fits_one_split(&leaving) {
                println!(
                    "skip {series}: {} parts, over the {} a split may create",
                    leaving.len(),
                    matching::MAX_SPLIT_PARTS
                );
                return Ok(false);
            }
            let outcome = matching::split_series(
                pool,
                series,
                &leaving,
                SplitContext {
                    run_id: Some(run),
                    actor: None,
                    reason,
                    note: None,
                    shadow: !apply,
                },
            )
            .await?;
            println!(
                "{} {series}: {} part(s) leave, decision {}",
                if apply { "split" } else { "would split" },
                leaving.len(),
                outcome.decision_id
            );
            Ok(true)
        },
    )
    .await?;
    matching::finish_repair_run(pool, run, split).await?;
    println!(
        "\nrun {run}: {split} series {}. Audit with `repair-split --audit {run}`.",
        if apply { "split" } else { "proposed (shadow)" }
    );
    Ok(())
}

/// Feeds candidates to `try_split` until `cap` of them split or `fetch` runs dry; returns how
/// many split.
///
/// `fetch` is handed every candidate already read and must not return them again. A candidate
/// can partition into nothing, so stopping after the first page let a page of those hide
/// repairable series behind them on every run. `single_page` keeps the hub mode's one read.
async fn page_until_cap(
    cap: i32,
    single_page: bool,
    mut fetch: impl AsyncFnMut(&[SeriesId]) -> anyhow::Result<Vec<SeriesId>>,
    mut try_split: impl AsyncFnMut(SeriesId) -> anyhow::Result<bool>,
) -> anyhow::Result<i32> {
    let mut split = 0;
    let mut seen: Vec<SeriesId> = Vec::new();
    while split < cap {
        let page = fetch(&seen).await?;
        if page.is_empty() {
            break;
        }
        seen.extend(page.iter().copied());
        for series in page {
            if split >= cap {
                break;
            }
            if try_split(series).await? {
                split += 1;
            }
        }
        if single_page {
            break;
        }
    }
    Ok(split)
}

/// Whether `split_series` takes `leaving` in one split; it refuses more parts, and that error
/// would end the run before `finish_repair_run`.
fn fits_one_split(leaving: &[Vec<Uuid>]) -> bool {
    leaving.len() <= matching::MAX_SPLIT_PARTS
}

/// The source-id groups a deterministic repair moves off one series.
fn keyed_leaving_groups(kind: SplitKind, sources: &[KeyedSource]) -> Vec<Vec<Uuid>> {
    let galleries_of = |provider: Uuid| {
        sources
            .iter()
            .filter(|s| s.provider_id == provider && !s.title_identity)
            .count()
    };
    let keys: Vec<Option<String>> = sources
        .iter()
        .map(|s| match kind {
            SplitKind::Language => s.language.clone(),
            SplitKind::Uncensored => Some(
                if s.title.split_whitespace().any(|w| w == "uncensored") {
                    "uncensored"
                } else {
                    "plain"
                }
                .to_owned(),
            ),
            // A gallery is only told apart from its siblings by its path: one per series.
            SplitKind::Gallery if !s.title_identity && galleries_of(s.provider_id) > 1 => {
                Some(s.id.to_string())
            }
            SplitKind::Gallery => Some("authored".to_owned()),
        })
        .collect();
    let stay = match kind {
        SplitKind::Language => None,
        SplitKind::Uncensored => Some("plain"),
        SplitKind::Gallery => Some("authored"),
    };
    let keys: Vec<Option<&str>> = keys.iter().map(Option::as_deref).collect();
    let chapters: Vec<i64> = sources.iter().map(|s| s.chapters).collect();
    partition_by_key(&keys, &chapters, stay)
        .leaves
        .into_iter()
        .map(|group| group.into_iter().map(|i| sources[i].id).collect())
        .collect()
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
    let sample = matching::audit_sample(pool, run, matching::AUDIT_SAMPLE).await?;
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
    let marked = matching::mark_repair_run_reverted(pool, run).await?;
    println!(
        "run {run}: {} reverted, {refused} refused",
        decisions.len() - refused
    );
    // Refusals leave the run open, which keeps the gate closed; scripts still need the failure.
    anyhow::ensure!(
        refused == 0,
        "{refused} split(s) of run {run} could not be reverted; resolve them and rerun --revert-run"
    );
    anyhow::ensure!(
        marked,
        "run {run} still holds unreverted splits (one may have committed during the revert); rerun --revert-run"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A gallery hub over the split-part limit is skipped, and the run goes on.**
    ///
    /// 66 galleries of one provider made 65 leaving groups; `split_series` refused them and the
    /// error ended the run before `finish_repair_run`, which left an applied run blocking the next.
    #[test]
    fn a_partition_over_the_part_limit_is_skipped_without_ending_the_run() {
        let galleries = |n: u128| -> Vec<KeyedSource> {
            (0..n)
                .map(|i| KeyedSource {
                    title_identity: false,
                    ..source(i + 1, 1, "gallery", None)
                })
                .collect()
        };
        let at_limit = keyed_leaving_groups(SplitKind::Gallery, &galleries(65));
        assert_eq!(at_limit.len(), 64);
        assert!(fits_one_split(&at_limit));
        let over = keyed_leaving_groups(SplitKind::Gallery, &galleries(66));
        assert_eq!(over.len(), 65);
        assert!(!fits_one_split(&over));

        // A skip is a `false` from the split step: the loop moves on and returns normally.
        let ids: Vec<SeriesId> = (0..3).map(|_| SeriesId::new()).collect();
        let split = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime")
            .block_on(page_until_cap(
                50,
                false,
                async |seen: &[SeriesId]| {
                    Ok(ids.iter().filter(|s| !seen.contains(s)).copied().collect())
                },
                async |series| Ok(series != ids[0]),
            ))
            .expect("the run finishes");
        assert_eq!(split, 2);
    }

    /// **A page of candidates that partition into nothing must not hide the ones behind it.**
    ///
    /// The keyed repair read one page of `cap * 8` candidates and stopped. When all of them split
    /// into nothing (two English sources beside a zero-chapter French one), a repairable series
    /// sorted after them was never reached, on this run or any later one.
    #[test]
    fn a_page_of_unsplittable_candidates_does_not_hide_the_next() {
        let page = 400;
        let all: Vec<SeriesId> = (0..1000).map(|_| SeriesId::new()).collect();
        let splittable: Vec<SeriesId> = all[page..].iter().step_by(7).copied().collect();
        let run = |cap, single_page| {
            let (all, splittable) = (all.clone(), splittable.clone());
            tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("runtime")
                .block_on(page_until_cap(
                    cap,
                    single_page,
                    async |seen: &[SeriesId]| {
                        Ok(all
                            .iter()
                            .filter(|s| !seen.contains(s))
                            .take(page)
                            .copied()
                            .collect())
                    },
                    async |series| Ok(splittable.contains(&series)),
                ))
                .expect("paging")
        };
        assert_eq!(
            run(50, false),
            50,
            "reads past the unsplittable first page up to the cap"
        );
        assert_eq!(
            run(500, false),
            i32::try_from(splittable.len()).expect("fits")
        );
        assert_eq!(run(50, true), 0, "the hub mode still reads one page");
    }

    fn source(n: u128, provider: u128, title: &str, language: Option<&str>) -> KeyedSource {
        KeyedSource {
            id: Uuid::from_u128(n),
            provider_id: Uuid::from_u128(provider),
            title: title.to_owned(),
            chapters: 10,
            language: language.map(str::to_owned),
            title_identity: true,
        }
    }

    #[test]
    fn the_uncensored_listing_leaves_and_the_plain_one_stays() {
        let sources = [
            source(1, 1, "tower of god", None),
            source(2, 2, "tower of god uncensored", None),
        ];
        let leaving = keyed_leaving_groups(SplitKind::Uncensored, &sources);
        assert_eq!(leaving, vec![vec![Uuid::from_u128(2)]]);
    }

    #[test]
    fn galleries_of_one_provider_leave_one_per_series() {
        let mut sources = [
            source(1, 1, "tower of god", None),
            source(2, 2, "3d images", None),
            source(3, 2, "3d images", None),
            source(4, 3, "3d images", None),
        ];
        for s in &mut sources[1..] {
            s.title_identity = false;
        }
        let leaving = keyed_leaving_groups(SplitKind::Gallery, &sources);
        assert_eq!(
            leaving,
            vec![vec![Uuid::from_u128(2)], vec![Uuid::from_u128(3)]],
            "a lone gallery of another provider is left to the scorer"
        );
    }

    #[test]
    fn unknown_language_stays_with_the_largest_known_one() {
        let mut sources = [
            source(1, 1, "a", Some("en")),
            source(2, 2, "a", Some("fr")),
            source(3, 3, "a", None),
        ];
        sources[0].chapters = 50;
        let leaving = keyed_leaving_groups(SplitKind::Language, &sources);
        assert_eq!(leaving, vec![vec![Uuid::from_u128(2)]]);
    }
}
