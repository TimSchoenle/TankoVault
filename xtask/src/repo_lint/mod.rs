//! Owns `xtask repo-lint`: invariants no compiler or linter can see: two artefacts that must agree
//! with nothing connecting them (a CSP and the HTML it governs, a secret published in a compose
//! file and the code meant to refuse it). These are text scans, not parsers: comment lines are
//! skipped ([`text::is_comment`]) so a rule can't fire on the prose describing it, and every
//! allowance is an explicit path listed in the rule instead of a sprinklable "ignore" comment.
//!
//! One module per artefact family; [`text`] holds the scanning primitives they share. A rule's
//! reason lives on the rule, so read it there before changing it.

mod boundary;
mod components;
mod deploy;
mod floors;
mod frontend;
mod gitattributes;
mod metrics;
mod notices;
mod prose;
mod secrets;
mod text;
mod tls;
mod workflows;

pub(crate) use deploy::{deploy_exclusions, service_bins};

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// One violation: where, and what is wrong with it.
struct Finding {
    rule: &'static str,
    file: PathBuf,
    line: usize,
    detail: String,
}

/// Runs every rule over `root`.
///
/// # Errors
/// Every violation found, listed. Rules run to completion instead of stopping at the first,
/// so one invocation reports the whole set.
pub(crate) fn run(root: &Path) -> anyhow::Result<()> {
    let mut findings = Vec::new();
    let mut rules = 0usize;
    macro_rules! rule {
        ($found:expr) => {{
            rules += 1;
            findings.extend($found);
        }};
    }
    // Every rule below the first three reads one specific, required artefact; a missing one is a
    // broken checkout, not a clean bill of health, so those return `Result` and stop the run.
    rule!(frontend::no_unsafe_eval(root));
    rule!(frontend::no_dangerous_inner_html(root));
    rule!(frontend::tables_go_through_the_kit(root));
    rule!(frontend::inline_styles_stay_under_the_ceiling(root));
    rule!(frontend::shell_loads_nothing_off_origin(root)?);
    rule!(frontend::autostart_entry_agrees(root)?);
    rule!(frontend::the_window_ceiling_matches_the_layout(root)?);
    rule!(frontend::design_tokens_are_current(root)?);
    rule!(frontend::resize_probes_are_siblings(root)?);
    rule!(frontend::elevated_calls_carry_the_elevation(root)?);
    rule!(secrets::published_secrets_are_refused(root)?);
    rule!(secrets::privacy_role_is_its_own(root)?);
    rule!(deploy::dockerfile_ships_every_workspace_binary(root)?);
    rule!(deploy::deploy_blacklist_is_honoured(root)?);
    rule!(deploy::build_inputs_are_classified(root)?);
    rule!(notices::notices_accept_every_allowed_licence(root)?);
    rule!(notices::the_notices_url_is_the_one_the_server_publishes(
        root,
    )?);
    rule!(workflows::tests_run_the_production_postgres_major(root)?);
    rule!(workflows::advisory_ignores_agree(root)?);
    rule!(metrics::every_metric_is_described(root)?);
    rule!(metrics::every_service_serves_metrics(root)?);
    rule!(metrics::engine_metrics_are_described(root)?);
    rule!(workflows::concurrency_groups_hold_one_workflow(root)?);
    rule!(workflows::the_oidc_token_carries_no_newline(root)?);
    rule!(workflows::the_build_epoch_is_one_constant(root)?);
    rule!(workflows::registry_calls_in_publish_retry(root)?);
    rule!(workflows::image_references_name_their_registry(root)?);
    rule!(workflows::release_please_tags_before_it_proposes(root)?);
    rule!(workflows::sentry_release_name_agrees(root)?);
    rule!(floors::coverage_floors_parse(root)?);
    rule!(gitattributes::generated_artefacts_check_out_as_lf(root)?);
    rule!(tls::every_service_installs_a_crypto_provider(root)?);
    rule!(prose::doc_comments_open_with_the_fact(root));
    rule!(prose::documents_keep_the_em_dash_budget(root)?);
    rule!(components::components_fit_the_line_threshold(root)?);
    rule!(boundary::engine_depends_on_no_host_crate(root)?);
    rule!(boundary::host_sql_stays_out_of_tessera(root));

    if findings.is_empty() {
        println!("repo-lint: {rules} rules, no violations");
        return Ok(());
    }

    let mut report = String::from("repo-lint found violations:\n");
    for finding in &findings {
        let _ = writeln!(
            report,
            "  [{}] {}:{} — {}",
            finding.rule,
            finding.file.display(),
            finding.line,
            finding.detail
        );
    }
    let _ = write!(
        report,
        "\nEach rule is documented beside it in xtask/src/repo_lint/; \
         docs/ENGINEERING_GUIDE.md §5 says which gate owns what."
    );
    anyhow::bail!(report)
}

/// A unique scratch directory for the rules, which read real paths.
#[cfg(test)]
pub(super) fn tempdir(purpose: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let unique = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "tankovault-repo-lint-{purpose}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rules must pass against the tree they ship with. A rule that has never been run
    /// green is indistinguishable from one that does not work.
    #[test]
    fn the_repository_satisfies_its_own_rules() {
        let root = crate::workspace_root();
        run(root).expect("repo-lint is green on this tree");
    }
}
