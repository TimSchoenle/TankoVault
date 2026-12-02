//! Owns the rules over credentials: a default published in the compose file must be one the code
//! refuses to boot with.

use std::path::Path;

use super::Finding;
use super::text::{is_comment, rust_sources};

/// **A secret published in this repository must be refused by the code that reads it.** A
/// `${VAR:-value}` compose default is convenience for an ordinary setting but, for a
/// credential, a value anybody can read that an operator boots with unless they made
/// `deploy/local.env`. Every credential-shaped default must therefore appear literally in the
/// Rust refuse-lists (`services/api/src/main.rs::KNOWN_PLACEHOLDERS`,
/// `tankovault_service::internal_auth::KNOWN_PLACEHOLDERS`): one half of the fix without the
/// other still boots with the published value.
pub(super) fn published_secrets_are_refused(root: &Path) -> anyhow::Result<Vec<Finding>> {
    let base = root.join("deploy/docker-compose.yml");
    if !base.is_file() {
        anyhow::bail!("repo-lint: cannot read {}", base.display());
    }
    // Every compose file under `deploy/`: an override such as `docker-compose.s3.yml` publishes
    // its defaults exactly as the base file does.
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(root.join("deploy"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let is_yaml = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("yml"));
            is_yaml
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("docker-compose"))
        })
        .collect();
    files.sort();

    let sources = rust_sources(root, &["services", "crates"]);
    let mut haystack = String::new();
    for path in &sources {
        if let Ok(text) = std::fs::read_to_string(path) {
            haystack.push_str(&text);
        }
    }

    let mut findings = Vec::new();
    for compose in files {
        let yaml = std::fs::read_to_string(&compose)?;
        findings.extend(published_in(&compose, &yaml, &haystack));
    }
    Ok(findings)
}

/// The credential-shaped defaults in one compose file that `haystack` never refuses.
fn published_in(compose: &Path, yaml: &str, haystack: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (number, line) in yaml.lines().enumerate() {
        if is_comment(line) {
            continue;
        }
        let Some((name, default)) = compose_default(line) else {
            continue;
        };
        if !is_credential(&name) || default.is_empty() {
            continue;
        }
        if !haystack.contains(&default) {
            findings.push(Finding {
                rule: "published-secrets-are-refused",
                file: compose.to_path_buf(),
                line: number + 1,
                detail: format!(
                    "`{name}` defaults to `{default}`, which is published here and refused \
                     nowhere. Make the variable required (`:?`) and add the string to the \
                     service's KNOWN_PLACEHOLDERS"
                ),
            });
        }
    }
    findings
}

/// The variable name and literal default of a `${NAME:-default}` compose interpolation.
///
/// Returns `None` for `${NAME:?…}` (required, no default) and for lines with no interpolation,
/// which is most of them.
fn compose_default(line: &str) -> Option<(String, String)> {
    let start = line.find("${")?;
    let rest = &line[start + 2..];
    let end = rest.find('}')?;
    let inner = &rest[..end];
    let (name, default) = inner.split_once(":-")?;
    Some((name.trim().to_owned(), default.trim().to_owned()))
}

/// Whether a configuration key names a credential instead of an ordinary setting.
fn is_credential(name: &str) -> bool {
    // `DSN` is here for the same reason `crates/config` wraps one in a `SecretString`: the
    // key embedded in a Sentry DSN is a bearer credential for the project ingest endpoint.
    const MARKERS: [&str; 6] = ["TOKEN", "SECRET", "PASSWORD", "PEPPER", "_KEY", "DSN"];
    let upper = name.to_uppercase();
    MARKERS.iter().any(|marker| upper.contains(marker))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_defaults_are_read_but_required_variables_are_not() {
        assert_eq!(
            compose_default("  X: \"${TANKOVAULT_A__TOKEN:-dev-token}\""),
            Some(("TANKOVAULT_A__TOKEN".to_owned(), "dev-token".to_owned()))
        );
        // `:?` is the required form: there is no default to publish.
        assert_eq!(
            compose_default("  X: \"${TANKOVAULT_A__TOKEN:?set it}\""),
            None
        );
        // An empty default publishes nothing.
        assert_eq!(
            compose_default("  X: \"${TANKOVAULT_A__PEPPER:-}\""),
            Some(("TANKOVAULT_A__PEPPER".to_owned(), String::new()))
        );
        assert_eq!(compose_default("  X: \"literal\""), None);
    }

    /// Pins the override file the rule once skipped: a credential default published in
    /// `docker-compose.s3.yml` is as public as one in the base file.
    #[test]
    fn a_default_in_any_compose_file_is_reported_unless_refused() {
        let yaml = "  X: \"${TANKOVAULT_PRIVACY__BLOB__SECRET_ACCESS_KEY:-minioadmin}\"\n";
        let path = Path::new("deploy/docker-compose.s3.yml");
        assert_eq!(published_in(path, yaml, "").len(), 1);
        assert!(published_in(path, yaml, "\"minioadmin\"").is_empty());
    }

    /// Pins the discovery half of the same bug: the rule read only `docker-compose.yml`, so a
    /// default in an override never reached the matcher at all.
    #[test]
    fn the_rule_reads_every_compose_override_under_deploy() {
        let root = super::super::tempdir("compose-overrides");
        let deploy = root.join("deploy");
        std::fs::create_dir_all(&deploy).unwrap();
        std::fs::write(deploy.join("docker-compose.yml"), "services: {}\n").unwrap();
        std::fs::write(
            deploy.join("docker-compose.s3.yml"),
            "  X: \"${TANKOVAULT_PRIVACY__BLOB__SECRET_ACCESS_KEY:-minioadmin}\"\n",
        )
        .unwrap();
        std::fs::write(deploy.join("notes.yml"), "  X: \"${A_TOKEN:-ignored}\"\n").unwrap();

        let findings = published_secrets_are_refused(&root).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(findings.len(), 1);
        assert!(findings[0].file.ends_with("deploy/docker-compose.s3.yml"));
    }

    #[test]
    fn credential_keys_are_told_apart_from_settings() {
        assert!(is_credential("TANKOVAULT_INTERNAL__TOKEN"));
        assert!(is_credential("TANKOVAULT_AUTH__JWT_SECRET"));
        assert!(is_credential("TANKOVAULT_AUTH__PASSWORD_PEPPER"));
        assert!(is_credential("TANKOVAULT_ANILIST__TOKEN_ENCRYPTION_KEY"));
        assert!(!is_credential("TANKOVAULT_TELEMETRY__JSON_LOGS"));
        assert!(!is_credential("TANKOVAULT_FRONTEND__STATIC_DIR"));
    }
}
