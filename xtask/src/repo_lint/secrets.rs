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

/// Role the privacy service connects as.
const PRIVACY_ROLE: &str = "tankovault_privacy";
/// Variable holding that role's password, required wherever it appears.
const PRIVACY_PASSWORD: &str = "TANKOVAULT_PRIVACY_DB_PASSWORD";
/// Script that creates the role and refuses to run without its password.
const PRIVACY_INIT: &str = "deploy/postgres/initdb/10-privacy-role.sh";

/// **The privacy service connects as its own least-privilege role, whose password is required
/// everywhere it is read.** The service erases accounts; connecting it as the owner role would
/// hand a compromised worker every table, and a defaulted password would publish the login. So:
/// the `privacy` service's `TANKOVAULT_DATABASE__URL` names `tankovault_privacy` with a `:?`
/// password; the `postgres` service receives that password with `:?`; and the init script that
/// creates the role is mounted and refuses to run without it.
pub(super) fn privacy_role_is_its_own(root: &Path) -> anyhow::Result<Vec<Finding>> {
    let compose = root.join("deploy/docker-compose.yml");
    let yaml = std::fs::read_to_string(&compose)?;
    let init = root.join(PRIVACY_INIT);
    let script = std::fs::read_to_string(&init).unwrap_or_default();
    Ok(privacy_role_findings(&compose, &yaml, &init, &script))
}

/// The 1-based line of the compose service `name` and the lines of its block.
fn service_block<'y>(yaml: &'y str, name: &str) -> Option<(usize, Vec<&'y str>)> {
    let header = format!("  {name}:");
    let start = yaml.lines().position(|l| l == header)?;
    let lines = yaml
        .lines()
        .skip(start + 1)
        .take_while(|l| l.is_empty() || l.starts_with("    ") || l.starts_with("  #"))
        .collect();
    Some((start + 1, lines))
}

fn privacy_role_findings(compose: &Path, yaml: &str, init: &Path, script: &str) -> Vec<Finding> {
    let required = format!("${{{PRIVACY_PASSWORD}:?");
    let role_url = format!("postgres://{PRIVACY_ROLE}:{required}");
    let mut findings = Vec::new();
    let mut flag = |file: &Path, line: usize, detail: String| {
        findings.push(Finding {
            rule: "privacy-role-is-its-own",
            file: file.to_path_buf(),
            line,
            detail,
        });
    };

    // The anchor the service uses, resolved by name: `*privacy-db-url`.
    let url_anchor = yaml
        .lines()
        .find(|l| l.starts_with("x-privacy-db-url:"))
        .unwrap_or_default();
    if !url_anchor.contains(&role_url) {
        flag(
            compose,
            1,
            format!("`x-privacy-db-url` must be `{role_url}…`: the privacy service's own role"),
        );
    }
    let password_anchor = yaml
        .lines()
        .skip_while(|l| !l.starts_with("x-privacy-db-password:"))
        .nth(1)
        .unwrap_or_default();
    if !password_anchor.contains(&required) {
        flag(
            compose,
            1,
            format!("`x-privacy-db-password` must be the required `{required}…}}`"),
        );
    }
    let block = |name: &str| service_block(yaml, name);
    match block("privacy") {
        Some((line, lines)) => {
            if !lines
                .iter()
                .any(|l| l.trim() == "TANKOVAULT_DATABASE__URL: *privacy-db-url")
            {
                flag(
                    compose,
                    line,
                    "the `privacy` service must connect with `*privacy-db-url`, not the owner \
                     role's `*db-url`"
                        .to_owned(),
                );
            }
        }
        None => flag(
            compose,
            1,
            "no `privacy` service in the compose file".to_owned(),
        ),
    }
    match block("postgres") {
        Some((line, lines)) => {
            let has_password = lines
                .iter()
                .any(|l| l.trim() == format!("{PRIVACY_PASSWORD}: *privacy-db-password"));
            let mounts_init = lines
                .iter()
                .any(|l| l.contains("./postgres/initdb:/docker-entrypoint-initdb.d"));
            if !has_password || !mounts_init {
                flag(
                    compose,
                    line,
                    format!(
                        "the `postgres` service must receive `{PRIVACY_PASSWORD}` and mount \
                         `deploy/postgres/initdb`, or the role is never created"
                    ),
                );
            }
        }
        None => flag(
            compose,
            1,
            "no `postgres` service in the compose file".to_owned(),
        ),
    }
    if !script.contains(&format!(": \"{required}")) || !script.contains(PRIVACY_ROLE) {
        flag(
            init,
            1,
            format!(
                "{PRIVACY_INIT} must create `{PRIVACY_ROLE}` and refuse to run without \
                 `{PRIVACY_PASSWORD}` (`: \"{required}…}}\"`)"
            ),
        );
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

    /// Pins the privacy service back on the owner role, or the role's password defaulted: each
    /// is one edit away from a worker that can read and delete every table.
    #[test]
    fn the_privacy_service_must_use_its_own_role_with_a_required_password() {
        let compose = Path::new("deploy/docker-compose.yml");
        let init = Path::new(PRIVACY_INIT);
        let good = "x-privacy-db-password: &privacy-db-password\n  \"${TANKOVAULT_PRIVACY_DB_PASSWORD:?set}\"\n\
                    x-privacy-db-url: &privacy-db-url \"postgres://tankovault_privacy:${TANKOVAULT_PRIVACY_DB_PASSWORD:?set}@postgres:5432/tankovault\"\n\
                    services:\n  postgres:\n    environment:\n      TANKOVAULT_PRIVACY_DB_PASSWORD: *privacy-db-password\n    volumes:\n      - ./postgres/initdb:/docker-entrypoint-initdb.d:ro\n\
                    \n  privacy:\n    environment:\n      TANKOVAULT_DATABASE__URL: *privacy-db-url\n";
        let script = ": \"${TANKOVAULT_PRIVACY_DB_PASSWORD:?set}\"\nCREATE ROLE tankovault_privacy";
        assert_eq!(privacy_role_findings(compose, good, init, script).len(), 0);

        let owner = good.replace("*privacy-db-url\n", "*db-url\n");
        assert_eq!(
            privacy_role_findings(compose, &owner, init, script).len(),
            1
        );
        let defaulted = good.replace(
            ":?set}\"\nx-privacy-db-url",
            ":-hunter2}\"\nx-privacy-db-url",
        );
        assert_eq!(
            privacy_role_findings(compose, &defaulted, init, script).len(),
            1
        );
        assert_eq!(
            privacy_role_findings(compose, good, init, "CREATE ROLE tankovault_privacy").len(),
            1
        );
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
