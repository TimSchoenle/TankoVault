//! Owns the rules that keep the extractable crate families (`crates/dsr/*`, `crates/tessera/*`)
//! free of host crates, and host SQL out of the session system's tables.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use anyhow::Context as _;

use super::Finding;

/// A family of crates built to leave this repository unchanged.
struct Family {
    /// Directory holding the family, relative to the workspace root.
    dir: &'static str,
    /// The rule name its findings are reported under.
    rule: &'static str,
}

/// Every extractable family, by directory, so a crate added to one is covered without an edit: the
/// data-subject-request engine, and the session system (`tessera-core`, `-pg`, `-tower`, `-axum`).
const FAMILIES: [Family; 2] = [
    Family {
        dir: "crates/dsr",
        rule: "dsr-engine-boundary",
    },
    Family {
        dir: "crates/tessera",
        rule: "tessera-boundary",
    },
];

/// **No crate in an extractable family may reach a host crate, directly or through anything
/// else.**
///
/// Each family is built to move to its own repository unchanged. One host dependency, however
/// convenient (the test harness, the metrics helpers), ties it to this workspace, and nothing
/// else notices: every crate still compiles, and the coupling only surfaces on the day the move
/// fails. Read from Cargo's resolved graph rather than the manifests' text, so a rename, a
/// `workspace = true` entry, a path dependency, a `[target.*]` table or an edge through a third
/// crate cannot hide one. A host crate is any local package outside the family's directory, or any
/// package whose name starts with `tankovault`; dev-dependencies count, since a test-only edge
/// blocks the move just the same. Resolved with every feature on, so an optional dependency that no
/// default build activates is still seen.
pub(super) fn engine_depends_on_no_host_crate(root: &Path) -> anyhow::Result<Vec<Finding>> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--all-features",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .output()
        .context("running `cargo metadata`")?;
    anyhow::ensure!(
        output.status.success(),
        "`cargo metadata` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).context("parsing `cargo metadata` output")?;
    let mut findings = Vec::new();
    for family in &FAMILIES {
        let dir = std::fs::canonicalize(root.join(family.dir))
            .with_context(|| format!("{} does not exist", family.dir))?;
        let violations = offenders(&metadata, &|manifest| {
            std::fs::canonicalize(manifest).is_ok_and(|m| m.starts_with(&dir))
        })?;
        anyhow::ensure!(
            violations.engine_crates > 0,
            "no crate found under {}; the rule would pass vacuously",
            family.dir
        );
        findings.extend(violations.chains.into_iter().map(|(manifest, chain)| Finding {
            rule: family.rule,
            file: manifest
                .strip_prefix(root)
                .map_or_else(|_| manifest.clone(), Path::to_path_buf),
            line: 1,
            detail: format!(
                "{} reaches a host crate: {}; it must not depend on this workspace, so it can                  leave the repository unchanged",
                family.dir,
                chain.join(" -> ")
            ),
        }));
    }
    Ok(findings)
}

/// What [`offenders`] found.
struct Violations {
    engine_crates: usize,
    /// The offending engine crate's manifest, and the dependency chain to the host crate.
    chains: Vec<(PathBuf, Vec<String>)>,
}

/// Walks every engine crate's resolved dependency closure and reports each host crate reached.
fn offenders(
    metadata: &serde_json::Value,
    in_engine: &dyn Fn(&Path) -> bool,
) -> anyhow::Result<Violations> {
    struct Package<'a> {
        name: &'a str,
        manifest: &'a str,
        local: bool,
    }
    let mut packages = BTreeMap::new();
    for p in metadata["packages"]
        .as_array()
        .context("metadata lists no packages")?
    {
        let id = p["id"].as_str().context("package without an id")?;
        packages.insert(
            id,
            Package {
                name: p["name"].as_str().unwrap_or_default(),
                manifest: p["manifest_path"].as_str().unwrap_or_default(),
                local: p["source"].is_null(),
            },
        );
    }
    let mut edges: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for node in metadata["resolve"]["nodes"]
        .as_array()
        .context("metadata has no resolve graph")?
    {
        let id = node["id"].as_str().context("node without an id")?;
        let deps = node["deps"].as_array().map_or_else(Vec::new, |deps| {
            deps.iter().filter_map(|d| d["pkg"].as_str()).collect()
        });
        edges.insert(id, deps);
    }
    let engine_crate = |id: &str| {
        packages
            .get(id)
            .is_some_and(|p| p.local && in_engine(Path::new(p.manifest)))
    };
    let host_crate = |id: &str| {
        packages.get(id).is_some_and(|p| {
            p.name.starts_with("tankovault") || (p.local && !in_engine(Path::new(p.manifest)))
        })
    };

    let roots: Vec<&str> = packages
        .keys()
        .copied()
        .filter(|id| engine_crate(id))
        .collect();
    let mut chains = Vec::new();
    for &start in &roots {
        let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
        let mut queue = VecDeque::from([start]);
        while let Some(id) = queue.pop_front() {
            for &dep in edges.get(id).into_iter().flatten() {
                if dep == start || parent.contains_key(dep) {
                    continue;
                }
                parent.insert(dep, id);
                if host_crate(dep) {
                    let mut chain = vec![packages[dep].name.to_owned()];
                    let mut at = id;
                    while at != start {
                        chain.push(packages[at].name.to_owned());
                        at = parent[at];
                    }
                    chain.push(packages[start].name.to_owned());
                    chain.reverse();
                    chains.push((PathBuf::from(packages[start].manifest), chain));
                } else {
                    queue.push_back(dep);
                }
            }
        }
    }
    Ok(Violations {
        engine_crates: roots.len(),
        chains,
    })
}

/// Host files allowed to name the session system's tables in SQL, each with why it cannot go
/// through `tessera_core::Sessions` (yet).
const TESSERA_SQL_ALLOWED: [(&str, &str); 5] = [
    (
        "crates/db/src/repo/permissions.rs",
        "an always-NULL session clause left in the principal query until its cache is regenerated",
    ),
    (
        "crates/db/src/repo/users/email_verification.rs",
        "an unconfirmed account's sweep asks whether it ever had a session, inside one statement",
    ),
    (
        "crates/db/src/repo/user_admin.rs",
        "the operator console counts live sessions in the same row as the account",
    ),
    (
        "crates/db/src/repo/privacy/sections/queries.rs",
        "the export reads the subject's sessions with the rest of its data, in one snapshot",
    ),
    (
        "crates/db/src/repo/privacy/erasure.rs",
        "the freeze ends sessions with no session host: the privacy service runs it",
    ),
];

/// **Host code reaches the session system's tables only through `tessera_core::Sessions`, apart
/// from the files [`TESSERA_SQL_ALLOWED`] lists.**
///
/// A statement of the host's own over `tessera.*` skips what `Sessions` does around it: an end
/// that runs no hook leaves a step-up alive and audits nothing, a read that drifts from
/// `Store::list` shows the operator a session the reader cannot see. Both happened. Tests and
/// their harnesses may seed and inspect the tables directly; migrations call
/// `tessera.bump_epoch`, the documented trigger contract, and are not Rust.
pub(super) fn host_sql_stays_out_of_tessera(root: &Path) -> Vec<Finding> {
    let mut findings = Vec::new();
    for dir in ["crates", "services"] {
        for path in super::text::walk(&root.join(dir), &["rs"], &["target", "tests", "tessera"]) {
            let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            let shown = relative.to_string_lossy().replace('\\', "/");
            if shown.contains("test-support")
                || TESSERA_SQL_ALLOWED.iter().any(|(file, _)| *file == shown)
            {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            for (number, line) in text.lines().enumerate() {
                // Only `//`: a line of a raw SQL string may start with `*`, which
                // `text::is_comment` reads as a block-comment continuation.
                if !line.trim_start().starts_with("//") && names_a_tessera_object(line) {
                    findings.push(Finding {
                        rule: "tessera-sql",
                        file: relative.clone(),
                        line: number + 1,
                        detail: "SQL over the session system's tables; go through \
                                 `tessera_core::Sessions`, or list the file with its reason"
                            .to_owned(),
                    });
                }
            }
        }
    }
    findings
}

/// Whether `line` names an object in the `tessera` schema (`tessera.sessions`, `"tessera"."x"`,
/// `tessera . x`), not a crate path (`tessera_core::`).
fn names_a_tessera_object(line: &str) -> bool {
    let line = line.replace("\\\"", "\"");
    line.match_indices("tessera").any(|(at, _)| {
        let mut before = line[..at].chars().rev();
        let mut rest = line[at + "tessera".len()..].chars().peekable();
        if line[..at].ends_with('"') && rest.peek() == Some(&'"') {
            before.next();
            rest.next();
        }
        if before
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return false;
        }
        while rest.next_if(|c| c.is_whitespace()).is_some() {}
        if rest.next() != Some('.') {
            return false;
        }
        while rest.next_if(|c| c.is_whitespace()).is_some() {}
        rest.next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '"')
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn package(id: &str, name: &str, manifest: &str, local: bool) -> serde_json::Value {
        json!({
            "id": id,
            "name": name,
            "manifest_path": manifest,
            "source": if local { serde_json::Value::Null } else { json!("registry+https://x") },
        })
    }

    fn metadata(packages: &[serde_json::Value], edges: &[(&str, &[&str])]) -> serde_json::Value {
        let nodes: Vec<_> = edges
            .iter()
            .map(|(id, deps)| {
                json!({ "id": id, "deps": deps.iter().map(|d| json!({ "pkg": d })).collect::<Vec<_>>() })
            })
            .collect();
        json!({ "packages": packages, "resolve": { "nodes": nodes } })
    }

    fn engine(path: &Path) -> bool {
        path.starts_with("/ws/crates/dsr")
    }

    fn chains(meta: &serde_json::Value) -> Vec<Vec<String>> {
        offenders(meta, &engine)
            .expect("metadata parses")
            .chains
            .into_iter()
            .map(|(_, chain)| chain)
            .collect()
    }

    fn base() -> Vec<serde_json::Value> {
        vec![
            package("core", "dsr-core", "/ws/crates/dsr/core/Cargo.toml", true),
            package("serde", "serde", "/reg/serde/Cargo.toml", false),
            package("db", "tankovault-db", "/ws/crates/db/Cargo.toml", true),
        ]
    }

    #[test]
    fn a_schema_object_is_named_and_a_crate_path_is_not() {
        assert!(names_a_tessera_object("SELECT 1 FROM tessera.sessions s"));
        assert!(names_a_tessera_object(
            "\"SELECT tessera.lock_subject($1)\""
        ));
        assert!(!names_a_tessera_object("use tessera_core::Sessions;"));
        assert!(!names_a_tessera_object("crate_tessera.sessions"));
        assert!(!names_a_tessera_object("see tessera.README"));
        assert!(names_a_tessera_object("\"tessera.sessions\""));
        assert!(names_a_tessera_object(r#"FROM "tessera"."sessions""#));
        assert!(names_a_tessera_object(
            r#""SELECT 1 FROM \"tessera\".sessions""#
        ));
        assert!(names_a_tessera_object("FROM tessera . sessions"));
        assert!(!names_a_tessera_object(r#""tessera" . README"#));
        assert!(!names_a_tessera_object(r#"x"tessera".sessions"#));
    }

    /// A raw SQL string's line that starts with `*` is SQL, not a block-comment continuation, and
    /// was skipped as one.
    #[test]
    fn a_raw_query_line_starting_with_a_star_is_scanned() {
        let root = std::env::temp_dir().join(format!("tessera-sql-{}", std::process::id()));
        let file = root.join("crates/host/src/lib.rs");
        std::fs::create_dir_all(file.parent().expect("parent")).expect("create");
        std::fs::write(
            &file,
            "const Q: &str = r\"SELECT\n    * FROM tessera.sessions\";\n// tessera.sessions in a comment\n",
        )
        .expect("write");
        let findings = host_sql_stays_out_of_tessera(&root);
        std::fs::remove_dir_all(&root).expect("clean up");
        assert_eq!(findings.iter().map(|f| f.line).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn a_clean_engine_reports_nothing() {
        let meta = metadata(
            &base(),
            &[("core", &["serde"]), ("serde", &[]), ("db", &[])],
        );
        assert_eq!(chains(&meta), Vec::<Vec<String>>::new());
    }

    /// The resolve graph names the real package, so a rename such as
    /// `helpers = { package = "tankovault-db" }` or a `workspace = true` entry is still caught.
    #[test]
    fn a_direct_host_dependency_is_reported_by_its_real_name() {
        let meta = metadata(&base(), &[("core", &["db"]), ("db", &[])]);
        assert_eq!(chains(&meta), vec![vec!["dsr-core", "tankovault-db"]]);
    }

    /// A path dependency on a local crate outside `crates/dsr` ties the engine to this workspace
    /// whatever the crate is called.
    #[test]
    fn a_local_crate_outside_the_engine_counts_whatever_its_name() {
        let mut packages = base();
        packages.push(package(
            "util",
            "shared_util",
            "/ws/services/util/Cargo.toml",
            true,
        ));
        let meta = metadata(&packages, &[("core", &["util"]), ("util", &[])]);
        assert_eq!(chains(&meta), vec![vec!["dsr-core", "shared_util"]]);
    }

    #[test]
    fn a_host_crate_reached_through_a_third_crate_is_reported_with_its_chain() {
        let mut packages = base();
        packages.push(package(
            "mid",
            "some-registry-crate",
            "/reg/mid/Cargo.toml",
            false,
        ));
        let meta = metadata(
            &packages,
            &[("core", &["mid"]), ("mid", &["db"]), ("db", &[])],
        );
        assert_eq!(
            chains(&meta),
            vec![vec!["dsr-core", "some-registry-crate", "tankovault-db"]]
        );
    }

    #[test]
    fn engine_crates_may_depend_on_each_other() {
        let mut packages = base();
        packages.push(package(
            "rt",
            "dsr-runtime",
            "/ws/crates/dsr/runtime/Cargo.toml",
            true,
        ));
        let meta = metadata(&packages, &[("rt", &["core"]), ("core", &[])]);
        assert_eq!(chains(&meta), Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_registry_crate_named_like_the_host_counts() {
        let mut packages = base();
        packages.push(package(
            "pub",
            "tankovault_client",
            "/reg/tc/Cargo.toml",
            false,
        ));
        let meta = metadata(&packages, &[("core", &["pub"]), ("pub", &[])]);
        assert_eq!(chains(&meta), vec![vec!["dsr-core", "tankovault_client"]]);
    }
}
