//! Owns `xtask config-docs [--check]`, which keeps `docs/CONFIGURATION.md` honest about the
//! code. An unknown `TANKOVAULT_*` key is *ignored*, not rejected, so drift between the document
//! and the config structs is silent at runtime; `--check` derives the real surface
//! ([`surface`]) and diffs it against the document, and the gate itself lives in
//! `tests::the_document_matches_the_code`.

mod markdown;
mod surface;

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context as _, Result, bail};

/// One service: the tree holding its config structs, and the root struct to descend from.
struct Service {
    name: &'static str,
    src: &'static str,
    root: &'static str,
}

/// Every service that loads a config, and where its root struct lives.
///
/// Hand-written because a service is a deployment decision, not something derivable, but a
/// missing entry cannot hide: its keys would then be absent from the derived surface and the
/// document's rows for them would fail as stale.
const SERVICES: &[Service] = &[
    Service {
        name: "api",
        src: "services/api/src",
        root: "Config",
    },
    Service {
        name: "control-plane",
        src: "services/control-plane/src",
        root: "Config",
    },
    Service {
        name: "worker",
        src: "services/worker/src",
        root: "Config",
    },
    Service {
        name: "notifier",
        src: "services/notifier/src",
        root: "Config",
    },
    Service {
        name: "privacy",
        src: "services/privacy/src",
        root: "Config",
    },
    Service {
        name: "sync",
        src: "services/sync/src",
        root: "Config",
    },
    Service {
        name: "render",
        src: "services/render/src",
        root: "Config",
    },
    Service {
        name: "challenge-solver",
        src: "services/challenge-solver/src",
        root: "Config",
    },
    Service {
        name: "frontend",
        src: "services/frontend/src",
        root: "Config",
    },
    Service {
        name: "bootstrap",
        src: "services/bootstrap/src",
        root: "Config",
    },
];

/// Trees scanned for the keys no config struct declares: direct `std::env::var` reads, and the
/// `terrace_config::Terrace` builder calls that name the variables driving the layering.
const DIRECT_ENV_ROOTS: &[&str] = &["crates", "services", "xtask/src"];

/// The document this gate reads.
const DOC: &str = "docs/CONFIGURATION.md";

/// Dependencies outside this workspace that declare a config block a service nests: the package
/// name `cargo metadata` knows it by, the name a type path uses for it, and the features of it this
/// workspace leaves off (their gated fields are not part of the build).
///
/// Their sources are read from wherever Cargo checked them out, so the surface follows the pinned
/// tag. A crate missing here is not silent: its `#[config(nested)]` field fails the walk.
const EXTERNAL: &[(&str, &str, &[&str])] = &[
    ("tabula-archive", "tabula_archive", &[]),
    ("tabula-blob", "tabula_blob", &["gcs", "azure"]),
    ("tabula-core", "tabula_core", &[]),
    ("tabula-runtime", "tabula_runtime", &[]),
    ("tabula-store-pg", "tabula_store_pg", &[]),
    ("terrace-legal", "terrace_legal", &[]),
    ("tessera-core", "tessera_core", &[]),
    ("tessera-feed", "tessera_feed", &[]),
];

/// Derives the configuration surface and, with `check`, compares it against the document.
///
/// Without `check` the derived keys are printed, which is what makes a failure fixable: the
/// output is the list the document's tables have to account for.
///
/// # Errors
/// A source file that does not parse, a `serde` attribute the walker cannot model, or (under
/// `check`) any disagreement between the code and the document.
pub(crate) fn run(root: &Path, check: bool) -> Result<()> {
    let implemented = derive(root)?;

    if !check {
        for key in &implemented {
            println!("{key}");
        }
        println!(
            "\n{} keys across {} services",
            implemented.len(),
            SERVICES.len()
        );
        return Ok(());
    }

    let path = root.join(DOC);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let documented = markdown::parse(&text);

    let undocumented: Vec<_> = implemented.difference(&documented.live).collect();
    let stale: Vec<_> = documented.live.difference(&implemented).collect();
    let resurrected: Vec<_> = documented.removed.intersection(&implemented).collect();

    if undocumented.is_empty() && stale.is_empty() && resurrected.is_empty() {
        println!(
            "{DOC} matches the {} keys the code reads",
            implemented.len()
        );
        return Ok(());
    }

    let mut report = String::new();
    section(
        &mut report,
        &undocumented,
        "read by the code, missing from the document — an operator cannot discover these",
    );
    section(
        &mut report,
        &stale,
        "promised by the document, read by nothing — setting one of these does nothing, silently",
    );
    section(
        &mut report,
        &resurrected,
        "listed under `## 8. Removed keys` but read again — the document says these are dead",
    );
    bail!(
        "{DOC} and the config structs disagree:\n{report}\n\
         `cargo run -p xtask -- config-docs` prints the full derived surface. Keys are read from \
         the leftmost cell of a table row only; a mention in a Notes cell is explanation, not a \
         claim."
    );
}

/// Every `TANKOVAULT_*` key the code actually reads.
fn derive(root: &Path) -> Result<BTreeSet<String>> {
    let mut shared = surface::Table::default();
    shared.parse_dir(&root.join("crates/config/src"))?;
    // The one shared block that does not live in `crates/config`: the metadata priority policy
    // is domain policy and lives in `tankovault-domain`, but `sync`'s config composes it, so it is
    // part of the surface.
    shared.parse_file(&root.join("crates/domain/src/metadata_priority.rs"))?;

    let mut external = surface::External::default();
    for (package, ident, off) in EXTERNAL {
        let mut table = surface::Table::without_features(off);
        table.parse_dir(&package_src(root, package)?)?;
        external.insert(ident, table);
    }

    let mut keys = BTreeSet::new();
    for service in SERVICES {
        let mut local = surface::Table::default();
        local.parse_dir(&root.join(service.src))?;
        keys.extend(
            surface::walk(&local, &shared, &external, service.root)
                .with_context(|| format!("deriving the config surface of `{}`", service.name))?,
        );
    }

    let roots: Vec<_> = DIRECT_ENV_ROOTS.iter().map(|d| root.join(d)).collect();
    keys.extend(surface::direct_env_keys(&roots)?);
    Ok(keys)
}

/// The `src` directory of `package` as this workspace resolved it.
///
/// `--locked` so the sources read are the ones `Cargo.lock` pins, not whatever a fresh resolve
/// would pick.
fn package_src(root: &Path, package: &str) -> Result<std::path::PathBuf> {
    Ok(package_dir(root, package)?.join("src"))
}

/// The directory of `package` as this workspace resolved it, from `Cargo.lock` (`--locked`).
///
/// # Errors
/// When `cargo metadata` fails or does not resolve exactly one package of that name.
pub(crate) fn package_dir(root: &Path, package: &str) -> Result<std::path::PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .output()
        .context("running `cargo metadata`")?;
    if !output.status.success() {
        bail!(
            "`cargo metadata` failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).context("parsing `cargo metadata` output")?;
    let manifests: Vec<&str> = metadata["packages"]
        .as_array()
        .context("`cargo metadata` lists no packages")?
        .iter()
        .filter(|p| p["name"] == package)
        .filter_map(|p| p["manifest_path"].as_str())
        .collect();
    let [manifest] = manifests.as_slice() else {
        bail!(
            "`{package}` resolves to {} packages in this workspace; the walker reads exactly one",
            manifests.len()
        );
    };
    let dir = Path::new(manifest)
        .parent()
        .context("a manifest path has a parent")?;
    Ok(dir.to_path_buf())
}

fn section(report: &mut String, keys: &[&String], headline: &str) {
    use std::fmt::Write as _;
    if keys.is_empty() {
        return;
    }
    let _ = writeln!(report, "\n{} {headline}:", keys.len());
    for key in keys {
        let _ = writeln!(report, "  {key}");
    }
}

#[cfg(test)]
mod tests {
    use super::{DIRECT_ENV_ROOTS, DOC, SERVICES, derive};
    use crate::workspace_root;

    /// The gate reads the real tree, so the paths it names must exist. A renamed service
    /// directory would otherwise make the walk silently cover one service fewer, and the only
    /// symptom would be its keys reported as stale documentation.
    #[test]
    fn every_configured_path_exists() {
        let root = workspace_root();
        let root = std::path::Path::new(root);
        for service in SERVICES {
            assert!(
                root.join(service.src).is_dir(),
                "`{}` names {}, which does not exist",
                service.name,
                service.src
            );
        }
        for dir in DIRECT_ENV_ROOTS {
            assert!(root.join(dir).is_dir(), "{dir} does not exist");
        }
        assert!(root.join(DOC).is_file(), "{DOC} does not exist");
    }

    /// The whole gate, run against the repository it ships in.
    ///
    /// This is the check itself instead of a test *of* the check: `xtask config-docs --check`
    /// is a CI job, and a unit test that only exercised synthetic sources would leave the real
    /// document ungated on any machine that did not run the job.
    #[test]
    fn the_document_matches_the_code() {
        super::run(workspace_root(), true).expect("docs/CONFIGURATION.md is up to date");
    }

    /// A sanity floor on the derived surface. If the walk ever silently stops descending (a
    /// `serde` attribute mis-modelled, a service tree that moved) the comparison would still
    /// pass the day the document was trimmed to match, so the count is asserted to be in the
    /// right order of magnitude, not merely non-empty.
    #[test]
    fn the_derived_surface_is_the_whole_surface() {
        let keys = derive(workspace_root()).expect("the surface derives");
        assert!(
            keys.len() > 60,
            "only {} keys derived; the walk is not reaching the whole tree",
            keys.len()
        );
        for expected in [
            // A leaf on a root struct, a nested block, a doubly nested one, and a key read
            // straight from the environment: one of each way a key can reach the surface.
            "TANKOVAULT_BIND_ADDR",
            "TANKOVAULT_DATABASE__URL",
            "TANKOVAULT_RATE_LIMIT__GLOBAL__BURST",
            "TANKOVAULT_PROFILE",
            // A block declared outside this workspace.
            "TANKOVAULT_LEGAL__DOCUMENTS",
        ] {
            assert!(
                keys.contains(expected),
                "{expected} is missing from the derived surface"
            );
        }
    }
}
