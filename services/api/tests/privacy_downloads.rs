//! Downloading a personal-data export: the ticket, the stream it buys, and what neither may leak.
//!
//! Every export here is produced by the real privacy worker, over the real sections.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read as _, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use serde_json::Value;
use tankovault_api_test_support::{TestApp, TestConfig, test_privacy};
use tankovault_config::PrivacyConfig;
use tankovault_db::repo::users::mfa::StepUpMethod;
use tankovault_domain::{AccountStatus, Feature, Permission, UserId};
use tankovault_privacy::engine::Engine;
use tankovault_service::CancellationToken;
use tankovault_test_support::privacy_fixture::{self, FORMER_EXPORT, normalise};
use tracing_subscriber::fmt::format::FmtSpan;
use uuid::Uuid;

/// An API and a privacy worker over one database and one blob root.
struct Setup {
    app: TestApp,
    root: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Setup {
    async fn new() -> Self {
        let root = std::env::temp_dir().join(format!("tv-downloads-{}", Uuid::now_v7()));
        let app = TestApp::spawn_with(
            TestConfig::new()
                .without_rate_limiting()
                .with_features_enabled(&[Feature::PrivacyAsyncExport])
                .with_export_blob_root(&root),
        )
        .await;
        Self { app, root }
    }

    fn worker(&self) -> PrivacyConfig {
        let mut cfg = test_privacy(&self.root);
        // Small enough that the fixture spans several volumes.
        cfg.host.part_rows = 1;
        cfg.host.part_bytes = 64;
        cfg.archive.volume_max_bytes = 256;
        cfg
    }

    /// Runs a worker until `job` is neither queued nor running, and its delivery is done.
    async fn run_worker(&self, cfg: &PrivacyConfig, owner: &Caller, job: &str) -> Value {
        let stop = CancellationToken::new();
        let engine = Engine::new(
            cfg,
            &self.app.db.pool,
            None,
            None,
            self.app.audit.clone(),
            &stop,
        )
        .expect("the engine");
        let running = tokio::spawn(Box::pin(engine.run(stop.clone())));
        let view = tokio::time::timeout(Duration::from_secs(90), async {
            loop {
                let view = self.view(owner, job).await;
                let status = view["status"].as_str().unwrap_or_default();
                if status == "succeeded" && self.notified(owner).await {
                    break view;
                }
                assert_ne!(status, "failed", "{view}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the export finishes in time");
        stop.cancel();
        running.await.expect("join").expect("the worker stops");
        view
    }

    async fn view(&self, caller: &Caller, job: &str) -> Value {
        let path = format!("/v1/privacy/requests/{job}");
        let (status, view) = self
            .app
            .call("GET", &path, Some(&caller.bearer), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{view}");
        view
    }

    async fn notified(&self, caller: &Caller) -> bool {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM notifications \
             WHERE user_id = $1 AND kind = 'privacy_export_ready')",
        )
        .bind(caller.user.as_uuid())
        .fetch_one(&self.app.db.pool)
        .await
        .expect("read notifications")
    }

    async fn caller(&self, user: UserId) -> Caller {
        Caller {
            user,
            bearer: self.app.bearer(user),
            grant: self.app.step_up(user, StepUpMethod::Totp).await,
        }
    }

    async fn seed(&self, name: &str) -> Caller {
        let user = self.app.seed_user(name, &[], AccountStatus::Active).await;
        self.app.seed_totp(user).await;
        self.caller(user).await
    }

    async fn start(&self, caller: &Caller) -> String {
        let (status, job) = self.elevated(caller, "POST", "/v1/privacy/exports").await;
        assert_eq!(status, StatusCode::CREATED, "{job}");
        job["request"]["id"].as_str().expect("job id").to_owned()
    }

    /// An account with a finished export.
    async fn exported(&self, name: &str) -> (Caller, String) {
        let caller = self.seed(name).await;
        let job = self.start(&caller).await;
        self.run_worker(&self.worker(), &caller, &job).await;
        (caller, job)
    }

    async fn elevated(&self, caller: &Caller, method: &str, path: &str) -> (StatusCode, Value) {
        self.app
            .call_elevated(
                method,
                path,
                Some(&caller.bearer),
                Some(&caller.grant),
                None,
            )
            .await
    }

    async fn mint(&self, caller: &Caller, job: &str, volume: u32) -> (StatusCode, Value) {
        let path = format!("/v1/privacy/requests/{job}/volumes/{volume}/tickets");
        self.elevated(caller, "POST", &path).await
    }

    async fn ticket(&self, caller: &Caller, job: &str, volume: u32) -> String {
        let (status, body) = self.mint(caller, job, volume).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body["ticket"].as_str().expect("ticket").to_owned()
    }

    /// Redeems `ticket` with no session at all, as a browser's download does.
    async fn redeem(&self, ticket: &str) -> (StatusCode, HeaderMap, Result<Vec<u8>, axum::Error>) {
        self.redeem_accepting(ticket, "identity").await
    }

    async fn redeem_accepting(
        &self,
        ticket: &str,
        encoding: &str,
    ) -> (StatusCode, HeaderMap, Result<Vec<u8>, axum::Error>) {
        let request = Request::get(format!("/v1/privacy/downloads/{ticket}"))
            .header("accept-encoding", encoding)
            .body(Body::empty())
            .expect("request");
        let response = self.app.request(request).await;
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, usize::MAX).await;
        (parts.status, parts.headers, bytes.map(|b| b.to_vec()))
    }

    /// Redeems `ticket` with a `Range` header.
    async fn redeem_range(
        &self,
        ticket: &str,
        range: &str,
    ) -> (StatusCode, HeaderMap, Result<Vec<u8>, axum::Error>) {
        let request = Request::get(format!("/v1/privacy/downloads/{ticket}"))
            .header("accept-encoding", "identity")
            .header("range", range)
            .body(Body::empty())
            .expect("request");
        let response = self.app.request(request).await;
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, usize::MAX).await;
        (parts.status, parts.headers, bytes.map(|b| b.to_vec()))
    }

    /// Downloads remaining on volume 1 of `job`.
    async fn remaining(&self, caller: &Caller, job: &str) -> u64 {
        self.view(caller, job).await["volumes"][0]["downloads_left"]
            .as_u64()
            .expect("downloads")
    }

    /// Where volume 1 of `job` is stored on disk.
    async fn volume_path(&self, job: &str) -> PathBuf {
        let key: String = sqlx::query_scalar(
            "SELECT blob_key FROM tabula.artifacts WHERE job_id = $1 AND volume = 1",
        )
        .bind(Uuid::parse_str(job).expect("job id"))
        .fetch_one(&self.app.db.pool)
        .await
        .expect("read the blob key");
        // The store fans keys out under a hashed two-hex-digit prefix.
        key.split('/').fold(
            self.root.join(tabula_core::KeyFanout::bucket(&key)),
            |path, s| path.join(s),
        )
    }

    /// The stored status, which outlives the account that could read it.
    async fn job_status(&self, job: &str) -> String {
        sqlx::query_scalar("SELECT status FROM tabula.jobs WHERE id = $1")
            .bind(Uuid::parse_str(job).expect("job id"))
            .fetch_one(&self.app.db.pool)
            .await
            .expect("read the status")
    }

    async fn sql(&self, sql: &'static str) -> u64 {
        sqlx::query(sql)
            .execute(&self.app.db.pool)
            .await
            .expect("run sql")
            .rows_affected()
    }

    fn sealed_files(&self) -> Vec<PathBuf> {
        fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("read dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.to_string_lossy().ends_with(".zip.enc") {
                    out.push(path);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }
}

struct Caller {
    user: UserId,
    bearer: String,
    grant: String,
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes).into()
}

fn hex(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(bytes)
}

/// Every entry of the archive, by path.
fn unzip(bytes: Vec<u8>) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("a readable ZIP");
    (0..archive.len())
        .map(|i| {
            let mut entry = archive.by_index(i).expect("entry");
            let mut content = Vec::new();
            entry.read_to_end(&mut content).expect("entry content");
            (entry.name().expect("entry name").to_string(), content)
        })
        .collect()
}

/// Pins a replayed ticket: a URL is kept in history and proxy logs, so a second use must find
/// nothing.
#[tokio::test]
async fn a_ticket_works_exactly_once() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("once").await;
    let before = setup.view(&owner, &job).await["volumes"][0]["downloads_left"]
        .as_u64()
        .expect("downloads");
    let ticket = setup.ticket(&owner, &job, 1).await;

    let (status, _, body) = setup.redeem(&ticket).await;
    assert_eq!(status, StatusCode::OK);
    unzip(body.expect("the whole body"));

    let (status, _, _) = setup.redeem(&ticket).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let after = &setup.view(&owner, &job).await["volumes"][0]["downloads_left"];
    assert_eq!(after.as_u64(), Some(before - 1));
    assert!(
        setup
            .app
            .audit
            .events()
            .iter()
            .any(|e| e.action == "account.export.downloaded")
    );
}

/// Pins a double redemption: two requests with one ticket at the same moment must not both be
/// served.
#[tokio::test]
async fn concurrent_redemptions_of_one_ticket_serve_one() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("race").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (a, b, c) = tokio::join!(
        setup.redeem(&ticket),
        setup.redeem(&ticket),
        setup.redeem(&ticket)
    );
    let served = [a.0, b.0, c.0]
        .into_iter()
        .filter(|status| *status == StatusCode::OK)
        .count();
    assert_eq!(served, 1);
}

/// Pins a link preview or scanner spending the ticket before its owner does.
#[tokio::test]
async fn head_does_not_spend_the_ticket() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("head").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let request = Request::head(format!("/v1/privacy/downloads/{ticket}"))
        .body(Body::empty())
        .expect("request");
    let response = setup.app.request(request).await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::OK);
}

/// Pins a stale ticket: one read out of a log later must be worth nothing.
#[tokio::test]
async fn an_expired_ticket_is_not_found() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("expired").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let aged = setup
        .sql("UPDATE tabula.download_tickets SET expires_at = now() - interval '1 second'")
        .await;
    assert_eq!(aged, 1);
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::NOT_FOUND);
}

/// Pins a widened ticket: one minted for volume 1 delivers volume 1 and no other.
#[tokio::test]
async fn a_ticket_for_volume_1_cannot_fetch_volume_2() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("bound").await;
    let view = setup.view(&owner, &job).await;
    let volumes = view["volumes"].as_array().expect("volumes");
    assert!(volumes.len() >= 2, "the fixture must span volumes: {view}");
    let ticket = setup.ticket(&owner, &job, 1).await;

    for suffix in ["/2", "?volume=2", "?n=2"] {
        let (status, headers, body) = setup.redeem(&format!("{ticket}{suffix}")).await;
        if status == StatusCode::OK {
            let name = headers["content-disposition"].to_str().expect("header");
            assert!(name.contains("-001.zip"), "{name}");
            assert_eq!(
                volumes[0]["sha256"].as_str(),
                Some(hex(&sha256(&body.expect("body"))).as_str())
            );
        } else {
            assert_eq!(status, StatusCode::NOT_FOUND);
        }
    }
}

/// Pins the ownership check, as a byte comparison: another account's job must be answered exactly
/// as one that does not exist.
#[tokio::test]
async fn another_account_cannot_mint_read_or_delete() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("owner").await;
    let intruder = setup.seed("intruder").await;
    let unknown = Uuid::now_v7().to_string();

    let (status, mut body) = setup.mint(&intruder, &job, 1).await;
    let (unknown_status, mut unknown_body) = setup.mint(&intruder, &unknown, 1).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(unknown_status, StatusCode::NOT_FOUND);
    for body in [&mut body, &mut unknown_body] {
        if let Some(problem) = body.as_object_mut() {
            // Per request, and an echo of the path the caller sent.
            problem.remove("request_id");
            problem.remove("instance");
        }
    }
    assert_eq!(body, unknown_body);

    let path = format!("/v1/privacy/requests/{job}");
    let (status, _) = setup.elevated(&intruder, "DELETE", &path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(setup.mint(&owner, &job, 1).await.0, StatusCode::CREATED);
    assert_eq!(setup.mint(&owner, &job, 99).await.0, StatusCode::NOT_FOUND);
}

/// Pins minting past the limits: a purged, expired or exhausted volume buys no ticket.
#[tokio::test]
async fn minting_refuses_a_purged_expired_or_exhausted_volume() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("limits").await;

    // The audit trigger stamps a downloads change with `last_download_at`, which must be set.
    setup
        .sql("UPDATE tabula.artifacts SET downloads = max_downloads, last_download_at = now()")
        .await;
    assert_eq!(setup.mint(&owner, &job, 1).await.0, StatusCode::GONE);
    setup
        .sql("UPDATE tabula.artifacts SET downloads = 0, last_download_at = now()")
        .await;
    assert_eq!(setup.mint(&owner, &job, 1).await.0, StatusCode::CREATED);

    setup
        .sql("UPDATE tabula.artifacts SET expires_at = now() - interval '1 second'")
        .await;
    assert_eq!(setup.mint(&owner, &job, 1).await.0, StatusCode::GONE);
    setup
        .sql("UPDATE tabula.artifacts SET expires_at = now() + interval '1 hour'")
        .await;

    let path = format!("/v1/privacy/requests/{job}");
    let (status, _) = setup.elevated(&owner, "DELETE", &path).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(setup.mint(&owner, &job, 1).await.0, StatusCode::GONE);
}

/// Pins a purge an outstanding ticket outlives: deleting the export must end every ticket already
/// minted for it.
#[tokio::test]
async fn deleting_an_export_ends_its_outstanding_tickets() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("purge").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let path = format!("/v1/privacy/requests/{job}");
    for _ in 0..2 {
        let (status, _) = setup.elevated(&owner, "DELETE", &path).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "repeating it is harmless");
    }
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::NOT_FOUND);
    let view = setup.view(&owner, &job).await;
    assert_eq!(
        view["volumes"],
        serde_json::json!([]),
        "a purged volume is not offered"
    );
    let keys: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tabula.artifacts WHERE job_id = $1 AND wrapped_key IS NOT NULL",
    )
    .bind(Uuid::parse_str(&job).expect("id"))
    .fetch_one(&setup.app.db.pool)
    .await
    .expect("count keys");
    assert_eq!(keys, 0, "a purged volume keeps no key");
}

/// A running export is cancelled, and the account may then start another.
#[tokio::test]
async fn deleting_a_running_export_cancels_it() {
    let setup = Setup::new().await;
    let owner = setup.seed("cancel").await;
    let job = setup.start(&owner).await;
    let path = format!("/v1/privacy/requests/{job}");
    let (status, _) = setup.elevated(&owner, "DELETE", &path).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(setup.view(&owner, &job).await["status"], "cancelled");
    assert_eq!(audited(&setup, "account.export.cancelled"), 1);
    setup.start(&owner).await;
}

/// How often `action` is in the audit log.
fn audited(setup: &Setup, action: &str) -> usize {
    setup
        .app
        .audit
        .events()
        .iter()
        .filter(|event| event.action == action)
        .count()
}

/// Pins a cancel recorded for a purge: tabula reports a cancel for every accepted DELETE, so a
/// finished export that was only purged, or purged twice, must not read as cancelled.
#[tokio::test]
async fn deleting_a_finished_export_records_no_cancellation() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("purged").await;
    let path = format!("/v1/privacy/requests/{job}");
    for _ in 0..2 {
        let (status, _) = setup.elevated(&owner, "DELETE", &path).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    assert_eq!(audited(&setup, "account.export.cancelled"), 0);
    assert_eq!(audited(&setup, "account.export.purged"), 1);
}

/// Pins a ticket spent on an unmounted volume root: tabula redeems before it opens the volume and
/// refunds only the allowance, so the root is checked first and the same ticket works once the
/// mount is back.
#[tokio::test]
async fn an_unmounted_volume_root_keeps_the_ticket() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("unmounted").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let away = setup.root.with_extension("away");
    std::fs::rename(&setup.root, &away).expect("unmount the root");
    let refused = setup.redeem(&ticket).await.0;
    std::fs::rename(&away, &setup.root).expect("mount the root again");
    assert_eq!(refused, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::OK);
}

/// Pins the API refusing to start over archive sizes it never uses: only the privacy service
/// assembles volumes, so a volume cap below four parts is its error to report.
#[tokio::test]
async fn the_api_starts_whatever_the_volume_cap() {
    let mut cfg = test_privacy(std::env::temp_dir().join("tv-unused-root"));
    cfg.host.part_bytes = 16 * 1024 * 1024;
    cfg.archive.volume_max_bytes = 32 * 1024 * 1024;
    let pool = sqlx::PgPool::connect_lazy("postgres://unused@localhost/unused").expect("lazy pool");
    tankovault_api::ExportJobs::new(pool, &cfg, &CancellationToken::new())
        .expect("the API does not assemble volumes");
}

/// Pins downloads used up by our own failure: a volume no key opens costs the ticket, never one of
/// the downloads, or five failed clicks would have the sweeper destroy it undelivered.
#[tokio::test]
async fn a_volume_that_cannot_be_opened_costs_no_download() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("rotation").await;
    setup
        .sql("UPDATE tabula.artifacts SET key_id = 'not-here-yet', wrapped_key = '\\x00'")
        .await;
    let before = setup.view(&owner, &job).await["volumes"][0]["downloads_left"].clone();
    let ticket = setup.ticket(&owner, &job, 1).await;
    assert_eq!(
        setup.redeem(&ticket).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::NOT_FOUND);
    let after = setup.view(&owner, &job).await["volumes"][0]["downloads_left"].clone();
    assert_eq!(after, before);
    let never: bool = sqlx::query_scalar(
        "SELECT first_download_at IS NULL FROM tabula.artifacts WHERE job_id = $1 AND volume = 1",
    )
    .bind(Uuid::parse_str(&job).expect("id"))
    .fetch_one(&setup.app.db.pool)
    .await
    .expect("read");
    assert!(never, "it was never downloaded");
}

/// Pins an erased account's data outliving it: each of the three ways to erase an account must
/// cancel its running export and leave no key that opens a finished one.
#[tokio::test]
async fn erasing_an_account_ends_its_exports() {
    let setup = Setup::new().await;
    let operator = setup
        .app
        .seed_user(
            "eraser",
            &[
                Permission::PrivacyRead,
                Permission::PrivacyWrite,
                Permission::UsersRead,
                Permission::UsersDelete,
            ],
            AccountStatus::Active,
        )
        .await;
    setup.app.seed_totp(operator).await;
    let operator = setup.caller(operator).await;

    for route in ["self", "admin", "request"] {
        let (subject, _) = setup.exported(route).await;
        let running = setup.start(&subject).await;
        let id = subject.user.as_uuid();
        let (caller, method, path) = match route {
            "self" => (&subject, "DELETE", "/v1/me".to_owned()),
            "admin" => (&operator, "DELETE", format!("/v1/admin/users/{id}")),
            _ => {
                let kind = serde_json::json!({ "kind": "erasure" });
                let (status, request) = setup
                    .app
                    .call_elevated(
                        "POST",
                        "/v1/me/privacy/requests",
                        Some(&subject.bearer),
                        Some(&subject.grant),
                        Some(kind),
                    )
                    .await;
                assert!(status.is_success(), "{request}");
                let request = request["id"].as_str().expect("request id").to_owned();
                let path = format!("/v1/admin/privacy/requests/{request}/fulfil-erasure");
                (&operator, "POST", path)
            }
        };
        let (status, body) = setup
            .app
            .call_elevated(
                method,
                &path,
                Some(&caller.bearer),
                Some(&caller.grant),
                Some(serde_json::json!({ "confirm_username": route })),
            )
            .await;
        assert!(status.is_success(), "{route}: {status} {body}");

        let keys: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tabula.artifacts a JOIN tabula.jobs j ON j.id = a.job_id \
             WHERE j.subject_ref = $1 AND a.wrapped_key IS NOT NULL",
        )
        .bind(id.to_string())
        .fetch_one(&setup.app.db.pool)
        .await
        .expect("count keys");
        assert_eq!(keys, 0, "{route}");
        assert_eq!(setup.job_status(&running).await, "cancelled", "{route}");
    }
}

/// Pins a ticket that outlives the sign-out of whoever minted it: with a stolen session, the thief's
/// ticket must die with the session.
#[tokio::test]
async fn ending_the_sessions_voids_outstanding_tickets() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("signedout").await;
    let operator = setup
        .app
        .seed_user(
            "operator",
            &[Permission::UsersRead, Permission::UsersSessions],
            AccountStatus::Active,
        )
        .await;
    setup.app.seed_totp(operator).await;
    let operator = setup.caller(operator).await;
    let id = owner.user.as_uuid();
    let ticket = setup.ticket(&owner, &job, 1).await;
    let path = format!("/v1/admin/users/{id}/revoke-sessions");
    let (status, body) = setup.elevated(&operator, "POST", &path).await;
    assert!(status.is_success(), "{body}");
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::NOT_FOUND);

    // Ending the sessions revokes the step-up as well.
    let owner = setup.caller(owner.user).await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, body) = setup
        .app
        .call_elevated(
            "POST",
            "/v1/me/password",
            Some(&owner.bearer),
            Some(&owner.grant),
            Some(serde_json::json!({ "new_password": "correct horse battery staple" })),
        )
        .await;
    assert!(status.is_success(), "{status} {body}");
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::NOT_FOUND);
}

/// Pins tickets voided only after the revoke had committed: a request dropped in between, or a
/// retry that found nothing left to end, left the ticket alive. They now die with the commit, and
/// not with a revoke that rolled back.
#[tokio::test]
async fn tickets_are_voided_in_the_transaction_that_ends_the_sessions() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("atomic").await;
    let sessions = setup.app.sessions();
    let subject = tankovault_api::session_host::SessionSubject(owner.user);
    let end_all = || async {
        let mut tx = tankovault_db::begin(&setup.app.db.pool)
            .await
            .expect("begin");
        tankovault_api::session_host::lock_sessions(sessions, &mut tx, owner.user)
            .await
            .expect("lock");
        let ended = sessions
            .end_all(
                &mut tx,
                &subject,
                tankovault_api::session_host::SessionEnd::AdminRevoked.into(),
                time::OffsetDateTime::now_utc(),
            )
            .await
            .expect("end all");
        (tx, ended)
    };

    let kept = setup.ticket(&owner, &job, 1).await;
    let (rolled_back, _) = end_all().await;
    rolled_back.rollback().await.expect("rollback");
    assert_eq!(setup.redeem(&kept).await.0, StatusCode::OK);

    let voided = setup.ticket(&owner, &job, 1).await;
    // `finish` deliberately never called: the request that revoked could have been dropped here.
    let (tx, _unfinished) = end_all().await;
    tankovault_db::commit(tx).await.expect("commit");
    assert_eq!(setup.redeem(&voided).await.0, StatusCode::NOT_FOUND);
}

/// Pins two things about signing out: it voids the tickets its session may have minted, and replaying
/// the dead refresh cookie afterwards does not let its holder void the account's later ones.
#[tokio::test]
async fn signing_out_voids_tickets_and_a_dead_cookie_does_not() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("logout").await;
    let cookie = setup.app.sign_in(owner.user).await.cookie;
    for (round, after) in [(1, StatusCode::NOT_FOUND), (2, StatusCode::OK)] {
        // Signing out revokes the step-up as well.
        let owner = setup.caller(owner.user).await;
        let ticket = setup.ticket(&owner, &job, 1).await;
        let logout = Request::post("/v1/auth/logout")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("request");
        assert_eq!(setup.app.request(logout).await.status(), StatusCode::OK);
        assert_eq!(setup.redeem(&ticket).await.0, after, "sign-out {round}");
    }
}

/// Pins an export outliving an account that registration released: an unconfirmed account that
/// never signed in loses its name, and itself, to the next registration of it.
#[tokio::test]
async fn releasing_an_unconfirmed_account_ends_its_exports() {
    let root = std::env::temp_dir().join(format!("tv-downloads-{}", Uuid::now_v7()));
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_mailer(Arc::new(tankovault_test_support::RecordingMailer::enabled()))
            .with_features_enabled(&[Feature::PrivacyAsyncExport])
            .with_export_blob_root(&root),
    )
    .await;
    let setup = Setup { app, root };
    let (owner, _) = setup.exported("released").await;
    sqlx::query("UPDATE users SET email_verified_at = NULL WHERE id = $1")
        .bind(owner.user.as_uuid())
        .execute(&setup.app.db.pool)
        .await
        .expect("unconfirm");
    // The mark a trigger just left protects the account; without it this is a pending sign-up.
    sqlx::query("UPDATE users SET email_previously_verified_at = NULL WHERE id = $1")
        .bind(owner.user.as_uuid())
        .execute(&setup.app.db.pool)
        .await
        .expect("unconfirm");
    let (status, body) = setup
        .app
        .call(
            "POST",
            "/v1/auth/register",
            None,
            Some(serde_json::json!({
                "email": "someone-else@example.test",
                "username": "released",
                "password": "correct horse battery",
            })),
        )
        .await;
    assert!(status.is_success(), "{status} {body}");
    let keys: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tabula.artifacts a JOIN tabula.jobs j ON j.id = a.job_id \
         WHERE j.subject_ref = $1 AND a.wrapped_key IS NOT NULL",
    )
    .bind(owner.user.as_uuid().to_string())
    .fetch_one(&setup.app.db.pool)
    .await
    .expect("count keys");
    assert_eq!(keys, 0);
}

/// Pins an export sealed after its subject was erased, when nothing cancelled it.
#[tokio::test]
async fn an_export_is_not_sealed_for_an_erased_account() {
    let setup = Setup::new().await;
    let owner = setup.seed("gone").await;
    let job = setup.start(&owner).await;
    tankovault_db::repo::privacy::erase_user(&setup.app.db.pool, owner.user)
        .await
        .expect("erase");
    let stop = CancellationToken::new();
    let engine = Engine::new(
        &setup.worker(),
        &setup.app.db.pool,
        None,
        None,
        setup.app.audit.clone(),
        &stop,
    )
    .expect("engine");
    let running = tokio::spawn(Box::pin(engine.run(stop.clone())));
    let status = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let status = setup.job_status(&job).await;
            if status != "queued" && status != "running" {
                break status;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the export ends");
    stop.cancel();
    running.await.expect("join").expect("the worker stops");
    assert_eq!(status, "failed");
    assert_eq!(setup.sealed_files(), [] as [PathBuf; 0]);
}

/// Pins a suspended account keeping its download: the route reads no session, so nothing else
/// would refuse it.
#[tokio::test]
async fn a_suspended_account_cannot_spend_its_ticket() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("suspended").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    sqlx::query("UPDATE users SET status = 'suspended' WHERE id = $1")
        .bind(owner.user.as_uuid())
        .execute(&setup.app.db.pool)
        .await
        .expect("suspend");
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::NOT_FOUND);
}

/// Pins the headers, once each: `no-store` keeps the archive out of caches, `no-referrer` keeps
/// the ticket out of the next request, and the length and digest let a client tell a complete
/// download from a cut one. A compressed response would have no length.
#[tokio::test]
async fn the_response_headers_are_exactly_as_specified() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("headers").await;
    let volume = setup.view(&owner, &job).await["volumes"][0].clone();
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, headers, body) = setup.redeem_accepting(&ticket, "gzip, br").await;
    let body = body.expect("the whole body");
    assert_eq!(status, StatusCode::OK);

    let digest = sha256(&body);
    assert_eq!(volume["sha256"].as_str(), Some(hex(&digest).as_str()));
    assert_eq!(volume["bytes"].as_u64(), Some(body.len() as u64));
    let expected = [
        (
            "content-disposition",
            format!("attachment; filename=\"tankovault-export-{job}-001.zip\""),
        ),
        ("content-type", "application/zip".to_owned()),
        ("content-length", body.len().to_string()),
        ("cache-control", "no-store".to_owned()),
        ("referrer-policy", "no-referrer".to_owned()),
        ("x-content-type-options", "nosniff".to_owned()),
        (
            "content-digest",
            format!("sha-256=:{}:", data_encoding::BASE64.encode(&digest)),
        ),
    ];
    for (name, value) in expected {
        let sent: Vec<_> = headers.get_all(name).iter().collect();
        assert_eq!(sent, [value.as_str()], "{name}");
    }
    assert!(!headers.contains_key("content-encoding"));
}

/// Pins a truncated or altered volume passing for a whole one: past the first chunk the status is
/// already sent, so the only honest signal left is a connection that breaks.
#[tokio::test]
async fn an_altered_volume_never_completes() {
    let setup = Setup::new().await;
    let owner = setup.seed("altered").await;
    let mut filler = String::new();
    for i in 0..40_000_u64 {
        filler.push_str(&(i * 7919).to_string());
    }
    sqlx::query("INSERT INTO notifications (user_id, kind, payload) VALUES ($1, 'test', $2)")
        .bind(owner.user.as_uuid())
        .bind(serde_json::json!({ "filler": filler }))
        .execute(&setup.app.db.pool)
        .await
        .expect("seed a large row");
    let job = setup.start(&owner).await;
    let mut cfg = setup.worker();
    cfg.archive.volume_max_bytes = 64 * 1024 * 1024;
    setup.run_worker(&cfg, &owner, &job).await;
    let [file] = setup.sealed_files().try_into().expect("one volume");
    let sealed = std::fs::read(&file).expect("read the volume");
    assert!(sealed.len() > 70_000, "the volume must span several chunks");

    let mut altered = sealed.clone();
    let last = altered.len() - 1;
    altered[last] ^= 1;
    std::fs::write(&file, &altered).expect("alter the last chunk");
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, headers, body) = setup.redeem(&ticket).await;
    assert_eq!(status, StatusCode::OK, "the first chunk is genuine");
    assert!(headers.contains_key("content-length"));
    assert!(body.is_err(), "an altered chunk must abort the response");

    let mut altered = sealed;
    altered[20] ^= 1;
    std::fs::write(&file, &altered).expect("alter the first chunk");
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, _, _) = setup.redeem(&ticket).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("capture").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Pins a ticket in the logs: it is in the request path, which the request span, the failure log
/// and the error reporter all record. Served, refused and failing requests are each captured, at
/// every level, with the span lifecycle on.
#[tokio::test]
async fn a_ticket_appears_in_no_log_or_trace() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("logs").await;
    let served = setup.ticket(&owner, &job, 1).await;
    let failing = setup.ticket(&owner, &job, 2).await;

    // A callsite first reached on another test's thread, which has no subscriber, is cached as
    // disabled for every thread. A default for all of them keeps the capture below complete; an
    // error means one is installed already.
    let _ = tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(std::io::sink)
            .finish(),
    );
    let captured = Captured::default();
    let sink = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_span_events(FmtSpan::FULL)
        .with_writer(move || sink.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);

    assert_eq!(setup.redeem(&served).await.0, StatusCode::OK);
    let (status, _, body) = setup.redeem(&served).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let refusal = String::from_utf8(body.expect("body")).expect("utf-8");
    assert!(!refusal.contains(&served), "{refusal}");

    // Under the prefix but matching no route.
    let (status, _, _) = setup.redeem(&format!("{failing}/more")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    for file in setup.sealed_files() {
        std::fs::write(&file, b"not a volume").expect("ruin the volume");
    }
    let (status, _, body) = setup.redeem(&failing).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let failure = String::from_utf8(body.expect("body")).expect("utf-8");
    assert!(!failure.contains(&failing), "{failure}");
    drop(guard);

    let log = String::from_utf8(captured.0.lock().expect("capture").clone()).expect("utf-8");
    assert!(
        log.contains("/v1/privacy/downloads/[redacted]"),
        "the capture must have seen the request: {log}"
    );
    for ticket in [&served, &failing] {
        assert!(!log.contains(ticket.as_str()), "a ticket was logged: {log}");
    }
    for event in setup.app.audit.events() {
        let event = format!("{event:?}");
        assert!(!event.contains(&served) && !event.contains(&failing));
    }
}

/// Pins a ticket kept at rest: a leaked database must not be a set of working downloads.
#[tokio::test]
async fn only_a_digest_of_the_ticket_is_stored() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("digest").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT to_jsonb(t)::text FROM tabula.download_tickets t")
            .fetch_all(&setup.app.db.pool)
            .await
            .expect("read tickets");
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].contains(&ticket) && !rows[0].contains(&hex(ticket.as_bytes())));
}

/// Pins a flag that only hides the button: off, neither the mint nor the redemption route answers.
#[tokio::test]
async fn the_flag_closes_every_download_route() {
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_features_disabled(&[Feature::PrivacyAsyncExport]),
    )
    .await;
    let user = app.seed_user("off", &[], AccountStatus::Active).await;
    let grant = app.enrolled_and_elevated(user).await;
    let bearer = app.bearer(user);
    let job = Uuid::now_v7();
    for (method, path) in [
        ("GET", "/v1/privacy/downloads/some-ticket".to_owned()),
        (
            "POST",
            format!("/v1/privacy/requests/{job}/volumes/1/tickets"),
        ),
        ("DELETE", format!("/v1/privacy/requests/{job}")),
    ] {
        let (status, body) = app
            .call_elevated(method, &path, Some(&bearer), Some(&grant), None)
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
        assert_eq!(body["feature"], "privacy.async_export", "{method} {path}");
    }
}

/// Every section's records, read from the parts the manifests list, with each part checked against
/// its manifest entry.
fn sections(volumes: &[BTreeMap<String, Vec<u8>>]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut listed = BTreeSet::new();
    let first: Value =
        serde_json::from_slice(&volumes[0]["manifest.json"]).expect("a JSON manifest");
    for (entries, manifest) in volumes
        .iter()
        .zip(first["volumes"].as_array().expect("volumes"))
    {
        assert_eq!(
            entries["manifest.json"], volumes[0]["manifest.json"],
            "every volume carries the same manifest"
        );
        assert!(entries.contains_key("README.html"));
        let parts = first["parts"].as_array().expect("parts");
        for part in parts.iter().filter(|p| p["volume"] == manifest["number"]) {
            let path = part["path"].as_str().expect("path");
            let bytes = &entries[path];
            assert!(
                manifest["entries"]
                    .as_array()
                    .expect("entries")
                    .contains(&part["path"])
            );
            assert_eq!(part["sha256"].as_str(), Some(hex(&sha256(bytes)).as_str()));
            assert!(listed.insert(path.to_owned()), "{path} is listed twice");
            let text = std::str::from_utf8(bytes).expect("utf-8");
            assert_eq!(part["rows"].as_u64(), Some(text.lines().count() as u64));
            out.entry(part["section"].as_str().expect("section").to_owned())
                .or_default()
                .extend(text.lines().map(str::to_owned));
        }
    }
    let present: usize = volumes.iter().map(|v| v.len() - 2).sum();
    assert_eq!(present, listed.len(), "an entry no manifest lists");
    out
}

/// The whole path: start an export, run a worker, receive the notification, mint a ticket per
/// volume, download, unzip, and compare every record with the former single-statement export.
#[tokio::test]
async fn an_export_arrives_complete_and_matches_the_former_one() {
    let setup = Setup::new().await;
    let fixture = privacy_fixture::seed(&setup.app.db).await;
    let owner = setup.caller(fixture.subject).await;
    let job = setup.start(&owner).await;
    let former: Value = sqlx::query_scalar(FORMER_EXPORT)
        .bind(fixture.subject.as_uuid())
        .fetch_one(&setup.app.db.pool)
        .await
        .expect("run the former export");
    let view = setup.run_worker(&setup.worker(), &owner, &job).await;
    let volumes = view["volumes"].as_array().expect("volumes");

    let (status, notifications) = setup
        .app
        .call("GET", "/v1/me/notifications", Some(&owner.bearer), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let text = notifications.to_string();
    assert!(text.contains("privacy_export_ready"), "{text}");
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM notifications WHERE user_id = $1 AND kind = 'privacy_export_ready'",
    )
    .bind(fixture.subject.as_uuid())
    .fetch_one(&setup.app.db.pool)
    .await
    .expect("exactly one notification");
    let keys: BTreeSet<&str> = payload
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, BTreeSet::from(["expires_at", "job_id", "volumes"]));
    assert_eq!(payload["job_id"], job.as_str());
    assert_eq!(payload["volumes"].as_u64(), Some(volumes.len() as u64));

    let mut archives = Vec::new();
    for volume in volumes {
        let number = u32::try_from(volume["volume"].as_u64().expect("number")).expect("u32");
        let ticket = setup.ticket(&owner, &job, number).await;
        let (status, _, body) = setup.redeem(&ticket).await;
        assert_eq!(status, StatusCode::OK);
        archives.push(unzip(body.expect("the whole body")));
    }
    let exported = sections(&archives);

    let other = fixture.other.as_uuid().to_string();
    let former = former.as_object().expect("an object");
    for (name, records) in &exported {
        if SINCE_FORMER.contains(&name.as_str()) {
            assert!(!former.contains_key(name), "{name} is in the former export");
            assert_eq!(records.len(), 0, "{name}: the fixture seeds none");
        } else {
            assert!(former.contains_key(name), "{name} is new");
        }
        assert!(!records.iter().any(|r| r.contains(&other)), "{name}");
        for secret in &fixture.secrets {
            assert!(!records.iter().any(|r| r.contains(secret)), "{name}");
        }
    }
    for (name, expected) in former {
        let mut want: Vec<String> = match expected {
            Value::Array(items) => items.iter().map(normalise).collect(),
            Value::Null => Vec::new(),
            single => vec![normalise(single)],
        };
        let mut got: Vec<String> = exported
            .get(name)
            .into_iter()
            .flatten()
            .map(|line| normalise(&serde_json::from_str(line).expect("NDJSON")))
            .collect();
        want.sort();
        got.sort();
        assert_eq!(got, want, "section {name}");
    }
}

/// An operator-started export reaches the subject's account, and the operator sees only when it
/// was delivered and first fetched.
#[tokio::test]
async fn an_operators_export_is_delivered_to_the_subject() {
    let setup = Setup::new().await;
    let subject = setup.seed("subject").await;
    let operator = setup
        .app
        .seed_user(
            "operator",
            &[Permission::PrivacyRead, Permission::PrivacyExport],
            AccountStatus::Active,
        )
        .await;
    setup.app.seed_totp(operator).await;
    let operator = setup.caller(operator).await;
    let (status, request) = setup
        .app
        .call_elevated(
            "POST",
            "/v1/me/privacy/requests",
            Some(&subject.bearer),
            Some(&subject.grant),
            Some(serde_json::json!({ "kind": "access" })),
        )
        .await;
    assert!(status.is_success(), "{request}");
    let id = request["id"].as_str().expect("request id").to_owned();
    let path = format!("/v1/admin/privacy/requests/{id}/export-job");
    let (status, started) = setup.elevated(&operator, "POST", &path).await;
    assert!(status.is_success(), "{started}");
    let job = started["id"].as_str().expect("job id").to_owned();
    setup.run_worker(&setup.worker(), &subject, &job).await;

    // Delivery is recorded just after the notification the worker helper waits for.
    let stop = CancellationToken::new();
    let engine = Engine::new(
        &setup.worker(),
        &setup.app.db.pool,
        None,
        None,
        setup.app.audit.clone(),
        &stop,
    )
    .expect("engine");
    let running = tokio::spawn(Box::pin(engine.run(stop.clone())));
    let queue_job = || async {
        let (status, queue) = setup
            .app
            .call(
                "GET",
                "/v1/admin/privacy/requests",
                Some(&operator.bearer),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{queue}");
        queue
            .as_array()
            .expect("queue")
            .iter()
            .find(|r| r["request"]["id"] == id.as_str())
            .expect("the request")["export_job"]
            .clone()
    };
    let delivered = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let view = queue_job().await;
            if !view["delivered_at"].is_null() {
                break view;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("delivery is recorded");
    stop.cancel();
    running.await.expect("join").expect("the worker stops");
    assert_eq!(delivered["id"], job.as_str());
    assert!(delivered["first_download_at"].is_null());

    assert_eq!(
        setup.mint(&operator, &job, 1).await.0,
        StatusCode::NOT_FOUND,
        "the operator cannot download it"
    );
    let ticket = setup.ticket(&subject, &job, 1).await;
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::OK);
    assert!(!queue_job().await["first_download_at"].is_null());
}

/// Sections added after the former export: the oracle has no key for them, and the fixture
/// seeds none of their rows. Held to the same leak checks; the oracle itself is never edited.
const SINCE_FORMER: &[&str] = &["processing_restrictions", "sign_in_sessions"];

fn header<'h>(headers: &'h HeaderMap, name: &str) -> Option<&'h str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// Every `206` body is exactly the matching slice of the whole archive, with `Content-Range`,
/// `Content-Length` and `Accept-Ranges` to match, and the whole archive's digest as
/// `Repr-Digest`, never as `Content-Digest`, which would describe this part.
#[tokio::test]
async fn a_range_is_served_as_the_matching_slice_of_the_archive() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("ranges").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, headers, whole) = setup.redeem(&ticket).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "accept-ranges"), Some("bytes"));
    let whole = whole.expect("the whole body");
    let size = whole.len();
    assert!(size > 40, "the fixture archive is {size} bytes");
    let digest = header(&headers, "content-digest")
        .expect("digest")
        .to_owned();

    for (range, start, end) in [
        ("bytes=0-0".to_owned(), 0, 1),
        ("bytes=10-29".to_owned(), 10, 30),
        (format!("bytes={}-", size - 7), size - 7, size),
        ("bytes=-12".to_owned(), size - 12, size),
        (format!("bytes=5-{}", size + 1_000), 5, size),
    ] {
        // Each ticket counts a download; this test is about the bytes, not the allowance.
        setup
            .sql("UPDATE tabula.artifacts SET downloads = 0, last_download_at = now()")
            .await;
        let ticket = setup.ticket(&owner, &job, 1).await;
        let (status, headers, body) = setup.redeem_range(&ticket, &range).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT, "{range}");
        assert_eq!(body.expect("the range"), whole[start..end], "{range}");
        assert_eq!(
            header(&headers, "content-range"),
            Some(format!("bytes {start}-{}/{size}", end - 1).as_str()),
            "{range}"
        );
        assert_eq!(
            header(&headers, "content-length"),
            Some((end - start).to_string().as_str())
        );
        assert_eq!(header(&headers, "accept-ranges"), Some("bytes"));
        assert_eq!(header(&headers, "repr-digest"), Some(digest.as_str()));
        assert_eq!(header(&headers, "content-digest"), None);
        assert_eq!(header(&headers, "cache-control"), Some("no-store"));
    }
}

/// Pins the download counter: a ticket counts one download of its volume whatever range it asks
/// for, so resuming with ranges spends one per resume, never one per range read.
#[tokio::test]
async fn each_ticket_counts_one_download_whatever_its_range() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("counted").await;
    let before = setup.remaining(&owner, &job).await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    assert_eq!(
        setup.redeem_range(&ticket, "bytes=0-9").await.0,
        StatusCode::PARTIAL_CONTENT
    );
    assert_eq!(setup.remaining(&owner, &job).await, before - 1);
    // Spent: a second range with the same ticket finds nothing and counts nothing.
    assert_eq!(
        setup.redeem_range(&ticket, "bytes=10-19").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(setup.remaining(&owner, &job).await, before - 1);
    let resumed = setup.ticket(&owner, &job, 1).await;
    assert_eq!(
        setup.redeem_range(&resumed, "bytes=10-").await.0,
        StatusCode::PARTIAL_CONTENT
    );
    assert_eq!(setup.remaining(&owner, &job).await, before - 2);
}

/// A range that starts past the end answers `416` with the size, sends nothing, and so costs no
/// download; the ticket is still spent.
#[tokio::test]
async fn an_unsatisfiable_range_answers_416_and_costs_no_download() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("unsatisfiable").await;
    let before = setup.remaining(&owner, &job).await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, headers, body) = setup.redeem_range(&ticket, "bytes=999999-").await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    let range = header(&headers, "content-range").expect("content-range");
    assert!(range.starts_with("bytes */"), "{range}");
    let problem: Value = serde_json::from_slice(&body.expect("body")).expect("a problem document");
    assert_eq!(problem["status"], 416);
    assert_eq!(setup.remaining(&owner, &job).await, before);
    assert_eq!(setup.redeem(&ticket).await.0, StatusCode::NOT_FOUND);
}

/// Several ranges in one header are answered with the whole archive as a `200`, as RFC 9110
/// allows; a multipart response is not offered.
#[tokio::test]
async fn several_ranges_are_answered_with_the_whole_archive() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("multirange").await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, headers, body) = setup.redeem_range(&ticket, "bytes=0-1,5-9").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-range"), None);
    unzip(body.expect("the whole body"));
}

/// Pins a range read that skips authentication: ciphertext altered inside the requested range
/// must abort the response instead of serving bytes that were never verified.
#[tokio::test]
async fn tampering_inside_the_range_aborts_the_response() {
    let setup = Setup::new().await;
    let (owner, job) = setup.exported("tampered").await;
    let path = setup.volume_path(&job).await;
    let mut sealed = std::fs::read(&path).expect("read the volume");
    // Past the 7-byte nonce prefix, inside the first chunk, which every range here reads.
    sealed[20] ^= 1;
    std::fs::write(&path, &sealed).expect("write the volume");
    let before = setup.remaining(&owner, &job).await;
    let ticket = setup.ticket(&owner, &job, 1).await;
    let (status, _, body) = setup.redeem_range(&ticket, "bytes=10-19").await;
    assert!(
        status == StatusCode::SERVICE_UNAVAILABLE || body.is_err(),
        "a tampered range was served: {status}"
    );
    assert_eq!(
        setup.remaining(&owner, &job).await,
        before,
        "it cost a download"
    );
}
