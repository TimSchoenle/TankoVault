//! Owns the rule that keeps host SQL out of the session system's tables.

use std::path::Path;

use super::Finding;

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
    use super::*;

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
}
