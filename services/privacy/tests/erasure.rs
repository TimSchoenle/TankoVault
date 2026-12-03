//! Account erasure end to end: freeze, batched erase, verify, the atomic finalise, the ledger and
//! its re-application after a restore. Needs Docker (Postgres, and Redis for the key checks).
#![cfg(feature = "integration")]

use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use dsr_blob::{FsBlobStore, S3BlobStore, S3Settings};
use dsr_core::{
    BlobKey, BlobStore, Clock, ErasePolicy, JobId, JobKind, JobStatus, JobStore, NewJob,
    SectionEraser, SectionRegistry, SubjectRef, TaskClass, WorkerProfile,
};
use dsr_runtime::{RuntimeConfig, SystemClock, Worker};
use dsr_store_pg::{PgJobStore, PgStoreConfig};
use fred::interfaces::KeysInterface as _;
use secrecy::SecretSlice;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::erasure::{self, Freeze, FreezeOutcome, Origin};
use tankovault_db::repo::privacy::sections::{
    self, EraseSettings, HEAVY_CLASS, LIGHT_CLASS, SINGLETON_CLASS, SectionSettings,
};
use tankovault_domain::{AccountStatus, Permission, UserId};
use tankovault_privacy::erasure::{
    EraseFinalizer, FinalizeStep, JobBlobsEraser, LinkedAccountsEraser, RedisEraser,
};
use tankovault_privacy::ledger::{
    BlobLedger, MigrationReport, Reconciler, legacy_object_for, object_for,
};
use tankovault_service::CancellationToken;
use tankovault_service::audit::NoopAuditSink;
use tankovault_test_support::{TestDb, privacy_fixture};
use time::OffsetDateTime;
use uuid::Uuid;

fn ledger_key() -> Arc<SecretSlice<u8>> {
    Arc::new((1..=32).collect::<Vec<u8>>().into())
}

struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A Redis for the key checks, one container reused across runs.
async fn redis() -> fred::clients::Client {
    const NAME: &str = "tankovault-test-redis";
    let _ = std::process::Command::new("docker")
        .args(["start", NAME])
        .output();
    let running = std::process::Command::new("docker")
        .args(["port", NAME, "6379/tcp"])
        .output()
        .expect("docker port");
    if !running.status.success() || running.stdout.is_empty() {
        let started = std::process::Command::new("docker")
            .args([
                "run",
                "-d",
                "--name",
                NAME,
                "-p",
                "127.0.0.1::6379",
                "redis:8-alpine",
            ])
            .output()
            .expect("docker run redis");
        assert!(started.status.success(), "start redis: {started:?}");
    }
    let port = std::process::Command::new("docker")
        .args(["port", NAME, "6379/tcp"])
        .output()
        .expect("docker port");
    let addr = String::from_utf8_lossy(&port.stdout)
        .lines()
        .next()
        .expect("a mapped port")
        .trim()
        .to_owned();
    let config = fred::prelude::Config::from_url(&format!("redis://{addr}")).expect("redis url");
    let client = tankovault_service::redis::client(config).expect("client");
    for _ in 0..50 {
        if fred::prelude::ClientLike::init(&client).await.is_ok() {
            return client;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("redis did not answer");
}

/// `RustFS`, pinned like `deploy/docker-compose.yml`'s, one container reused across runs.
const RUSTFS: &str =
    "rustfs/rustfs:1.0.7@sha256:69bd3c4d8d79b74723bfd68c9fbd9085155d4d4b44a5a136d87502f3075cc68c";
const RUSTFS_ACCESS: &str = "tankovaulttest";
const RUSTFS_SECRET: &str = "tankovault-test-secret-0123456789";

/// A fresh bucket on a reused `RustFS` container, as a blob store.
async fn s3_blobs() -> Arc<dyn BlobStore> {
    const NAME: &str = "tankovault-test-rustfs";
    let docker = |args: &[&str]| {
        std::process::Command::new("docker")
            .args(args)
            .output()
            .expect("docker")
    };
    let _ = docker(&["start", NAME]);
    let mut port = docker(&["port", NAME, "9000/tcp"]);
    if !port.status.success() || port.stdout.is_empty() {
        let access = format!("RUSTFS_ACCESS_KEY={RUSTFS_ACCESS}");
        let secret = format!("RUSTFS_SECRET_KEY={RUSTFS_SECRET}");
        let started = docker(&[
            "run",
            "-d",
            "--name",
            NAME,
            "-p",
            "127.0.0.1::9000",
            "-e",
            &access,
            "-e",
            &secret,
            RUSTFS,
        ]);
        // Another test binary may have created it between the check and the run: the name is
        // then taken, and its container is the one to use. Any other failure stays visible.
        let raced = String::from_utf8_lossy(&started.stderr).contains("is already in use");
        assert!(
            started.status.success() || raced,
            "start rustfs: {started:?}"
        );
        // The racing `docker run` reserves the name before it publishes the port, so the
        // mapping can lag behind the conflict.
        for _ in 0..60 {
            port = docker(&["port", NAME, "9000/tcp"]);
            if port.status.success() && !port.stdout.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    let addr = String::from_utf8_lossy(&port.stdout)
        .lines()
        .next()
        .expect("a mapped port")
        .trim()
        .to_owned();
    let bucket = format!("t-{}", Uuid::new_v4().simple());
    let user = format!("{RUSTFS_ACCESS}:{RUSTFS_SECRET}");
    let url = format!("http://127.0.0.1:9000/{bucket}");
    // The engine's client has no bucket administration; `RustFS` ships `curl` with `SigV4`.
    let mut created = false;
    for _ in 0..60 {
        let out = docker(&[
            "exec",
            NAME,
            "curl",
            "-sS",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            "--aws-sigv4",
            "aws:amz:us-east-1:s3",
            "--user",
            &user,
            "-X",
            "PUT",
            &url,
        ]);
        if String::from_utf8_lossy(&out.stdout).trim() == "200" {
            created = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(created, "bucket {bucket} was never created");
    let settings = S3Settings::new(
        "us-east-1",
        bucket,
        secrecy::SecretString::from(RUSTFS_ACCESS),
        secrecy::SecretString::from(RUSTFS_SECRET),
    )
    .with_endpoint(format!("http://{addr}"))
    .with_path_style(true);
    Arc::new(S3BlobStore::new(&settings).expect("s3 client"))
}

struct Harness {
    db: TestDb,
    store: Arc<PgJobStore>,
    blobs: Arc<dyn BlobStore>,
    redis: Option<fred::clients::Client>,
    _root: Scratch,
}

impl Harness {
    async fn new(redis: Option<fred::clients::Client>) -> Self {
        let root = Scratch(std::env::temp_dir().join(format!("tv-erasure-{}", Uuid::new_v4())));
        let blobs: Arc<dyn BlobStore> = Arc::new(FsBlobStore::new(&root.0).expect("blob root"));
        Self::with_blobs(redis, blobs, root).await
    }

    /// The harness over an S3-compatible bucket instead of a directory.
    async fn on_s3() -> Self {
        let unused = Scratch(std::env::temp_dir().join(format!("tv-erasure-{}", Uuid::new_v4())));
        Self::with_blobs(None, s3_blobs().await, unused).await
    }

    async fn with_blobs(
        redis: Option<fred::clients::Client>,
        blobs: Arc<dyn BlobStore>,
        root: Scratch,
    ) -> Self {
        let db = TestDb::spawn().await;
        let store = Arc::new(PgJobStore::new(db.pool.clone(), PgStoreConfig::default()));
        Self {
            db,
            store,
            blobs,
            redis,
            _root: root,
        }
    }

    fn pool(&self) -> &PgPool {
        &self.db.pool
    }

    fn erase_settings() -> EraseSettings {
        EraseSettings {
            batch_rows: NonZeroU64::new(2).expect("nonzero"),
            lock_timeout: Duration::from_secs(2),
        }
    }

    fn registry(&self) -> SectionRegistry {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let external: Vec<Arc<dyn SectionEraser>> = vec![
            Arc::new(
                LinkedAccountsEraser::new(self.pool(), Self::erase_settings()).expect("eraser"),
            ),
            Arc::new(RedisEraser::new(self.redis.clone())),
            Arc::new(JobBlobsEraser::new(
                Arc::clone(&self.store),
                Arc::clone(&self.blobs),
                clock,
            )),
        ];
        sections::registry_with_erasers(
            self.pool(),
            SectionSettings {
                part_rows: NonZeroU64::new(2).expect("nonzero"),
                part_bytes: NonZeroU64::MAX,
            },
            Self::erase_settings(),
            external,
        )
        .expect("registry builds")
    }

    fn ledger(&self) -> BlobLedger {
        BlobLedger::new(Arc::clone(&self.blobs))
    }

    fn finalizer(&self, fail_after: Option<FinalizeStep>) -> EraseFinalizer {
        EraseFinalizer {
            ledger_key: ledger_key(),
            ledger: self.ledger(),
            audit: Arc::new(NoopAuditSink),
            clock: Arc::new(SystemClock),
            fail_after,
        }
    }

    async fn freeze(&self, subject: UserId, request: Option<Uuid>, max_attempts: u32) -> JobId {
        let freeze = Freeze {
            subject,
            actor: None,
            refuse_self: false,
            request,
            origin: Origin::Request,
            deadline: None,
            max_attempts,
            singleton_class: TaskClass::new(SINGLETON_CLASS).expect("class"),
        };
        let mut tx = tankovault_db::begin(self.pool()).await.expect("begin");
        let outcome = erasure::freeze(&mut tx, &freeze, OffsetDateTime::now_utc())
            .await
            .expect("freeze");
        tankovault_db::commit(tx).await.expect("commit");
        match outcome {
            FreezeOutcome::Frozen(job) => job,
            other => panic!("not frozen: {other:?}"),
        }
    }

    /// Runs a worker until every job in `jobs` has ended.
    async fn run(&self, jobs: &[JobId], finalizer: EraseFinalizer) {
        let profile = WorkerProfile {
            classes: [SINGLETON_CLASS, LIGHT_CLASS, HEAVY_CLASS]
                .into_iter()
                .map(|c| TaskClass::new(c).expect("class"))
                .collect(),
            concurrency: NonZeroU32::new(4).expect("nonzero"),
            max_task_cost: u64::MAX >> 1,
            lease: Duration::from_secs(10),
        };
        let config = RuntimeConfig {
            poll_min: Duration::from_millis(10),
            poll_max: Duration::from_millis(50),
            ..RuntimeConfig::new(
                TaskClass::new(LIGHT_CLASS).expect("class"),
                TaskClass::new(HEAVY_CLASS).expect("class"),
                50_000,
            )
        };
        let worker = Worker::new(
            Arc::clone(&self.store) as Arc<dyn JobStore>,
            Arc::clone(&self.blobs),
            self.registry(),
            profile,
            Arc::new(SystemClock),
            config,
        )
        .with_finalizer(Arc::new(finalizer));
        let stop = CancellationToken::new();
        let run = tokio::spawn({
            let stop = stop.clone();
            async move { worker.run(stop).await.expect("worker runs") }
        });
        let ended = tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let mut all = true;
                for job in jobs {
                    let record = self.store.job(*job).await.expect("read").expect("job");
                    all &= record.status.is_terminal();
                }
                if all {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        stop.cancel();
        run.await.expect("worker stops");
        assert!(ended.is_ok(), "jobs did not end in time");
    }

    async fn status(&self, job: JobId) -> JobStatus {
        self.store
            .job(job)
            .await
            .expect("read")
            .expect("job")
            .status
    }

    async fn user_status(&self, user: UserId) -> Option<String> {
        sqlx::query_scalar("SELECT status::text FROM users WHERE id = $1")
            .bind(user.as_uuid())
            .fetch_optional(self.pool())
            .await
            .expect("read")
    }

    async fn ledger_rows(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM privacy_erasure_ledger")
            .fetch_one(self.pool())
            .await
            .expect("count")
    }

    async fn request_status(&self, request: Uuid) -> (String, Option<String>) {
        sqlx::query_as("SELECT status::text, resolution_note FROM gdpr_requests WHERE id = $1")
            .bind(request)
            .fetch_one(self.pool())
            .await
            .expect("read")
    }

    async fn erasure_request(&self, user: UserId) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO gdpr_requests (user_id, kind) VALUES ($1, 'erasure') RETURNING id",
        )
        .bind(user.as_uuid())
        .fetch_one(self.pool())
        .await
        .expect("request")
    }
}

/// Pins the erasure recorded as done when it was not: the request used to be resolved in one
/// statement and the account deleted in another, so a failure between them, or an `erase_user`
/// that never ran, left a request saying "erasure carried out" over an account that still
/// existed. The finalise is one transaction: a failure at any of its steps leaves the account,
/// the open request, no ledger entry and an unfinished job; only a whole run changes all four.
#[tokio::test]
async fn the_finalise_commits_all_of_its_writes_or_none() {
    for step in [
        FinalizeStep::Lock,
        FinalizeStep::Requests,
        FinalizeStep::Ledger,
        FinalizeStep::Forget,
        FinalizeStep::Complete,
        FinalizeStep::Delete,
    ] {
        let h = Harness::new(None).await;
        let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
        let request = h.erasure_request(user).await;
        let job = h.freeze(user, Some(request), 1).await;
        h.run(&[job], h.finalizer(Some(step))).await;

        assert_eq!(h.status(job).await, JobStatus::Failed, "after {step:?}");
        assert_eq!(
            h.user_status(user).await.as_deref(),
            Some("erasing"),
            "after {step:?}: the account must stay, and frozen"
        );
        assert_eq!(
            h.request_status(request).await.0,
            "pending",
            "after {step:?}"
        );
        assert_eq!(h.ledger_rows().await, 0, "after {step:?}");
        let subject = sqlx::query_scalar::<_, Option<String>>(
            "SELECT subject_ref FROM dsr.jobs WHERE id = $1",
        )
        .bind(job.as_uuid())
        .fetch_one(h.pool())
        .await
        .expect("read");
        assert!(
            subject.is_some(),
            "after {step:?}: the subject was forgotten"
        );
    }

    let h = Harness::new(None).await;
    let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
    let request = h.erasure_request(user).await;
    let other = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO gdpr_requests (user_id, kind) VALUES ($1, 'access') RETURNING id",
    )
    .bind(user.as_uuid())
    .fetch_one(h.pool())
    .await
    .expect("request");
    let job = h.freeze(user, Some(request), 1).await;
    h.run(&[job], h.finalizer(None)).await;
    assert_eq!(h.status(job).await, JobStatus::Succeeded);
    assert_eq!(h.user_status(user).await, None);
    assert_eq!(
        h.request_status(request).await,
        (
            "completed".to_owned(),
            Some(erasure::ERASURE_CARRIED_OUT.to_owned())
        )
    );
    assert_eq!(
        h.request_status(other).await,
        (
            "completed".to_owned(),
            Some(erasure::CLOSED_BY_ERASURE.to_owned())
        )
    );
    assert_eq!(h.ledger_rows().await, 1);
}

/// Pins a failed erasure that reopened the account: a job that runs out of attempts leaves the
/// account frozen, never active, until an operator retries it; the retry then finishes it.
#[tokio::test]
async fn a_failed_erasure_keeps_the_account_frozen_until_retried() {
    let h = Harness::new(None).await;
    let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
    let job = h.freeze(user, None, 1).await;
    h.run(&[job], h.finalizer(Some(FinalizeStep::Delete))).await;
    assert_eq!(h.status(job).await, JobStatus::Failed);
    assert_eq!(h.user_status(user).await.as_deref(), Some("erasing"));
    let reinstated =
        tankovault_db::repo::user_admin::set_status(h.pool(), user, AccountStatus::Active, None)
            .await;
    assert!(reinstated.is_err(), "an erasing account was made active");

    assert!(
        h.store
            .retry_job(job, OffsetDateTime::now_utc())
            .await
            .expect("retry")
    );
    h.run(&[job], h.finalizer(None)).await;
    assert_eq!(h.status(job).await, JobStatus::Succeeded);
    assert_eq!(h.user_status(user).await, None);
}

/// Two erasures of the last two administrators racing past their freezes must not both finish:
/// the deployment would be left with nobody able to grant a permission.
#[tokio::test]
async fn the_last_two_administrators_cannot_both_be_erased() {
    let h = Harness::new(None).await;
    let a =
        h.db.seed_user(
            "admin-a",
            &[Permission::UsersPermissions],
            AccountStatus::Active,
        )
        .await;
    let b =
        h.db.seed_user(
            "admin-b",
            &[Permission::UsersPermissions],
            AccountStatus::Active,
        )
        .await;
    let job_a = h.freeze(a, None, 1).await;
    // The second freeze is refused now that `a` is frozen; simulate one that raced past it.
    let refused = {
        let freeze = Freeze {
            subject: b,
            actor: None,
            refuse_self: false,
            request: None,
            origin: Origin::Administrator,
            deadline: None,
            max_attempts: 1,
            singleton_class: TaskClass::new(SINGLETON_CLASS).expect("class"),
        };
        let mut tx = tankovault_db::begin(h.pool()).await.expect("begin");
        erasure::freeze(&mut tx, &freeze, OffsetDateTime::now_utc())
            .await
            .expect("freeze")
    };
    assert!(matches!(refused, FreezeOutcome::Refused(_)), "{refused:?}");
    sqlx::query("UPDATE users SET status = 'erasing' WHERE id = $1")
        .bind(b.as_uuid())
        .execute(h.pool())
        .await
        .expect("freeze b by hand");
    let job_b = JobId::new();
    h.store
        .create_job(
            NewJob {
                id: job_b,
                kind: JobKind::Erase,
                subject: Some(SubjectRef::new(b.as_uuid().to_string()).expect("subject")),
                external_ref: String::new(),
                priority: 0,
                deadline: None,
                as_of: OffsetDateTime::now_utc(),
                options: serde_json::json!({
                    "origin": "administrator", "actor": null, "request": null,
                    "administrator": true
                }),
                max_attempts: 1,
                singleton_class: TaskClass::new(SINGLETON_CLASS).expect("class"),
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("job b");

    h.run(&[job_a, job_b], h.finalizer(None)).await;
    let succeeded = [h.status(job_a).await, h.status(job_b).await]
        .into_iter()
        .filter(|s| *s == JobStatus::Succeeded)
        .count();
    assert!(succeeded < 2, "both administrators were erased");
    let left = [h.user_status(a).await, h.user_status(b).await]
        .into_iter()
        .flatten()
        .count();
    assert!(left >= 1);
}

async fn put(blobs: &dyn BlobStore, key: &str) {
    let key = BlobKey::new(key).expect("key");
    let body = futures::stream::once(async { Ok(Bytes::from_static(b"x")) });
    blobs.put_stream(&key, Box::pin(body)).await.expect("put");
}

async fn exists(blobs: &dyn BlobStore, key: &str) -> bool {
    blobs
        .head(&BlobKey::new(key).expect("key"))
        .await
        .expect("head")
        .is_some()
}

/// The freeze revokes every way back in, and the job ends the subject's running export and its
/// files before it erases anything.
#[tokio::test]
async fn the_freeze_revokes_sessions_and_the_job_cancels_exports() {
    let h = Harness::new(None).await;
    let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
    let u = user.as_uuid();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO tessera.sessions \
             (id, subject, jkt, created_at, absolute_expires_at, last_refreshed_at) \
           VALUES ('{u}', '{u}', 'test-jkt', now(), now() + interval '90 days', now()); \
         INSERT INTO tessera.refresh_tokens (id, session_id, token_hash, expires_at) \
           VALUES (gen_random_uuid(), '{u}', 'a', now() + interval '1 day'), \
                  (gen_random_uuid(), '{u}', 'b', now() + interval '1 day'); \
         INSERT INTO step_up_grants (user_id, token_hash, method, expires_at) \
           VALUES ('{u}', 'g', 'totp', now() + interval '1 hour');"
    )))
    .execute(h.pool())
    .await
    .expect("seed sessions");
    let export = JobId::new();
    h.store
        .create_job(
            NewJob {
                id: export,
                kind: JobKind::Export,
                subject: Some(SubjectRef::new(u.to_string()).expect("subject")),
                external_ref: String::new(),
                priority: 10,
                deadline: None,
                as_of: OffsetDateTime::now_utc(),
                options: serde_json::json!({}),
                max_attempts: 3,
                singleton_class: TaskClass::new("privacy.parked").expect("class"),
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("export");
    let part = format!("jobs/{export}/sections/profile/part-00000.ndjson");
    put(h.blobs.as_ref(), &part).await;

    let job = h.freeze(user, None, 3).await;
    let live: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM tessera.refresh_tokens WHERE session_id = $1 AND revoked_at IS NULL) \
              + (SELECT count(*) FROM tessera.sessions WHERE id = $1 AND revoked_at IS NULL) \
              + (SELECT count(*) FROM step_up_grants WHERE user_id = $1 AND revoked_at IS NULL)",
    )
    .bind(u)
    .fetch_one(h.pool())
    .await
    .expect("count");
    assert_eq!(live, 0, "a session or step-up survived the freeze");

    h.run(&[job], h.finalizer(None)).await;
    assert_eq!(h.status(job).await, JobStatus::Succeeded);
    assert_eq!(h.status(export).await, JobStatus::Cancelled);
    assert!(
        !exists(h.blobs.as_ref(), &part).await,
        "the export's part survived"
    );
}

/// No registered table, eraser, Redis key or job names `s` any more.
async fn assert_nothing_left(h: &Harness, client: &fred::clients::Client, s: Uuid) {
    for (table, column) in sections::claims() {
        let left: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE {column} = $1"
        )))
        .bind(s)
        .fetch_one(h.pool())
        .await
        .expect("count");
        assert_eq!(left, 0, "{table}.{column} still names the subject");
    }
    let subject_ref = SubjectRef::new(s.to_string()).expect("subject");
    let registry = h.registry();
    for section in registry.iter() {
        if matches!(
            section.erase_policy(),
            ErasePolicy::Explicit | ErasePolicy::External { .. }
        ) {
            let eraser = registry.eraser(section.name()).expect("an eraser");
            assert!(
                eraser.verify_erased(&subject_ref).await.expect("verify"),
                "section {} still holds the subject's data",
                section.name()
            );
        }
    }
    let keys = tankovault_service::redis::user_keys(client, &s.to_string())
        .await
        .expect("keys");
    assert!(keys.is_empty(), "redis still holds {keys:?}");
    let refs: i64 = sqlx::query_scalar("SELECT count(*) FROM dsr.jobs WHERE subject_ref = $1")
        .bind(s.to_string())
        .fetch_one(h.pool())
        .await
        .expect("count");
    assert_eq!(refs, 0, "a job still names the subject");
}

/// Everything about the subject is gone after the job, everywhere it was held, while the
/// retained audit trail survives pseudonymised and a bystander's data is untouched.
#[tokio::test]
async fn an_erasure_leaves_nothing_of_the_subject() {
    let client = redis().await;
    let h = Harness::new(Some(client.clone())).await;
    let fixture = privacy_fixture::seed(&h.db).await;
    let (subject, other) = (fixture.subject, fixture.other);
    let before = tankovault_db::repo::privacy::export_user_data(h.pool(), other)
        .await
        .expect("export");

    let s = subject.as_uuid();
    let _: () = client
        .set(
            format!("tankovault:ratelimit:global:u:{s}"),
            "1",
            None,
            None,
            false,
        )
        .await
        .expect("bucket");
    let _: () = client
        .set(
            format!("tankovault:stream-ticket:test-{s}"),
            s.to_string(),
            None,
            None,
            false,
        )
        .await
        .expect("ticket");
    let _: () = client
        .set(
            format!("tankovault:ratelimit:global:u:{}", other.as_uuid()),
            "1",
            None,
            None,
            false,
        )
        .await
        .expect("bystander bucket");

    let job = h.freeze(subject, None, 3).await;
    h.run(&[job], h.finalizer(None)).await;
    assert_eq!(h.status(job).await, JobStatus::Succeeded);

    assert_nothing_left(&h, &client, s).await;

    // Kept, pseudonymised: the actor is nulled; the target id, which no longer resolves to
    // anyone, stays so operators can follow the erasure's own audit trail by it.
    let audit: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT actor_id, target FROM audit_log WHERE action = 'test.self' AND target = $1",
    )
    .bind(s.to_string())
    .fetch_all(h.pool())
    .await
    .expect("audit");
    assert_eq!(audit, vec![(None, Some(s.to_string()))]);

    let after = tankovault_db::repo::privacy::export_user_data(h.pool(), other)
        .await
        .expect("export");
    let strip = |v: &serde_json::Value| {
        let mut v = v.clone();
        if let Some(o) = v.as_object_mut() {
            o.remove("exported_at");
            // The bystander's audit rows name the subject as a target; the export omits a
            // target that does not name its own subject either way.
        }
        privacy_fixture::normalise(&v)
    };
    assert_eq!(
        strip(&before),
        strip(&after),
        "the bystander's data changed"
    );
    let bystander = tankovault_service::redis::user_keys(&client, &other.as_uuid().to_string())
        .await
        .expect("keys");
    assert_eq!(bystander.len(), 1, "the bystander's bucket was deleted");
}

/// The blob-store ledger receives each finalised erasure, and the reconciler restores an entry
/// that is missing from it.
#[tokio::test]
async fn the_reconciler_restores_a_missing_ledger_entry() {
    let h = Harness::new(None).await;
    let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
    let job = h.freeze(user, None, 3).await;
    h.run(&[job], h.finalizer(None)).await;
    let digest = tankovault_auth::ledger::subject_digest(&ledger_key(), user.as_uuid());
    let present = |entries: Vec<tankovault_privacy::ledger::LedgerLine>| {
        entries.iter().any(|e| e.subject_hmac == digest)
    };
    assert!(present(h.ledger().entries().await.expect("entries")));

    h.blobs
        .delete(&object_for(OffsetDateTime::now_utc(), &digest).expect("key"))
        .await
        .expect("delete");
    assert!(!present(h.ledger().entries().await.expect("entries")));
    let reconciler = Reconciler {
        pool: h.pool().clone(),
        store: Arc::clone(&h.store),
        ledger: h.ledger(),
        audit: Arc::new(NoopAuditSink),
        retention: Duration::from_hours(400 * 24),
        interval: Duration::from_mins(1),
    };
    let report = reconciler
        .pass(OffsetDateTime::now_utc())
        .await
        .expect("pass");
    assert_eq!(report.copied, 1);
    assert!(present(h.ledger().entries().await.expect("entries")));
}

/// Pins a reconcile pass that stopped at the legacy migration: one unreadable legacy object made
/// every pass return before sweeping, copying missing entries and auditing failed erasures, and
/// every retry stopped at the same line. The pass now carries on, and keeps the source.
#[tokio::test]
async fn an_unreadable_legacy_object_does_not_stop_the_reconcile_pass() {
    let h = Harness::new(None).await;
    let erased = h.db.seed_user("erased", &[], AccountStatus::Active).await;
    let job = h.freeze(erased, None, 3).await;
    h.run(&[job], h.finalizer(None)).await;
    let digest = tankovault_auth::ledger::subject_digest(&ledger_key(), erased.as_uuid());
    let now = OffsetDateTime::now_utc();
    h.blobs
        .delete(&object_for(now, &digest).expect("key"))
        .await
        .expect("delete");

    let failing = h.db.seed_user("failing", &[], AccountStatus::Active).await;
    let failed = h.freeze(failing, None, 1).await;
    h.run(&[failed], h.finalizer(Some(FinalizeStep::Delete)))
        .await;
    assert_eq!(h.status(failed).await, JobStatus::Failed);

    let expired = object_for(
        time::macros::datetime!(2020-01-15 12:00 UTC),
        &"d".repeat(64),
    )
    .expect("key");
    h.blobs
        .put_stream(&expired, legacy_body(&["{}".to_owned()]))
        .await
        .expect("expired entry");
    let unreadable = legacy_object_for(now).expect("key");
    h.blobs
        .put_stream(&unreadable, legacy_body(&["{not json".to_owned()]))
        .await
        .expect("unreadable legacy");

    let reconciler = Reconciler {
        pool: h.pool().clone(),
        store: Arc::clone(&h.store),
        ledger: h.ledger(),
        audit: Arc::new(NoopAuditSink),
        retention: Duration::from_hours(400 * 24),
        interval: Duration::from_mins(1),
    };
    let report = reconciler.pass(now).await.expect("pass");
    assert_eq!(report.migrated, 0);
    assert_eq!(report.copied, 1, "the missing entry was not copied");
    assert_eq!(report.swept_objects, 1, "the expired entry was not swept");
    assert_eq!(report.audited, 1, "the failed erasure was not audited");
    assert!(
        h.blobs.head(&unreadable).await.expect("head").is_some(),
        "the unreadable source was deleted"
    );
    assert!(h.blobs.head(&expired).await.expect("head").is_none());
}

/// Pins the backup-restore resurrection: restoring a database backup taken before an erasure
/// brought the erased account back, with its ledger row gone too. The blob-store ledger is not
/// in the backup, and `reapply-erasures` erases the account again from it; a second run does
/// nothing more.
#[tokio::test]
async fn reapplying_the_ledger_erases_an_account_a_restore_brought_back() {
    reapply_after_restore(Harness::new(None).await).await;
}

/// The same restore, with the ledger in an S3-compatible bucket: `reapply-erasures` reads the
/// per-entry objects there as it reads them from a directory.
#[tokio::test]
async fn reapplying_an_s3_ledger_erases_an_account_a_restore_brought_back() {
    reapply_after_restore(Harness::on_s3().await).await;
}

async fn reapply_after_restore(h: Harness) {
    let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
    let job = h.freeze(user, None, 3).await;
    h.run(&[job], h.finalizer(None)).await;
    assert_eq!(h.user_status(user).await, None);

    // The restore: the account is back, and the ledger table is as old as the backup.
    sqlx::query("INSERT INTO users (id, email, username, password_hash) VALUES ($1, 'back@example.test', 'back', 'x')")
        .bind(user.as_uuid())
        .execute(h.pool())
        .await
        .expect("restore the account");
    sqlx::query("DELETE FROM privacy_erasure_ledger")
        .execute(h.pool())
        .await
        .expect("restore the ledger table");
    let bystander =
        h.db.seed_user("bystander", &[], AccountStatus::Active)
            .await;

    let report =
        tankovault_privacy::reapply::reapply_erasures(h.pool(), &h.ledger(), &ledger_key(), 3)
            .await
            .expect("reapply");
    assert_eq!(report.queued.len(), 1);
    let again =
        tankovault_privacy::reapply::reapply_erasures(h.pool(), &h.ledger(), &ledger_key(), 3)
            .await
            .expect("reapply twice");
    assert!(
        again.queued.is_empty(),
        "a second run queued {:?}",
        again.queued
    );
    assert_eq!(again.already_erasing, 1);

    h.run(&report.queued, h.finalizer(None)).await;
    assert_eq!(
        h.user_status(user).await,
        None,
        "the restored account survived"
    );
    assert_eq!(h.user_status(bystander).await.as_deref(), Some("active"));
    assert_eq!(h.ledger_rows().await, 1);
}

fn legacy_body(lines: &[String]) -> dsr_core::ByteStream {
    let body = Bytes::from(lines.join("\n") + "\n");
    Box::pin(futures::stream::once(async move { Ok(body) }))
}

/// Pins the one-time ledger migration: the monthly NDJSON objects earlier releases wrote are
/// split into one object per entry, each source deleted only after its entries read back, and
/// a second run changes nothing. Also pins an unreadable source that stopped the migration, so
/// every later source stayed unmigrated until an operator repaired it.
async fn legacy_ledger_migrates_once(blobs: Arc<dyn BlobStore>) {
    let ledger = BlobLedger::new(Arc::clone(&blobs));
    let march = time::macros::datetime!(2026-03-05 12:00 UTC);
    let april = time::macros::datetime!(2026-04-30 23:59 UTC);
    let entry = |digest: &str, at: OffsetDateTime| {
        format!(
            r#"{{"subject_hmac":"{digest}","erased_at":"{}"}}"#,
            at.format(&time::format_description::well_known::Rfc3339)
                .expect("format")
        )
    };
    let (a, b, c) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    blobs
        .put_stream(
            &legacy_object_for(march).expect("key"),
            legacy_body(&[entry(&a, march), entry(&b, march)]),
        )
        .await
        .expect("legacy march");
    blobs
        .put_stream(
            &legacy_object_for(april).expect("key"),
            legacy_body(&[entry(&c, april)]),
        )
        .await
        .expect("legacy april");
    let before = ledger.digests().await.expect("digests");
    assert_eq!(before.len(), 3, "legacy entries are read before migrating");

    let report = ledger.migrate_legacy().await.expect("migrate");
    assert_eq!(
        report,
        MigrationReport {
            objects: 2,
            entries: 3
        }
    );
    for (digest, at) in [(&a, march), (&b, march), (&c, april)] {
        assert!(
            blobs
                .head(&object_for(at, digest).expect("key"))
                .await
                .expect("head")
                .is_some(),
            "entry {digest} missing"
        );
    }
    for at in [march, april] {
        assert_eq!(
            blobs
                .head(&legacy_object_for(at).expect("key"))
                .await
                .expect("head"),
            None,
            "the legacy object was not deleted"
        );
    }
    assert_eq!(ledger.digests().await.expect("digests"), before);
    assert_eq!(
        ledger.migrate_legacy().await.expect("again"),
        MigrationReport::default()
    );
    assert_eq!(ledger.digests().await.expect("digests"), before);

    // A line that cannot be read keeps its whole source, so no entry is ever lost.
    let may = time::macros::datetime!(2026-05-01 0:00 UTC);
    let bad = legacy_object_for(may).expect("key");
    blobs
        .put_stream(&bad, legacy_body(&[entry(&a, may), "{not json".to_owned()]))
        .await
        .expect("bad legacy");
    // A later source still migrates past the unreadable one.
    let june = time::macros::datetime!(2026-06-10 8:00 UTC);
    let later = legacy_object_for(june).expect("key");
    blobs
        .put_stream(&later, legacy_body(&[entry(&b, june)]))
        .await
        .expect("june legacy");
    // Pins a legacy object holding an entry from another month: it panicked debug builds,
    // skipping every later source; it is now an error that leaves the object in place.
    let july = legacy_object_for(time::macros::datetime!(2026-07-01 0:00 UTC)).expect("key");
    let august = time::macros::datetime!(2026-08-02 0:00 UTC);
    blobs
        .put_stream(&july, legacy_body(&[entry(&c, august)]))
        .await
        .expect("misfiled legacy");
    assert!(ledger.migrate_legacy().await.is_err());
    assert!(blobs.head(&bad).await.expect("head").is_some());
    assert!(
        blobs.head(&july).await.expect("head").is_some(),
        "the misfiled source went"
    );
    assert_eq!(
        blobs.head(&later).await.expect("head"),
        None,
        "june was held back"
    );
    assert!(
        blobs
            .head(&object_for(june, &b).expect("key"))
            .await
            .expect("head")
            .is_some()
    );
}

#[tokio::test]
async fn the_legacy_ledger_migrates_once_on_a_filesystem_store() {
    let root = Scratch(std::env::temp_dir().join(format!("tv-ledger-{}", Uuid::new_v4())));
    let blobs: Arc<dyn BlobStore> = Arc::new(FsBlobStore::new(&root.0).expect("blob root"));
    legacy_ledger_migrates_once(blobs).await;
}

#[tokio::test]
async fn the_legacy_ledger_migrates_once_on_an_s3_store() {
    legacy_ledger_migrates_once(s3_blobs().await).await;
}
