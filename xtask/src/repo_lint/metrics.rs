//! Owns the metrics catalogue rule: every emitted series has a row, and every row is emitted.

use std::path::Path;

use super::Finding;
use super::text::{is_comment, rust_sources, walk};

/// The macros that create a series, matched with or without a path so an imported `counter!`
/// counts too. `describe_*` is deliberately absent: it does not create one, and matching it
/// would make the catalogue's own describes look like call sites.
const RECORDING_MACROS: [&str; 3] = ["counter!(", "gauge!(", "histogram!("];

/// Where `needle` occurs in `src` as a whole macro name: not the tail of a longer identifier
/// such as `describe_counter!(` or `my_gauge!(`, and not on a comment line.
fn macro_calls<'a>(src: &'a str, needle: &'a str) -> impl Iterator<Item = usize> + 'a {
    src.match_indices(needle).filter_map(move |(at, _)| {
        let joined = src[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let open = at + needle.len();
        let line_start = src[..at].rfind('\n').map_or(0, |i| i + 1);
        // The prose documenting a metric must not read as an emission or a description of it.
        (!joined && !is_comment(&src[line_start..open])).then_some(open)
    })
}

/// Path to the catalogue, which is the rule's reference set.
const CATALOGUE_SRC: &str = "crates/service/src/metrics.rs";

/// Every metric emitted anywhere in the workspace must have a row in
/// `tankovault_service::metrics::CATALOGUE`, and every row must be emitted.
///
/// Nothing else can catch this. A metric name is a string: a typo compiles, a new counter with
/// no row compiles and exposes a series with no `# HELP`, `# TYPE` or unit, and a row for a
/// metric nobody emits compiles and reads as coverage that does not exist, which is the exact
/// defect `docs/OBSERVABILITY.md` carried by hand until this rule replaced the hand-checking.
///
/// `crates/fetch` and `crates/solver` sit below `tankovault-service` and cannot import the
/// name constants, so their names are literals; this is what holds them to the list.
///
/// `crates/dsr` is skipped: the engine must not name host types (see `boundary.rs`), so it
/// describes its own series in its `metrics::describe` functions, which the host calls when it
/// wires the engine in. A host row for them would be the engine's names living in the host.
pub(super) fn every_metric_is_described(root: &Path) -> anyhow::Result<Vec<Finding>> {
    let source = std::fs::read_to_string(root.join(CATALOGUE_SRC))?;
    let constants = metric_constants(&source);
    let described = catalogue_names(&source, &constants);

    let mut findings = Vec::new();
    let mut emitted: std::collections::HashSet<String> = std::collections::HashSet::new();
    let engine = root.join("crates").join("dsr");

    for file in rust_sources(root, &["crates", "services"]) {
        if file.starts_with(&engine) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&file) else {
            continue;
        };
        for (line, name) in recorded_metrics(&src, &constants) {
            match name {
                Some(name) if described.contains(&name) => {
                    emitted.insert(name);
                }
                Some(name) => findings.push(Finding {
                    rule: "metrics-catalogue",
                    file: file.clone(),
                    line,
                    detail: format!(
                        "`{name}` is recorded here but has no row in CATALOGUE ({CATALOGUE_SRC}), \
                         so it is exposed with no HELP, TYPE or unit — and, if it is a histogram, \
                         with the exporter's summary quantiles instead of buckets"
                    ),
                }),
                None => findings.push(Finding {
                    rule: "metrics-catalogue",
                    file: file.clone(),
                    line,
                    detail: "the metric name here is not a literal or a `names::*` constant, so \
                             it cannot be held to the catalogue. Name it with a constant"
                        .to_owned(),
                }),
            }
        }
    }

    for name in &described {
        if !emitted.contains(name) {
            findings.push(Finding {
                rule: "metrics-catalogue",
                file: root.join(CATALOGUE_SRC),
                line: 0,
                detail: format!(
                    "`{name}` has a CATALOGUE row but nothing records it. A documented metric \
                     nobody emits reads as coverage that does not exist — drop the row, or wire \
                     the call site it promises"
                ),
            });
        }
    }
    findings.sort_by(|a, b| (&a.file, a.line, &a.detail).cmp(&(&b.file, b.line, &b.detail)));
    Ok(findings)
}

/// The engine's own metric names and their descriptions. `dsr-archive` has its own, because the API
/// opens volumes without linking the runtime.
const ENGINE_METRICS_SRCS: [&str; 2] = [
    "crates/dsr/runtime/src/metrics.rs",
    "crates/dsr/archive/src/metrics.rs",
];

/// The catalogue rule, applied inside `crates/dsr` against the engine's own reference set: every
/// series the engine records must be described in one of [`ENGINE_METRICS_SRCS`], and every
/// description must be recorded.
///
/// The engine is skipped by [`every_metric_is_described`] because it cannot name the host's
/// catalogue; without this rule its series would have no check at all.
pub(super) fn engine_metrics_are_described(root: &Path) -> anyhow::Result<Vec<Finding>> {
    let mut constants = std::collections::HashMap::new();
    let mut described = std::collections::HashMap::new();
    for path in ENGINE_METRICS_SRCS {
        let source = std::fs::read_to_string(root.join(path))?;
        let own = metric_constants(&source);
        let names = described_names(&source, &own);
        anyhow::ensure!(
            !names.is_empty(),
            "{path} describes no metric; the rule would pass vacuously"
        );
        described.extend(names.into_iter().map(|name| (name, path)));
        constants.extend(own);
    }

    let mut findings = Vec::new();
    let mut emitted = std::collections::HashSet::new();
    for file in rust_sources(root, &["crates/dsr"]) {
        let Ok(src) = std::fs::read_to_string(&file) else {
            continue;
        };
        for (line, name) in recorded_metrics(&src, &constants) {
            match name {
                Some(name) if described.contains_key(&name) => {
                    emitted.insert(name);
                }
                other => findings.push(Finding {
                    rule: "dsr-metrics-described",
                    file: file.clone(),
                    line,
                    detail: format!(
                        "{} is recorded here but the engine does not describe it; name it with a \
                         constant from {} and describe it there",
                        other.map_or_else(|| "a metric".to_owned(), |n| format!("`{n}`")),
                        ENGINE_METRICS_SRCS.join(" or ")
                    ),
                }),
            }
        }
    }
    for (name, path) in described
        .iter()
        .filter(|(name, _)| !emitted.contains(*name))
    {
        findings.push(Finding {
            rule: "dsr-metrics-described",
            file: root.join(path),
            line: 0,
            detail: format!("`{name}` is described but the engine never records it"),
        });
    }
    findings.sort_by(|a, b| (&a.file, a.line, &a.detail).cmp(&(&b.file, b.line, &b.detail)));
    Ok(findings)
}

/// Names passed to `describe_counter!`, `describe_gauge!` or `describe_histogram!`.
fn described_names(
    source: &str,
    constants: &std::collections::HashMap<String, String>,
) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for macro_call in [
        "describe_counter!(",
        "describe_gauge!(",
        "describe_histogram!(",
    ] {
        for open in macro_calls(source, macro_call) {
            let arg: String = source[open..]
                .chars()
                .take_while(|c| *c != ',' && *c != ')')
                .collect();
            if let Some(value) = constants.get(arg.trim()) {
                out.insert(value.clone());
            }
        }
    }
    out
}

/// `pub const IDENT: &str = "value";` from the `names` module, as IDENT → value.
fn metric_constants(source: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for line in source.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("pub const ") else {
            continue;
        };
        let Some((ident, value)) = rest.split_once(": &str = ") else {
            continue;
        };
        if let Some(value) = value
            .trim()
            .strip_suffix("\";")
            .and_then(|v| v.strip_prefix('"'))
        {
            out.insert(ident.trim().to_owned(), value.to_owned());
        }
    }
    out
}

/// The metric names the catalogue declares, resolved through [`metric_constants`].
fn catalogue_names(
    source: &str,
    constants: &std::collections::HashMap<String, String>,
) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for line in source.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("name: names::") else {
            continue;
        };
        if let Some(value) = constants.get(rest.trim_end_matches(',')) {
            out.insert(value.clone());
        }
    }
    out
}

/// Every recording macro in `src`, as (1-based line, resolved name).
///
/// `None` for a name that is neither a string literal nor a `…::IDENT` path, which the rule
/// reports instead of silently passing: an unresolvable name is a hole in the check.
fn recorded_metrics(
    src: &str,
    constants: &std::collections::HashMap<String, String>,
) -> Vec<(usize, Option<String>)> {
    let mut out = Vec::new();
    for macro_call in RECORDING_MACROS {
        for open in macro_calls(src, macro_call) {
            let line = src[..open].matches('\n').count() + 1;
            let arg: String = src[open..]
                .chars()
                .take_while(|c| *c != ',' && *c != ')')
                .collect();
            let arg = arg.trim();
            let resolved =
                if let Some(literal) = arg.strip_prefix('"').and_then(|a| a.strip_suffix('"')) {
                    Some(literal.to_owned())
                } else {
                    constants
                        .get(arg.rsplit("::").next().unwrap_or(arg).trim())
                        .cloned()
                };
            out.push((line, resolved));
        }
    }
    out.sort();
    out
}

/// Every long-running service must install the recorder, serve the scrape on its own port and
/// mount the ops probes.
///
/// This was convention, held only by copy-paste: a new service that omits
/// `spawn_metrics_server` compiles, passes every other gate, reports healthy, and is silently
/// unscrapable. `bootstrap` is exempt: it is a one-shot CLI that exits.
pub(super) fn every_service_serves_metrics(root: &Path) -> anyhow::Result<Vec<Finding>> {
    const REQUIRED: [(&str, &str); 3] = [
        (
            "MetricsRegistry::install",
            "no recorder is installed, so every measurement in the process is dropped",
        ),
        (
            "spawn_metrics_server",
            "the scrape is never served on the isolated metrics port, so Prometheus reports \
             the target down while the service looks healthy",
        ),
        (
            "ops_router",
            "`/health` and `/ready` are unmounted, so an orchestrator cannot probe it",
        ),
    ];

    let mut findings = Vec::new();
    for entry in std::fs::read_dir(root.join("services"))? {
        let dir = entry?.path();
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if !dir.is_dir() || name == "bootstrap" || name == "test-support" {
            continue;
        }
        let sources: String = walk(&dir, &["rs"], &["target"])
            .iter()
            .filter_map(|f| std::fs::read_to_string(f).ok())
            .collect();
        for (needle, consequence) in REQUIRED {
            if !sources.contains(needle) {
                findings.push(Finding {
                    rule: "metrics-wiring",
                    file: dir.join("src"),
                    line: 0,
                    detail: format!("`{name}` never calls `{needle}`: {consequence}"),
                });
            }
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constants() -> std::collections::HashMap<String, String> {
        metric_constants("pub const TASKS: &str = \"dsr_tasks_total\";")
    }

    /// Pins the imported-macro hole: only `metrics::counter!(` was matched, so a file that
    /// imported `counter!` recorded a series the rule never saw.
    #[test]
    fn an_imported_recording_macro_is_seen() {
        let src = "use metrics::counter;\nfn f() {\n    counter!(TASKS).increment(1);\n}\n";
        assert_eq!(
            recorded_metrics(src, &constants()),
            vec![(3, Some("dsr_tasks_total".to_owned()))]
        );
    }

    #[test]
    fn describe_and_longer_macro_names_are_not_recordings() {
        let src = "describe_counter!(TASKS, \"x\");\nmy_gauge!(TASKS);\n// counter!(TASKS)\n";
        assert_eq!(recorded_metrics(src, &constants()), Vec::new());
    }

    /// Pins the commented-out describe: a `// describe_counter!(…)` line counted as a
    /// description, so a series whose describe was disabled still passed.
    #[test]
    fn a_commented_out_describe_does_not_count() {
        let src = "// describe_counter!(TASKS, \"x\");\n/// describe_counter!(TASKS, \"x\");\n";
        assert!(described_names(src, &constants()).is_empty());
        let live = "    describe_counter!(TASKS, \"x\");\n";
        assert!(described_names(live, &constants()).contains("dsr_tasks_total"));
    }
}
