//! Owns the developer and CI entry point: migrations, seeding, `OpenAPI` and third-party-notices
//! regeneration, the offline CI gate, and the repo-invariant/config-docs/coverage checks. Run
//! with no arguments for usage.

// `ci` runs `openapi` in process instead of shelling out, so it sits behind the same gate.
#[cfg(feature = "full")]
mod ci;
mod config_contract;
mod config_docs;
mod coverage;
#[cfg(feature = "full")]
mod dpop;
#[cfg(feature = "full")]
mod matching_replay;
mod notices;
#[cfg(feature = "full")]
mod prune_chapters;
mod release_plan;
#[cfg(feature = "full")]
mod repair_series;
mod repo_lint;

#[cfg(feature = "full")]
use progenitor_impl::typify::typespace::TypespaceTrait;
#[cfg(feature = "full")]
use progenitor_impl::{GenerationSettings, Generator, HooksMode, InterfaceStyle, TypePatch};
#[cfg(feature = "full")]
use secrecy::{ExposeSecret as _, SecretSlice, SecretString};

/// The commands that only read files, dispatched before anything that needs the workspace
/// compiled. Everything below the `full` gate is unreachable in a `--no-default-features` build;
/// see that feature's comment in `Cargo.toml` for why the split exists.
fn main() -> anyhow::Result<()> {
    let cmd = std::env::args().nth(1).unwrap_or_default();

    if cmd == "install-hooks" {
        return install_hooks();
    }

    #[cfg(feature = "full")]
    if cmd == "ci" {
        return ci::run(workspace_root());
    }

    if cmd == "repo-lint" {
        return repo_lint::run(workspace_root());
    }

    // `--all` is the escape hatch the release workflow reaches for when the rebuild decision
    // cannot be trusted: a pin that would not resolve, or `RELEASE_REBUILD_ALL` set by hand.
    if cmd == "release-plan" {
        let argument = std::env::args().nth(2).unwrap_or_default();
        if argument == "--all" {
            return release_plan::run(workspace_root(), None, true);
        }
        if argument.is_empty() {
            anyhow::bail!("usage: xtask release-plan <bases.json>|--all");
        }
        return release_plan::run(
            workspace_root(),
            Some(std::path::Path::new(&argument)),
            false,
        );
    }

    // `--integration` selects the second floor; bare, this still means the offline one.
    if cmd == "coverage-ratchet" {
        let args: Vec<String> = std::env::args().skip(2).collect();
        return coverage::run_cli(workspace_root(), &args);
    }

    // No `--check`: there is no other mode. Writing the documents and the Dockerfile regions is
    // `just regenerate`, so that the gate and the writer cannot be two implementations of one
    // rendering. See `config_contract`'s module docs.
    if cmd == "config-contract" {
        return config_contract::run(workspace_root());
    }

    if cmd == "config-docs" {
        let check = std::env::args().nth(2).as_deref() == Some("--check");
        return config_docs::run(workspace_root(), check);
    }

    if cmd == "notices" {
        let mode = std::env::args().nth(2);
        // `--json <path>` writes the structured inventory the SPA renders instead of the
        // committed document. A separate mode instead of a second output of the default run:
        // the JSON is not committed, so `--check` has nothing to compare it against, and a
        // developer regenerating the artefact should not have to name a path for a file the
        // image build owns.
        if mode.as_deref() == Some("--json") {
            let out = std::env::args().nth(3).ok_or_else(|| {
                anyhow::anyhow!("usage: xtask notices --json <path/to/inventory.json>")
            })?;
            return notices::run_json(workspace_root(), std::path::Path::new(&out));
        }
        return notices::run(workspace_root(), mode.as_deref() == Some("--check"));
    }

    #[cfg(feature = "full")]
    return compiled_commands(&cmd);

    #[cfg(not(feature = "full"))]
    {
        eprintln!(
            "unknown command {cmd:?} in a --no-default-features build; usage: xtask \
             <repo-lint|install-hooks|coverage-ratchet [--integration] [report.json]|\
             config-contract|config-docs [--check]|notices [--check|--json <path>]|\
             release-plan <bases.json>|--all>\n\
             ci, migrate, reset, seed, prune-chapters, repair-series, matching-replay, openapi and \
             sqlx-prepare \
             need the \
             default `full` feature."
        );
        std::process::exit(2);
    }
}

/// The commands that need this workspace compiled: `openapi` and `sqlx-prepare`, then everything
/// that wants a live pool.
///
/// # Errors
/// A missing `DATABASE_URL`, a pool that will not connect, or whatever the command itself fails
/// with. An unrecognised command exits 2 instead of returning.
#[cfg(feature = "full")]
#[tokio::main]
async fn compiled_commands(cmd: &str) -> anyhow::Result<()> {
    if cmd == "openapi" {
        let check = std::env::args().nth(2).as_deref() == Some("--check");
        return run_with_deep_stack(move || openapi(check));
    }

    // Shells out to `sqlx-cli`, which manages its own `DATABASE_URL` connection, so this runs
    // before the pool below is opened.
    if cmd == "sqlx-prepare" {
        let check = std::env::args().nth(2).as_deref() == Some("--check");
        return sqlx_prepare(check).await;
    }

    // Offline: prints a key, touches nothing.
    if cmd == "keygen" {
        return keygen();
    }

    // Talks to a running API over HTTP, never to its database.
    if cmd == "dpop" {
        let args: Vec<String> = std::env::args().skip(2).collect();
        return dpop::run(&args).await;
    }

    // Offline: reads an exported file, never the database.
    if cmd == "matching-replay" {
        let args: Vec<String> = std::env::args().skip(2).collect();
        return matching_replay::run(&matching_replay::Args::parse(&args)?);
    }

    // Wrapped straight out of the environment: a DSN carries its password, and `connect`
    // takes the wrapper so no caller can hold it as a bare `String` on the way there.
    let url = SecretString::from(
        std::env::var("DATABASE_URL").map_err(|_| anyhow::anyhow!("DATABASE_URL must be set"))?,
    );
    let pool = tankovault_db::connect(&url, tankovault_db::PoolSettings::new(5, 10)).await?;

    match cmd {
        "migrate" => {
            tankovault_bootstrap::migrate(&pool).await?;
            println!("migrations applied");
        }
        "reset" => reset(&pool).await?,
        "seed" => seed(&pool).await?,
        "prune-chapters" => {
            let apply = std::env::args().nth(2).as_deref() == Some("--apply");
            prune_chapters::run(&pool, apply).await?;
        }
        "repair-series" => {
            let args: Vec<String> = std::env::args().skip(2).collect();
            let apply = args.iter().any(|a| a == "--apply");
            let split = match args.iter().position(|a| a == "--split") {
                Some(i) => Some(
                    args.get(i + 1)
                        .ok_or_else(|| anyhow::anyhow!("--split needs a series id"))?
                        .parse()?,
                ),
                None => None,
            };
            repair_series::run(&pool, apply, split).await?;
        }
        "privacy" => {
            let sub = std::env::args().nth(2);
            if sub.as_deref() != Some("reapply-erasures") {
                anyhow::bail!(
                    "usage: xtask privacy reapply-erasures --blob-root <dir> \
                     (with TANKOVAULT_PRIVACY__LEDGER_KEY set)"
                );
            }
            let args: Vec<String> = std::env::args().skip(3).collect();
            reapply_erasures(&pool, &args).await?;
        }
        other => {
            eprintln!(
                "unknown command {other:?}; usage: xtask \
                 <migrate|reset|seed|prune-chapters [--apply]|\
                 privacy reapply-erasures --blob-root <dir>|\
                 repair-series [--split <series-id>] [--apply]|\
                 matching-replay --input <jsonl> [--out <jsonl>]|\
                 openapi [--check]|keygen|dpop <session start|curl|session end>|\
                 config-contract|config-docs [--check]|notices [--check|--json <path>]|\
                 sqlx-prepare [--check]|\
                 release-plan <bases.json>|--all>"
            );
            std::process::exit(2);
        }
    }
    Ok(())
}

/// Applies recorded erasures again after a database restore: every account named by the
/// blob-store erasure ledger under `--blob-root` is frozen and queued for erasure, which the
/// privacy service then runs. Safe to run twice.
#[cfg(feature = "full")]
async fn reapply_erasures(pool: &tankovault_db::PgPool, args: &[String]) -> anyhow::Result<()> {
    // The same `privacy.blob` settings the service reads, from the same environment variables;
    // `--blob-root` names the filesystem backend's directory.
    let blob = load_privacy_blob()?;
    let root = args
        .iter()
        .position(|a| a == "--blob-root")
        .and_then(|i| args.get(i + 1));
    let root = match (blob.backend, root) {
        (tankovault_config::BlobBackend::Filesystem, None) => anyhow::bail!(
            "--blob-root <dir> is required with the filesystem backend: the privacy service's \
             blob root"
        ),
        (_, root) => root.cloned().unwrap_or_default(),
    };
    // Wrapped straight out of the environment: it is the key the ledger digests ids under.
    let key = SecretString::from(std::env::var("TANKOVAULT_PRIVACY__LEDGER_KEY").map_err(
        |_| {
            anyhow::anyhow!(
                "TANKOVAULT_PRIVACY__LEDGER_KEY must be set to the privacy service's ledger key"
            )
        },
    )?);
    let key = tankovault_auth::ledger::decode_ledger_key(&key)?;
    let blobs =
        tankovault_privacy::blobs::open(&blob, &root, tankovault_privacy::blobs::Access::ReadOnly)?;
    let ledger = tankovault_privacy::ledger::BlobLedger::new(blobs);
    let report = tankovault_privacy::reapply::reapply_erasures(pool, &ledger, &key, 5).await?;
    println!("ledger entries read: {}", report.ledger_entries);
    for job in &report.queued {
        println!("queued erasure job {job} for a restored account");
    }
    println!(
        "queued {}; already being erased {}; refused {}",
        report.queued.len(),
        report.already_erasing,
        report.refused.len()
    );
    for refusal in &report.refused {
        println!("refused: {refusal:?}; resolve it, then run this again");
    }
    Ok(())
}

/// `privacy.blob`, read the way the privacy service reads it; every other key is ignored.
#[cfg(feature = "full")]
fn load_privacy_blob() -> anyhow::Result<tankovault_config::PrivacyBlobConfig> {
    #[derive(serde::Deserialize)]
    struct Root {
        #[serde(default)]
        privacy: Privacy,
    }
    #[derive(Default, serde::Deserialize)]
    struct Privacy {
        #[serde(default)]
        blob: tankovault_config::PrivacyBlobConfig,
    }
    let root: Root = tankovault_config::load()
        .map_err(|e| anyhow::anyhow!("reading privacy.blob from the environment: {e}"))?;
    Ok(root.privacy.blob)
}

/// A crate that owns its own offline query cache in `<dir>/.sqlx/` and its own schema, so it can
/// leave this repository with its queries; the workspace pass excludes it.
#[cfg(feature = "full")]
struct SelfCached {
    package: &'static str,
    dir: &'static str,
    database: OwnDatabase,
}

/// What a [`SelfCached`] crate's queries are described against.
#[cfg(feature = "full")]
#[derive(Clone, Copy)]
enum OwnDatabase {
    /// Its own schema in the `DATABASE_URL` database, migrated there first.
    Postgres { schema: &'static str },
    /// A scratch SQLite file this command creates, migrates and deletes. No host crate compiles
    /// its queries, so its entries are never lent to the workspace cache.
    Sqlite,
}

/// Every self-cached crate, in migration order: `tessera` first, because host migrations call
/// its functions, then `dsr`, which a host migration grants on.
#[cfg(feature = "full")]
const SELF_CACHED: [SelfCached; 3] = [
    SelfCached {
        package: "tessera-pg",
        dir: "crates/tessera/pg",
        database: OwnDatabase::Postgres { schema: "tessera" },
    },
    SelfCached {
        package: "dsr-store-pg",
        dir: "crates/dsr/store-pg",
        database: OwnDatabase::Postgres { schema: "dsr" },
    },
    SelfCached {
        package: "tessera-sqlite",
        dir: "crates/tessera/sqlite",
        database: OwnDatabase::Sqlite,
    },
];

/// Prints a new access-token signing key and its public JWK.
///
/// The private key goes in `auth.token_signing_key` (or a file `auth.token_signing_key_file`
/// names); the public JWK is what the other instances get as `auth.token_next_public_key` while
/// the key is staged, and as `auth.token_previous_public_key` once it has been replaced.
///
/// # Errors
/// None in practice: a freshly generated key always parses.
#[cfg(feature = "full")]
fn keygen() -> anyhow::Result<()> {
    use base64::Engine as _;
    use tessera_core::TokenSigner as _;

    let key = tessera_core::generate_signing_key();
    let public = tessera_core::Ed25519Signer::from_pkcs8_der(&key)?
        .public_key()
        .jwk();
    // The one place this key is shown: printing it is the command's whole purpose.
    let private = base64::engine::general_purpose::STANDARD.encode(key.expose_secret());
    println!("# private key: TANKOVAULT_AUTH__TOKEN_SIGNING_KEY (keep it secret)");
    println!("{private}");
    println!("# public JWK: TANKOVAULT_AUTH__TOKEN_NEXT_PUBLIC_KEY, later _PREVIOUS_PUBLIC_KEY");
    println!("{public}");
    Ok(())
}

/// Regenerates (or, with `check = true`, verify) the committed sqlx offline query caches via
/// `cargo sqlx prepare`: the workspace's in `.sqlx/`, and each [`SELF_CACHED`] crate's in its own
/// `.sqlx/`. Needs `DATABASE_URL` and `sqlx-cli`. Every schema is migrated here, even under
/// `check`, in the order a deployment applies them: the crates' own first, then the host's, whose
/// migrations call into `tessera` and copy rows into it. Point it at a disposable database.
///
/// This binary links `dsr-store-pg` through the API, so on a database without that schema build it
/// with `SQLX_OFFLINE=true`.
#[cfg(feature = "full")]
async fn sqlx_prepare(check: bool) -> anyhow::Result<()> {
    let Some(url) = std::env::var_os("DATABASE_URL") else {
        anyhow::bail!("DATABASE_URL must be set (point it at a migrated database)");
    };

    let workspace_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| anyhow::anyhow!("xtask/ has a parent directory"))?;

    // Wrapped at once: the DSN carries its password.
    let url = SecretString::from(
        url.into_string()
            .map_err(|_| anyhow::anyhow!("DATABASE_URL is not valid UTF-8"))?,
    );
    for crate_ in &SELF_CACHED {
        if let OwnDatabase::Postgres { schema } = crate_.database {
            let dir = workspace_root.join(crate_.dir);
            migrate_own_schema(&url, &dir.join("migrations"), schema).await?;
        }
    }
    let pool = tankovault_db::connect(&url, tankovault_db::PoolSettings::new(1, 10)).await?;
    tankovault_db::migrate(&pool).await?;
    pool.close().await;

    // First, because the workspace run reads these caches. Their integration tests use checked
    // queries too.
    for crate_ in &SELF_CACHED {
        let dir = workspace_root.join(crate_.dir);
        let args = ["--", "--all-targets", "--features", "integration"];
        match crate_.database {
            OwnDatabase::Postgres { .. } => run_sqlx_prepare(&dir, check, &args, None)?,
            OwnDatabase::Sqlite => {
                let scratch = scratch_sqlite(&dir.join("migrations"), crate_.package).await?;
                let prepared = run_sqlx_prepare(&dir, check, &args, Some(&scratch.url));
                scratch.remove();
                prepared?;
            }
        }
    }
    prepare_workspace_cache(workspace_root, check)?;
    println!(
        "sqlx offline query caches {}",
        if check {
            "are up to date"
        } else {
            "written to .sqlx/ and each self-cached crate's .sqlx/"
        }
    );
    Ok(())
}

/// Prepares (or checks) the workspace cache, keeping the [`SELF_CACHED`] crates' queries out of
/// it.
///
/// `--exclude` does not stop cargo compiling those crates as dependencies, and `cargo sqlx prepare`
/// records every query compiled. Those entries are dropped after a write; under `check` they are
/// lent to `.sqlx/` for the run, or it would report them missing.
///
/// Entries are named by their SQL alone, so a workspace query must never be textually identical to
/// one of theirs: its entry would be dropped here and the check could not tell.
#[cfg(feature = "full")]
fn prepare_workspace_cache(workspace_root: &std::path::Path, check: bool) -> anyhow::Result<()> {
    let cache = workspace_root.join(".sqlx");
    let own_caches: Vec<_> = SELF_CACHED
        .iter()
        .filter(|crate_| matches!(crate_.database, OwnDatabase::Postgres { .. }))
        .map(|crate_| workspace_root.join(crate_.dir).join(".sqlx"))
        .collect();
    let mut lent = Vec::new();
    if check {
        for own in &own_caches {
            match lend_cache_entries(own, &cache) {
                Ok(more) => lent.extend(more),
                Err(error) => {
                    return Err(match remove_files(&lent) {
                        Ok(()) => error,
                        Err(cleanup) => {
                            error.context(format!("and the loan was kept: {cleanup:#}"))
                        }
                    });
                }
            }
        }
    }

    let mut args = vec!["--workspace", "--", "--workspace"];
    for crate_ in &SELF_CACHED {
        args.extend(["--exclude", crate_.package]);
    }
    let prepared = run_sqlx_prepare(workspace_root, check, &args, None);

    let dropped = if check {
        remove_files(&lent)
    } else {
        own_caches
            .iter()
            .map(|own| cache_entries(own))
            .collect::<anyhow::Result<Vec<_>>>()
            .and_then(|entries| {
                let copies: Vec<_> = entries
                    .iter()
                    .flatten()
                    .filter_map(|entry| entry.file_name().map(|name| cache.join(name)))
                    .filter(|path| path.exists())
                    .collect();
                remove_files(&copies)
            })
    };
    match (prepared, dropped) {
        (Err(error), Err(cleanup)) => {
            Err(error.context(format!("and `.sqlx/` was left dirty: {cleanup:#}")))
        }
        (prepared, dropped) => prepared.and(dropped),
    }
}

/// The `query-*.json` files in `dir`.
#[cfg(feature = "full")]
fn cache_entries(dir: &std::path::Path) -> anyhow::Result<Vec<std::path::PathBuf>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let is_query = path.extension().is_some_and(|ext| ext == "json")
            && path
                .file_stem()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|stem| stem.starts_with("query-"));
        if is_query {
            entries.push(path);
        }
    }
    Ok(entries)
}

/// Copies every entry of `from` that `to` lacks, returning the copies so they can be removed.
#[cfg(feature = "full")]
fn lend_cache_entries(
    from: &std::path::Path,
    to: &std::path::Path,
) -> anyhow::Result<Vec<std::path::PathBuf>> {
    let mut lent = Vec::new();
    for entry in cache_entries(from)? {
        let Some(name) = entry.file_name() else {
            continue;
        };
        let copy = to.join(name);
        if copy.exists() {
            continue;
        }
        let copied = std::fs::copy(&entry, &copy);
        // Recorded before the result is read: a failed copy can leave a partial file.
        if copied.is_ok() || copy.exists() {
            lent.push(copy);
        }
        if let Err(error) = copied {
            let error = anyhow::Error::from(error);
            return Err(match remove_files(&lent) {
                Ok(()) => error,
                Err(cleanup) => error.context(format!("and the loan was kept: {cleanup:#}")),
            });
        }
    }
    Ok(lent)
}

/// Removes every file in `paths`, trying them all and returning the first failure.
#[cfg(feature = "full")]
fn remove_files(paths: &[std::path::PathBuf]) -> anyhow::Result<()> {
    let mut result = Ok(());
    for path in paths {
        let removed = std::fs::remove_file(path)
            .map_err(|error| anyhow::anyhow!("remove {}: {error}", path.display()));
        result = result.and(removed);
    }
    result
}

/// Applies a self-cached crate's migrations, which its checked queries are described against.
///
/// Read from the directory at run time, not through the crate's own `migrate`, so this applies
/// the migrations in the tree and not the ones the binary was built with. The schema and history
/// table must match that `migrate` (`<schema>._sqlx_migrations`).
#[cfg(feature = "full")]
async fn migrate_own_schema(
    url: &SecretString,
    dir: &std::path::Path,
    schema: &'static str,
) -> anyhow::Result<()> {
    let pool = tankovault_db::connect(url, tankovault_db::PoolSettings::new(1, 10)).await?;
    let mut migrator = sqlx::migrate::Migrator::new(dir).await?;
    migrator.create_schema(schema);
    migrator.dangerous_set_table_name(format!("{schema}._sqlx_migrations"));
    migrator.run(&pool).await?;
    pool.close().await;
    Ok(())
}

/// A migrated SQLite file to describe a crate's queries against, deleted after use.
#[cfg(feature = "full")]
struct ScratchSqlite {
    path: std::path::PathBuf,
    url: String,
}

#[cfg(feature = "full")]
impl ScratchSqlite {
    fn remove(self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut path = self.path.clone().into_os_string();
            path.push(suffix);
            // Best effort: a leftover file in the temp directory harms nothing.
            let _removed = std::fs::remove_file(path);
        }
    }
}

/// Creates a scratch SQLite database for `package` and runs `migrations` on it.
#[cfg(feature = "full")]
async fn scratch_sqlite(
    migrations: &std::path::Path,
    package: &str,
) -> anyhow::Result<ScratchSqlite> {
    // Unique per run: a file left by a crashed run under a reused pid, migrated by older
    // migrations, would fail this run's checksums.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "xtask-sqlx-{package}-{}-{nonce}.db",
        std::process::id()
    ));
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let pool = sqlx::SqlitePool::connect_with(options).await?;
    sqlx::migrate::Migrator::new(migrations)
        .await?
        .run(&pool)
        .await?;
    pool.close().await;
    let url = sqlite_url(&path);
    Ok(ScratchSqlite { path, url })
}

/// A `sqlite:` URL naming `path`; `SQLx` percent-decodes the filename, so `%`, `?` and `#` in a
/// temp directory's name are encoded rather than read as the query or fragment.
#[cfg(feature = "full")]
fn sqlite_url(path: &std::path::Path) -> String {
    let mut url = String::from("sqlite:");
    for c in path.display().to_string().chars() {
        match c {
            '\\' => url.push('/'),
            '%' => url.push_str("%25"),
            '?' => url.push_str("%3F"),
            '#' => url.push_str("%23"),
            c => url.push(c),
        }
    }
    url
}

#[cfg(all(test, feature = "full"))]
mod sqlite_url_tests {
    /// The review caught it: a temp directory like `/tmp/sqlx?cache` was split at the `?`, and
    /// `SQLx` refused the rest as an unknown parameter after migrating the right file.
    #[test]
    fn reserved_characters_in_the_path_are_percent_encoded() {
        assert_eq!(
            super::sqlite_url(std::path::Path::new("/tmp/sqlx?cache/50%#1.db")),
            "sqlite:/tmp/sqlx%3Fcache/50%25%231.db"
        );
        assert_eq!(
            super::sqlite_url(std::path::Path::new("/tmp/plain.db")),
            "sqlite:/tmp/plain.db"
        );
    }
}

/// Runs one `cargo sqlx prepare` in `dir`, against `database_url` instead of the inherited
/// `DATABASE_URL` when given.
#[cfg(feature = "full")]
fn run_sqlx_prepare(
    dir: &std::path::Path,
    check: bool,
    args: &[&str],
    database_url: Option<&str>,
) -> anyhow::Result<()> {
    let mut cmd = std::process::Command::new("cargo");
    cmd.current_dir(dir).arg("sqlx").arg("prepare");
    if let Some(url) = database_url {
        cmd.env("DATABASE_URL", url);
    }
    if check {
        cmd.arg("--check");
    }
    cmd.args(args);

    let status = cmd.status().map_err(|e| {
        anyhow::anyhow!(
            "failed to run `cargo sqlx prepare` ({e}); install sqlx-cli with \
             `cargo install sqlx-cli --no-default-features --features rustls,postgres,sqlite`"
        )
    })?;
    if !status.success() {
        anyhow::bail!(
            "`cargo sqlx prepare{}` failed; the offline query cache is stale — \
             run `cargo run -p xtask -- sqlx-prepare` against a migrated database (built with \
             `SQLX_OFFLINE=true` if it has no `dsr` schema yet)",
            if check { " --check" } else { "" }
        );
    }
    Ok(())
}

/// Installs `hooks/pre-commit` into `.git/hooks/pre-commit`.
///
/// An opt-in convenience, not the enforcement: `xtask openapi --check` in CI is what actually
/// catches a regenerated artefact that never got committed.
///
/// # Errors
/// When `.git/hooks` cannot be created or written.
fn install_hooks() -> anyhow::Result<()> {
    use std::fs;
    use std::path::Path;

    const MANAGED_MARKER: &str = "tankovault: managed by xtask";

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask/ has a parent directory")
        .to_path_buf();
    let git_dir = repo_root.join(".git");
    if !git_dir.exists() {
        anyhow::bail!("{} is not a git checkout", repo_root.display());
    }

    let hooks_dir = git_dir.join("hooks");
    let hook_path = hooks_dir.join("pre-commit");
    let template = include_str!("../hooks/pre-commit");

    // Never clobber a hook we did not install ourselves.
    if let Ok(existing) = fs::read_to_string(&hook_path) {
        if existing == template {
            println!("pre-commit hook is already up to date");
            return Ok(());
        }
        if !existing.contains(MANAGED_MARKER) {
            anyhow::bail!(
                "{} exists and was not installed by xtask; move it aside first",
                hook_path.display()
            );
        }
    }

    fs::create_dir_all(&hooks_dir)?;
    fs::write(&hook_path, template)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o755))?;
    }

    println!("installed {}", hook_path.display());
    Ok(())
}

/// Stack for [`run_with_deep_stack`]. Both the 3.1 → 3.0 downgrade and progenitor's generator
/// recurse once per level of schema nesting, so the depth they need scales with the document
/// instead of being bounded, and a debug build's frames are large.
#[cfg(feature = "full")]
const GENERATOR_STACK: usize = 32 * 1024 * 1024;

/// Runs `f` on a thread with a stack big enough for the generators.
///
/// The main thread's stack is a *platform* default (8 MiB on Linux, 1 MiB on Windows), so
/// `openapi` worked in CI and overflowed locally, with a bare `STATUS_STACK_OVERFLOW` and no
/// indication that the two differed. Adding a published endpoint is what pushes it over, which
/// makes this the worst possible thing to leave to chance: it fails for whoever adds the next
/// route, on their machine only, at the moment they are least expecting a toolchain problem.
#[cfg(feature = "full")]
fn run_with_deep_stack<F>(f: F) -> anyhow::Result<()>
where
    F: FnOnce() -> anyhow::Result<()> + Send + 'static,
{
    std::thread::Builder::new()
        .stack_size(GENERATOR_STACK)
        .spawn(f)?
        .join()
        .map_err(|_| anyhow::anyhow!("OpenAPI generation panicked"))?
}

/// Prepended verbatim to `crates/api-client/src/lib.rs`, ahead of `rustfmt`'s output.
///
/// The crate root a generated file cannot write for itself. Both halves earn their line:
/// `rustdoc::broken_intra_doc_links` is denied estate-wide, and every `[`Link`]` span in this
/// file arrives inside an `OpenAPI` `description` naming an item in `services/api`, so without
/// the allow, the documentation job fails on prose that was reviewed somewhere else.
/// `crates/api-client/Cargo.toml` carries the matching `missing_docs` exemption, and
/// `crates/api-client/tests/workspace_lints.rs` is what keeps that one honest. `pub mod hooks`
/// pulls in the hand-written request signer the generated `Client` carries as its inner type.
#[cfg(feature = "full")]
const CLIENT_HEADER: &str = concat!(
    "// Generated by xtask. DO NOT EDIT.\n",
    "//! The typed client for this deployment's own HTTP API, generated from `openapi.json`.\n",
    "//!\n",
    "//! Every doc comment below is an OpenAPI `description`, and each of those came from a `///`\n",
    "//! in `services/api`. That is where they are reviewed and where their links resolve; here\n",
    "//! the same text names items this crate does not contain.\n",
    "#![allow(rustdoc::broken_intra_doc_links)]\n",
    "pub mod hooks;\n",
);

/// Regenerates `openapi.json` and the typed `crates/api-client/src/lib.rs` from the api
/// service's `utoipa` schemas. With `check = true`, verifies both against disk instead of
/// writing, and fails on any difference.
#[cfg(feature = "full")]
fn openapi(check: bool) -> anyhow::Result<()> {
    let doc = tankovault_api::full_openapi();
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));

    let spec_value = serde_json::to_value(&doc)?;
    let rendered_spec = serde_json::to_string_pretty(&spec_value)?;
    let spec_path = manifest_dir.join("../openapi.json");

    let mut settings = GenerationSettings::default();
    settings.with_interface(InterfaceStyle::Builder);
    // `hooks.rs` is hand-written beside the generated file and signs each request; `Expected`
    // makes a missing `impl ClientHooks<Signer> for Client` a compile error, not a silent no-op.
    settings
        .with_inner_type(
            "crate::hooks::Signer"
                .parse()
                .map_err(|e| anyhow::anyhow!("inner type: {e}"))?,
        )
        .with_hooks(HooksMode::Expected);
    // Every generated type crosses a Dioxus prop/signal boundary, which requires `PartialEq`.
    settings.map_typespace_settings(|s| s.with_required_trait(TypespaceTrait::PartialEq));

    // Map domain IDs back to their real newtypes instead of generating generic Uuids.
    for id_type in ID_TYPES {
        settings.with_patch(
            id_type,
            TypePatch::default()
                .with_derive("Copy")
                .with_derive("Eq")
                .with_derive("Hash")
                .with_derive("PartialEq"),
        );
    }

    // progenitor rides on the `openapiv3` crate, which only understands OpenAPI 3.0, so the
    // 3.1 document is downgraded first; `x-rust-type` hints then steer domain newtypes.
    let mut spec_json = spec_value.clone();
    downgrade_to_3_0(&mut spec_json);
    inject_rust_types(&mut spec_json);
    drop_alternative_accepted(&mut spec_json);

    let spec: openapiv3::OpenAPI = serde_json::from_value(spec_json)
        .map_err(|e| anyhow::anyhow!("Failed to parse OpenAPI for progenitor: {e}"))?;

    let tokens = Generator::build(&settings, &spec)?
        .generate_sdk()
        .into_stream();
    // Piped through rustfmt here (not excluded via `rustfmt.toml`'s nightly-only `ignore`) so
    // `cargo fmt --check` and `xtask openapi --check` agree on one canonical form.
    let rendered_client = CLIENT_HEADER.to_owned()
        + &rustfmt(&progenitor_impl::space_out_items(tokens.to_string())?)?;
    let client_path = manifest_dir.join("../crates/api-client/src/lib.rs");

    let artifacts = [(spec_path, rendered_spec), (client_path, rendered_client)];

    if check {
        for (path, rendered) in &artifacts {
            let current = std::fs::read_to_string(path).unwrap_or_default();
            if &current != rendered {
                anyhow::bail!(
                    "{} is out of date; run `cargo run -p xtask -- openapi`",
                    path.display()
                );
            }
        }
        println!("OpenAPI artifacts are up to date");
        return Ok(());
    }

    for (path, rendered) in &artifacts {
        std::fs::write(path, rendered)?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// Formats `src` with the toolchain's `rustfmt` over stdio.
///
/// Must match `cargo fmt`'s output exactly, or `xtask openapi --check` and `cargo fmt --check`
/// would disagree on the same file.
///
/// `newline_style=Unix` is what makes that true off Linux, and it is not redundant with the
/// `eol=lf` this artefact carries in `.gitattributes`: that governs the checkout, this governs
/// the bytes we render to compare against it. rustfmt's default is `Auto`, which takes the style
/// of the first line ending it sees and falls back to the *platform* default when there is none,
/// and there is none here, because the input is one line of `TokenStream::to_string()`. So on
/// Windows rustfmt emitted CRLF, `--check` compared it against an LF file and failed, and the
/// remedy it printed ("run `cargo run -p xtask -- openapi`") wrote the CRLF file back and left
/// the gate failing with an empty `git diff`.
///
/// `cargo fmt` is deliberately left on `Auto` (`rustfmt.toml` sets nothing): forcing Unix there
/// would fail `cargo fmt --check` on every hand-written `.rs` file in a CRLF working copy. It
/// agrees with this function because the artefact is stored LF, so `Auto` detects LF and keeps it.
#[cfg(feature = "full")]
fn rustfmt(src: &str) -> anyhow::Result<String> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let mut child = Command::new("rustfmt")
        .args([
            "--edition",
            "2024",
            "--emit",
            "stdout",
            "--quiet",
            "--config",
            "newline_style=Unix",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| anyhow::anyhow!("failed to run rustfmt (is the component installed?): {e}"))?;

    child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("rustfmt stdin was not piped"))?
        .write_all(src.as_bytes())?;

    let out = child.wait_with_output()?;
    if !out.status.success() {
        anyhow::bail!("rustfmt exited with {}", out.status);
    }
    Ok(String::from_utf8(out.stdout)?)
}

/// The domain typed-id newtypes. Shared by the `TypePatch`es in [`openapi`] and the
/// `x-rust-type` hints below, so the two lists cannot drift apart.
#[cfg(feature = "full")]
const ID_TYPES: [&str; 10] = [
    "SeriesId",
    "ChapterId",
    "ProviderId",
    "ScanRunId",
    "ScanTaskId",
    "SeriesSourceId",
    "TagId",
    "UserId",
    "AuthorId",
    "NotificationId",
];

/// Domain enums re-mapped to their canonical Rust definitions on the frontend.
///
/// `Permission` and `Feature` are absent on purpose: both are `#[non_exhaustive]`, and mapping
/// them would make the client reject a response naming a capability this build lacks. The
/// frontend keeps them as wire strings instead.
#[cfg(feature = "full")]
const ENUM_TYPES: [&str; 7] = [
    "ContentType",
    "SeriesStatus",
    "WatchStatus",
    "RunState",
    "ScanMode",
    "Politeness",
    "AccountStatus",
];

/// Injects `x-rust-type` into the id and enum schema components so `progenitor` emits our
/// domain newtypes/enums instead of freshly generated stand-ins.
#[cfg(feature = "full")]
fn inject_rust_types(value: &mut serde_json::Value) {
    let Some(map) = value
        .pointer_mut("/components/schemas")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    for name in ID_TYPES.iter().chain(ENUM_TYPES.iter()) {
        if let Some(schema) = map
            .get_mut(*name)
            .and_then(serde_json::Value::as_object_mut)
        {
            schema.insert(
                "x-rust-type".to_string(),
                serde_json::json!(format!("tankovault_domain::{name}")),
            );
        }
    }
}

/// Replaces `oneOf: [{"type": "null"}, X]` with `X`, so a nullable schema reference survives as
/// one schema instead of as a union.
///
/// `utoipa` publishes `Option<T>` of a schema type as that two-member union. Carried into the 3.0
/// document verbatim, `progenitor` renders it as an untagged
/// `Variant0(serde_json::Value) | Variant1(T)`, and serde tries untagged arms in declaration
/// order, so `Variant0`, which accepts *any* JSON including the object `Variant1` was meant to
/// hold, makes `Variant1` unreachable. Every such field then reads as absent at runtime, which is
/// how the console's managed-preset pill and the watchlist's Continue column silently vanished.
///
/// Dropping the null arm is not a loss of nullability: the field is absent from its schema's
/// `required` list, which is what makes `progenitor` emit `Option<T>` in the first place. What it
/// costs is the ability to *send* an explicit `null` (the generated struct omits a `None` field
/// instead), so a request shape that needs `null` and absent to differ needs its own schema
/// (`tankovault_domain::PolitenessInput` is the one that did).
///
/// Loops instead of collapsing once: a nested `Option<Option<T>>` merges an inner union into the
/// same map, and leaving it for the next pass would break [`downgrade_to_3_0`]'s idempotence,
/// which `openapi --check` depends on.
#[cfg(feature = "full")]
fn collapse_nullable_union(map: &mut serde_json::Map<String, serde_json::Value>) {
    let null_schema = serde_json::json!({ "type": "null" });
    while let Some(serde_json::Value::Array(members)) = map.get("oneOf").cloned() {
        if members.len() != 2 || !members.contains(&null_schema) {
            return;
        }
        let Some(serde_json::Value::Object(fields)) =
            members.into_iter().find(|member| *member != null_schema)
        else {
            return;
        };
        map.remove("oneOf");
        for (key, value) in fields {
            map.insert(key, value);
        }
    }
}

/// Keywords a 3.0 consumer may read beside a `$ref`. Both are annotations only: a generator that
/// ignores them loses documentation, never a type.
#[cfg(feature = "full")]
const REFERENCE_ANNOTATIONS: [&str; 3] = ["$ref", "description", "summary"];

/// Moves a `$ref` that carries schema keywords beside it into a single-member `allOf`, so those
/// keywords survive the downgrade.
///
/// `OpenAPI` 3.1 lets a `$ref` have siblings, and utoipa 6 publishes a defaulted field of a
/// schema type that way: `{"$ref": "…/ChannelPrefs", "default": {…}}`. In 3.0 every sibling of
/// a `$ref` is ignored, and `typify` follows that rule, so the `default` vanishes, the field falls
/// out of `required` with nothing to fill it, and the generated client turns
/// `NotificationPrefs::channels` (and three more) into `Option<_>`. Wrapping the reference keeps
/// the keywords on a schema that 3.0 does read, which is the shape 3.0 expects.
///
/// A reference with only annotation siblings ([`REFERENCE_ANNOTATIONS`]) is left alone: that is
/// what [`collapse_nullable_union`] produces for every nullable reference, and wrapping it would
/// change nothing but the document's shape.
#[cfg(feature = "full")]
fn wrap_annotated_reference(map: &mut serde_json::Map<String, serde_json::Value>) {
    if !map.contains_key("$ref")
        || map
            .keys()
            .all(|key| REFERENCE_ANNOTATIONS.contains(&key.as_str()))
    {
        return;
    }
    if let Some(reference) = map.remove("$ref") {
        map.insert(
            "allOf".to_owned(),
            serde_json::json!([{ "$ref": reference }]),
        );
    }
}

/// Drops a `202` from every operation that documents another success status too, in the copy
/// the client is generated from; `openapi.json` keeps both.
///
/// progenitor generates one success type per operation and panics on two. The operations that
/// document both answer `202` only behind a feature flag (an erasure run as a background job), so
/// the client keeps the status the flag-off path answers, and the frontend reads a `202` body
/// from the unexpected-response error.
#[cfg(feature = "full")]
fn drop_alternative_accepted(spec: &mut serde_json::Value) {
    let Some(paths) = spec
        .get_mut("paths")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    for item in paths.values_mut() {
        let Some(item) = item.as_object_mut() else {
            continue;
        };
        for operation in item.values_mut() {
            let Some(responses) = operation
                .get_mut("responses")
                .and_then(serde_json::Value::as_object_mut)
            else {
                continue;
            };
            let other_success = responses
                .keys()
                .any(|code| code.starts_with('2') && code != "202");
            if other_success {
                responses.remove("202");
            }
        }
    }
}

/// Downgrades `OpenAPI` 3.1.0 (what utoipa publishes) to 3.0.3 (openapiv3 crate requirement).
/// This handles the `type: [string, null]` -> `type: string, nullable: true` conversion
/// and changes the version string.
#[cfg(feature = "full")]
fn downgrade_to_3_0(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(v) = map.get_mut("openapi")
                && v == "3.1.0"
            {
                *v = serde_json::json!("3.0.3");
            }

            collapse_nullable_union(map);
            wrap_annotated_reference(map);

            // Handle 'type' which can be a string or an array in 3.1
            if let Some(type_val) = map.remove("type") {
                match type_val {
                    serde_json::Value::String(s) => {
                        if s == "null" {
                            map.insert("nullable".to_string(), serde_json::json!(true));
                        } else {
                            map.insert("type".to_string(), serde_json::Value::String(s));
                        }
                    }
                    serde_json::Value::Array(types) => {
                        if types.len() == 2 && types.contains(&serde_json::json!("null")) {
                            let other_type = types
                                .iter()
                                .find(|t| *t != &serde_json::json!("null"))
                                .cloned();
                            if let Some(t) = other_type {
                                map.insert("type".to_string(), t);
                                map.insert("nullable".to_string(), serde_json::json!(true));
                            }
                        } else if !types.is_empty() {
                            // Pick the first non-null type if possible
                            let first_type = types
                                .iter()
                                .find(|t| *t != &serde_json::json!("null"))
                                .or_else(|| types.first());
                            if let Some(t) = first_type {
                                if t == "null" {
                                    map.insert("nullable".to_string(), serde_json::json!(true));
                                } else {
                                    map.insert("type".to_string(), t.clone());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            // Also handle 'examples' -> 'example' (OpenAPI 3.0 vs 3.1)
            if let Some(serde_json::Value::Array(arr)) = map.remove("examples")
                && !arr.is_empty()
            {
                map.insert("example".to_string(), arr[0].clone());
            }

            for v in map.values_mut() {
                downgrade_to_3_0(v);
            }
        }
        serde_json::Value::Array(items) => {
            for v in items {
                downgrade_to_3_0(v);
            }
        }
        _ => {}
    }
}

/// Drops the whole schema and re-migrates from scratch. Refuses to run unless
/// `TANKOVAULT_CONFIRM_RESET=1` is set, so it cannot wipe a database by accident
/// (e.g. a mis-pointed `DATABASE_URL` in a shell that also targets staging).
#[cfg(feature = "full")]
async fn reset(pool: &tankovault_db::PgPool) -> anyhow::Result<()> {
    if std::env::var("TANKOVAULT_CONFIRM_RESET").as_deref() != Ok("1") {
        anyhow::bail!(
            "refusing to reset: this DROPs the public schema and destroys all data. \
             Re-run with TANKOVAULT_CONFIRM_RESET=1 to confirm."
        );
    }
    tankovault_db::reset(pool).await?;
    println!("database reset: schema dropped and migrations re-applied");
    Ok(())
}

#[cfg(feature = "full")]
async fn seed(pool: &tankovault_db::PgPool) -> anyhow::Result<()> {
    // Same implementation the shipped `bootstrap` image runs (`services/bootstrap`), so the
    // permission set a developer's admin gets cannot drift from a deployment's. What differs is
    // deliberate and local to here: the password may be defaulted, and it is echoed.
    let password = SecretString::from(
        std::env::var("TANKOVAULT_SEED_ADMIN_PASSWORD")
            .unwrap_or_else(|_| "changeme12345".to_owned()),
    );
    // Must match the API's configured pepper, or the seeded admin could never log in.
    let pepper = SecretSlice::from(
        std::env::var("TANKOVAULT_AUTH__PASSWORD_PEPPER")
            .unwrap_or_default()
            .into_bytes(),
    );
    let seed = tankovault_bootstrap::AdminSeed {
        email: "admin@tankovault.local",
        username: "admin",
        password: &password,
        pepper: &pepper,
    };
    let report = tankovault_bootstrap::seed_admin(pool, &seed).await?;
    match report.outcome {
        // Printed on purpose: this command's whole output is the account you can log in
        // with, on a local database, so `expose_secret` here is deliberate.
        tankovault_bootstrap::AdminOutcome::Created {
            username,
            super_user,
        } => println!(
            "seeded admin user {username} with all {} permissions{} (password: {})",
            tankovault_domain::Permission::grantable().len(),
            if super_user { " and super user" } else { "" },
            password.expose_secret(),
        ),
        tankovault_bootstrap::AdminOutcome::AlreadyPresent => {
            println!("admin user already present; skipping");
        }
    }
    if let Some(owner) = report.promoted_owner {
        println!("no super user existed; promoted {owner}");
    }

    let report = tankovault_bootstrap::seed_providers(pool).await?;
    for (slug, outcome) in &report.providers {
        println!("provider '{slug}': {}", outcome.as_str());
    }
    for slug in &report.retired {
        println!("preset '{slug}' is no longer shipped; providers using it are untouched");
    }

    Ok(())
}

/// The workspace root, derived from this crate's manifest directory (`xtask` sits directly
/// under it), so this works regardless of the shell's current directory.
fn workspace_root() -> &'static std::path::Path {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits directly under the workspace root")
}

// Gated with the code it covers: every property here is about the OpenAPI 3.1 → 3.0 downgrade.
#[cfg(all(test, feature = "full"))]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    /// Runs the rewriter over `value` and hands back the result, so a test reads as one
    /// expression instead of three lines of `let mut`.
    fn downgraded(value: serde_json::Value) -> serde_json::Value {
        let mut value = value;
        downgrade_to_3_0(&mut value);
        value
    }

    /// JSON of bounded depth, biased towards the keys the rewriter actually reacts to.
    ///
    /// A uniform generator would essentially never produce a `type` or `examples` key, so the
    /// properties below would only ever exercise the pass-through path.
    fn any_document() -> impl Strategy<Value = serde_json::Value> {
        // `type` gets its own strategy instead of falling out of the recursive generator: a
        // non-string `type` (e.g. `[null]`) is invalid OpenAPI the converter isn't idempotent
        // on (see `a_non_string_type_member_is_not_idempotent`), so this must stay well-formed.
        let type_token = prop::sample::select(vec![
            "string", "integer", "boolean", "null", "object", "array",
        ]);
        let leaf = prop::sample::select(vec![
            "string", "integer", "boolean", "null", "object", "3.1.0", "3.0.3", "x", "",
        ])
        .prop_map(serde_json::Value::from);
        // Deliberately without `type`: it is added from `type_token` below.
        let key = prop::sample::select(vec![
            "examples".to_owned(),
            "openapi".to_owned(),
            "properties".to_owned(),
            "items".to_owned(),
            "description".to_owned(),
        ]);
        leaf.prop_recursive(4, 24, 4, move |inner| {
            let well_formed_type = prop_oneof![
                type_token.clone().prop_map(serde_json::Value::from),
                prop::collection::vec(type_token.clone(), 0..4).prop_map(serde_json::Value::from),
            ];
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..4).prop_map(serde_json::Value::from),
                (
                    prop::collection::hash_map(key.clone(), inner, 0..4),
                    prop::option::of(well_formed_type),
                )
                    .prop_map(|(entries, type_value)| {
                        let mut map: serde_json::Map<_, _> = entries.into_iter().collect();
                        if let Some(type_value) = type_value {
                            map.insert("type".to_owned(), type_value);
                        }
                        serde_json::Value::from(map)
                    }),
            ]
        })
    }

    #[test]
    fn the_document_version_is_rewritten() {
        assert_eq!(
            downgraded(json!({ "openapi": "3.1.0" }))["openapi"],
            "3.0.3"
        );
        // Any other version is left alone, so a future utoipa emitting 3.2 fails visibly
        // instead of being silently mislabelled as converted.
        assert_eq!(
            downgraded(json!({ "openapi": "3.0.3" }))["openapi"],
            "3.0.3"
        );
    }

    /// A nullable `$ref` must reach `progenitor` as one schema, not as a union.
    ///
    /// Left as `oneOf: [null, $ref]` it became an untagged enum whose first arm is a bare
    /// `serde_json::Value`; serde matches untagged arms in order, so the typed arm was
    /// unreachable and 23 fields (`preset_link`, `next_unread`, `because_series_id` among them)
    /// read as absent on every response that carried them.
    #[test]
    fn a_nullable_reference_collapses_onto_the_referenced_schema() {
        let out = downgraded(json!({
            "oneOf": [
                { "type": "null" },
                { "$ref": "#/components/schemas/PresetLink", "description": "how it relates" },
            ],
        }));
        assert_eq!(out["$ref"], "#/components/schemas/PresetLink");
        assert_eq!(out["description"], "how it relates");
        assert!(out.get("oneOf").is_none());
    }

    /// Only the two-member nullable union is the generator's `Option<T>`; a real union of
    /// alternatives has to arrive intact, or a genuine `oneOf` loses an arm.
    #[test]
    fn a_union_that_is_not_a_nullable_reference_is_left_alone() {
        // The null arm of a wider union is still rewritten in place (`nullable: true`), but the
        // union itself must keep all three arms instead of collapsing onto one of them.
        let three = downgraded(json!({
            "oneOf": [{ "type": "null" }, { "type": "string" }, { "type": "integer" }],
        }));
        assert_eq!(three["oneOf"].as_array().map(Vec::len), Some(3));
        assert_eq!(three["oneOf"][0]["nullable"], true);

        let no_null = json!({ "oneOf": [{ "type": "string" }, { "type": "integer" }] });
        assert_eq!(downgraded(no_null.clone())["oneOf"], no_null["oneOf"]);
    }

    /// A defaulted reference must keep its `default` where a 3.0 reader looks for it.
    ///
    /// utoipa 6 publishes it as a `$ref` with siblings; carried over verbatim, `typify` ignored
    /// the `default` and four `NotificationPrefs` fields became `Option<_>` in the client.
    #[test]
    fn a_reference_with_a_default_is_wrapped_so_the_default_survives() {
        let out = downgraded(json!({
            "$ref": "#/components/schemas/ChannelPrefs",
            "default": { "in_app": true },
            "description": "where it goes",
        }));
        assert_eq!(
            out,
            json!({
                "allOf": [{ "$ref": "#/components/schemas/ChannelPrefs" }],
                "default": { "in_app": true },
                "description": "where it goes",
            })
        );
    }

    /// Annotation-only siblings are what every collapsed nullable reference carries; wrapping
    /// those would reshape the document for no change in meaning.
    #[test]
    fn a_reference_with_only_annotations_is_left_alone() {
        let annotated = json!({
            "$ref": "#/components/schemas/PresetLink",
            "description": "how it relates",
        });
        assert_eq!(downgraded(annotated.clone()), annotated);
    }

    /// The collapsed member is itself downgraded, not spliced in raw: it arrives in the same
    /// pass that rewrites `type`, so a nullable union of a nullable type must come out converted.
    #[test]
    fn the_collapsed_member_is_downgraded_too() {
        let out = downgraded(json!({
            "oneOf": [{ "type": "null" }, { "type": ["string", "null"] }],
        }));
        assert_eq!(out["type"], "string");
        assert_eq!(out["nullable"], true);
    }

    #[test]
    fn a_nullable_union_becomes_a_type_plus_a_nullable_flag() {
        // The conversion this function exists for; getting it wrong makes every optional field
        // on the generated client either non-optional or untyped.
        let out = downgraded(json!({ "type": ["string", "null"] }));
        assert_eq!(out["type"], "string");
        assert_eq!(out["nullable"], true);
    }

    #[test]
    fn a_plain_type_is_left_exactly_as_it_was() {
        let out = downgraded(json!({ "type": "string", "description": "a title" }));
        assert_eq!(out, json!({ "type": "string", "description": "a title" }));
    }

    #[test]
    fn a_bare_null_type_becomes_a_nullable_flag_with_no_type_at_all() {
        assert_eq!(
            downgraded(json!({ "type": "null" })),
            json!({ "nullable": true })
        );
    }

    /// Pins a **lossy** conversion: a union of three-plus types collapses to the first
    /// non-null one, silently discarding the rest. Deliberate, not a bug fix waiting to happen.
    #[test]
    fn a_wider_union_collapses_to_its_first_type_and_silently_loses_the_rest() {
        let out = downgraded(json!({ "type": ["string", "integer", "boolean"] }));
        assert_eq!(out["type"], "string");
        assert!(
            out.get("nullable").is_none(),
            "a union with no null member must not be marked nullable"
        );
    }

    /// A second lossy edge: a `type` that is neither a string nor an array is **dropped**,
    /// because it is removed from the map before the match and no arm puts it back.
    #[test]
    fn a_type_that_is_neither_a_string_nor_an_array_is_dropped() {
        assert_eq!(downgraded(json!({ "type": 42 })), json!({}));
    }

    /// Found by the idempotence property below; pinned, not fixed.
    ///
    /// The "pick the first non-null type" branch inserts whatever it found without checking
    /// it's a string, so a non-string member survives one pass and is dropped by a second:
    /// `downgrade(downgrade(v))` != `downgrade(v)`. No impact today (`utoipa` never emits this
    /// shape and the converter runs once per document), but it is live the moment anything
    /// runs it twice or feeds it a hand-edited spec.
    #[test]
    fn a_non_string_type_member_is_not_idempotent() {
        for malformed in [json!({ "type": [null] }), json!({ "type": [false] })] {
            let once = downgraded(malformed);
            assert!(
                !once["type"].is_string(),
                "the first pass kept a non-string type: {once}"
            );
            assert_eq!(
                downgraded(once),
                json!({}),
                "a second pass drops what the first kept"
            );
        }
    }

    #[test]
    fn the_examples_array_collapses_to_its_first_entry() {
        let out = downgraded(json!({ "examples": ["first", "second"] }));
        assert_eq!(out["example"], "first");
        assert!(out.get("examples").is_none());
        // An empty array yields neither key instead of `example: null`.
        assert_eq!(downgraded(json!({ "examples": [] })), json!({}));
    }

    /// **rustfmt must emit LF whatever the host does.**
    ///
    /// Its `newline_style` default is `Auto`, which adopts the first line ending it sees and
    /// falls back to the *platform* default when the input has none, and the input here is one
    /// line of `TokenStream::to_string()`. So on Windows this returned CRLF, `openapi --check`
    /// compared it against the LF artefact and failed on a clean checkout, and the remedy it
    /// printed rewrote the file in CRLF and left the gate red with an empty `git diff`. That made
    /// `xtask ci` (this repository's definition of done) unpassable on the platform
    /// `.gitattributes` says it is developed on.
    ///
    /// The `eol=lf` on the artefact governs the checkout; this governs what is rendered to
    /// compare against it. Both halves are needed and neither implies the other.
    #[test]
    fn rustfmt_emits_lf_whatever_the_host_does() {
        let out = rustfmt("fn a ( ) { }\nfn b ( ) { }\n").expect("rustfmt should be installed");
        assert!(out.contains('\n'), "expected a multi-line result: {out:?}");
        assert!(!out.contains('\r'), "rustfmt emitted a CR: {out:?}");
    }

    #[test]
    fn the_rewrite_reaches_schemas_nested_in_objects_and_arrays() {
        let out = downgraded(json!({
            "components": { "schemas": { "S": { "properties": {
                "a": { "type": ["string", "null"] },
            } } } },
            "anyOf": [{ "type": ["integer", "null"] }],
        }));
        assert_eq!(
            out["components"]["schemas"]["S"]["properties"]["a"]["nullable"],
            true
        );
        assert_eq!(out["anyOf"][0]["type"], "integer");
        assert_eq!(out["anyOf"][0]["nullable"], true);
    }

    proptest! {
        /// Idempotence: `openapi --check` diffs a freshly generated artifact against the
        /// committed one through this same function, so non-idempotence would let the two
        /// silently drift apart with nothing else noticing.
        #[test]
        fn the_downgrade_is_idempotent(document in any_document()) {
            let once = downgraded(document);
            let twice = downgraded(once.clone());
            prop_assert_eq!(once, twice);
        }

        /// The rewriter touches only `openapi`, `type`, `examples` and `oneOf`; everything else
        /// must arrive at `progenitor` byte-identical.
        #[test]
        fn keys_the_rewriter_does_not_own_pass_through_unchanged(
            key in "[a-z$][a-zA-Z0-9_-]{0,10}",
            value in prop::sample::select(vec![
                json!("text"), json!(7), json!(true), json!(null),
                json!(["a", "b"]), json!({ "nested": "value" }),
            ]),
        ) {
            prop_assume!(!["type", "examples", "openapi", "oneOf"].contains(&key.as_str()));
            let document = json!({ key.clone(): value.clone() });
            prop_assert_eq!(downgraded(document.clone()), document);
        }
    }
}

#[cfg(all(test, feature = "full"))]
mod sqlx_cache_tests {
    use super::{cache_entries, lend_cache_entries, remove_files};

    /// Lending used not to exist: the workspace check compiled `dsr-store-pg` as a dependency and
    /// reported its queries missing from `.sqlx/`. Taking the loan back must leave the workspace's
    /// own entries alone, including one both caches hold.
    #[test]
    fn a_loan_returns_the_cache_to_what_it_was() -> anyhow::Result<()> {
        let root = std::env::temp_dir().join(format!("xtask-sqlx-cache-{}", std::process::id()));
        let (store, workspace) = (root.join("store"), root.join("workspace"));
        std::fs::create_dir_all(&store)?;
        std::fs::create_dir_all(&workspace)?;
        std::fs::write(store.join("query-shared.json"), "store")?;
        std::fs::write(store.join("query-engine.json"), "store")?;
        std::fs::write(store.join("notes.json"), "store")?;
        std::fs::write(workspace.join("query-shared.json"), "workspace")?;

        let lent = lend_cache_entries(&store, &workspace)?;
        assert_eq!(lent, [workspace.join("query-engine.json")]);
        assert!(workspace.join("query-engine.json").exists());

        remove_files(&lent)?;
        assert_eq!(
            cache_entries(&workspace)?,
            [workspace.join("query-shared.json")]
        );
        assert_eq!(
            std::fs::read_to_string(workspace.join("query-shared.json"))?,
            "workspace"
        );
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }
}
