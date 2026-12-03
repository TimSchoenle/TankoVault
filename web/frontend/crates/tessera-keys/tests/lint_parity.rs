//! Holds this crate's hand-written lint tables to the workspace's.
//!
//! `tessera-keys` cannot write `[lints] workspace = true`: it lowers `unsafe_code` from `forbid`
//! to `deny` so that `src/windows.rs` alone can lift it. Without this check a lint added to the
//! workspace would silently skip the one crate that contains `unsafe`. Compared as text, one
//! entry per line, like `crates/api-client`'s check in the host workspace.

use std::path::Path;

/// The one recorded divergence, and the level this crate must carry for it.
const EXEMPT: (&str, &str) = ("unsafe_code", "deny");

/// The entries under `header`, comments and blank lines dropped, sorted. `None` without the
/// header, which the test treats as a failure rather than as two empty tables agreeing.
fn table(manifest: &str, header: &str) -> Option<Vec<String>> {
    let mut lines = manifest.lines().skip_while(|l| l.trim() != header);
    lines.next()?;
    let mut entries: Vec<String> = lines
        .map(str::trim)
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect();
    entries.sort();
    Some(entries)
}

fn exempted(entry: &str) -> String {
    match entry.split_whitespace().next() {
        Some(name) if name == EXEMPT.0 => format!("{} = \"{}\"", EXEMPT.0, EXEMPT.1),
        _ => entry.to_owned(),
    }
}

#[test]
fn every_lint_table_matches_the_workspace_but_for_unsafe_code() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &Path| {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
    };
    let own = read(&here.join("Cargo.toml"));
    let workspace = read(&here.join("../../Cargo.toml"));
    for kind in ["rust", "clippy", "rustdoc"] {
        let mine = table(&own, &format!("[lints.{kind}]"))
            .unwrap_or_else(|| panic!("tessera-keys has no [lints.{kind}]"));
        let expected: Vec<String> = {
            let mut entries: Vec<String> = table(&workspace, &format!("[workspace.lints.{kind}]"))
                .unwrap_or_else(|| panic!("the workspace has no [workspace.lints.{kind}]"))
                .iter()
                .map(|e| exempted(e))
                .collect();
            entries.sort();
            entries
        };
        assert_eq!(
            mine, expected,
            "[lints.{kind}] drifted from the workspace's"
        );
    }
}
