//! Account erasure end to end: freeze, batched erase, verify, the atomic finalise, tabula's ledger
//! and its re-application after a restore. Needs Docker (Postgres, and Redis for the key checks).
#![cfg(feature = "integration")]

use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use fred::interfaces::KeysInterface as _;
use secrecy::SecretBox;
use tabula_blob::{FsBlobStore, ObjectBlobStore, S3Settings};
use tabula_core::{
    BlobKey, BlobStore, Clock, EraseContext, ErasePolicy, JobId, JobKind, JobStatus, JobStore,
    LedgerKey, NewJob, SectionEraser, SectionRegistry, SubjectRef, TaskClass, WorkerProfile,
};
use tabula_runtime::{BlobLedger, LedgerKeeper, RuntimeConfig, SystemClock, Worker};
use tabula_store_pg::{PgJobStore, PgStoreConfig};
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::erasure::{self, Freeze, FreezeOutcome, Origin};
use tankovault_db::repo::privacy::sections::{
    self, EraseSettings, HEAVY_CLASS, LIGHT_CLASS, SINGLETON_CLASS, SectionSettings,
};
use tankovault_domain::{AccountStatus, Permission, UserId};
use tankovault_privacy::erasure::{
    EraseFinalizer, FinalizeStep, JobBlobsEraser, LinkedAccountsEraser, RedisEraser,
};
use tankovault_privacy::upkeep::Upkeep;
use tankovault_service::CancellationToken;
use tankovault_service::audit::NoopAuditSink;
use tankovault_test_support::{TestDb, privacy_fixture};
use time::OffsetDateTime;
use uuid::Uuid;

fn ledger_key() -> Arc<LedgerKey> {
    let bytes: Box<[u8]> = (1..=32).collect();
    Arc::new(LedgerKey::new(SecretBox::new(bytes)).expect("ledger key"))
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
    Arc::new(ObjectBlobStore::s3(&settings).expect("s3 client"))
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

    fn keeper(&self) -> LedgerKeeper {
        LedgerKeeper::new(
            Arc::clone(&self.store) as Arc<dyn JobStore>,
            self.ledger(),
            Arc::new(SystemClock),
            Duration::from_hours(400 * 24),
            Duration::from_mins(1),
        )
    }

    fn finalizer(fail_after: Option<FinalizeStep>) -> EraseFinalizer {
        EraseFinalizer {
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
        let profile = WorkerProfile::new(
            [SINGLETON_CLASS, LIGHT_CLASS, HEAVY_CLASS]
                .into_iter()
                .map(|c| TaskClass::new(c).expect("class"))
                .collect(),
            NonZeroU32::new(4).expect("nonzero"),
            u64::MAX >> 1,
            Duration::from_secs(10),
        );
        let mut config = RuntimeConfig::new(
            TaskClass::new(LIGHT_CLASS).expect("class"),
            TaskClass::new(HEAVY_CLASS).expect("class"),
            50_000,
        );
        config.poll_min = Duration::from_millis(10);
        config.poll_max = Duration::from_millis(50);
        let worker = Worker::new(
            Arc::clone(&self.store) as Arc<dyn JobStore>,
            Arc::clone(&self.blobs),
            self.registry(),
            profile,
            Arc::new(SystemClock),
            config,
        )
        .with_finalizer(Arc::new(finalizer))
        .with_erasure_ledger(ledger_key());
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
        sqlx::query_scalar("SELECT count(*) FROM tabula.erasure_ledger")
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
        FinalizeStep::Forget,
        FinalizeStep::Complete,
        FinalizeStep::Delete,
    ] {
        let h = Harness::new(None).await;
        let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
        let request = h.erasure_request(user).await;
        let job = h.freeze(user, Some(request), 1).await;
        h.run(&[job], Harness::finalizer(Some(step))).await;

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
            "SELECT subject_ref FROM tabula.jobs WHERE id = $1",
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
    h.run(&[job], Harness::finalizer(None)).await;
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
    h.run(&[job], Harness::finalizer(Some(FinalizeStep::Delete)))
        .await;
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
    h.run(&[job], Harness::finalizer(None)).await;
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
            {
                let mut job = NewJob::new(
                    JobKind::Erase,
                    Some(SubjectRef::new(b.as_uuid().to_string()).expect("subject")),
                    String::new(),
                    OffsetDateTime::now_utc(),
                    TaskClass::new(SINGLETON_CLASS).expect("class"),
                );
                job.id = job_b;
                job.options = serde_json::json!({
                    "origin": "administrator", "actor": null, "request": null,
                    "administrator": true
                });
                job.max_attempts = 1;
                job
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("job b");

    h.run(&[job_a, job_b], Harness::finalizer(None)).await;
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
            {
                let mut job = NewJob::new(
                    JobKind::Export,
                    Some(SubjectRef::new(u.to_string()).expect("subject")),
                    String::new(),
                    OffsetDateTime::now_utc(),
                    TaskClass::new("privacy.parked").expect("class"),
                );
                job.id = export;
                job.priority = 10;
                job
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

    h.run(&[job], Harness::finalizer(None)).await;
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
            let cx = EraseContext::new(
                &subject_ref,
                OffsetDateTime::now_utc(),
                JobId::new(),
                1,
                CancellationToken::new(),
            );
            assert!(
                eraser.verify_erased(&cx).await.expect("verify"),
                "section {} still holds the subject's data",
                section.name()
            );
        }
    }
    let keys = tankovault_service::redis::user_keys(client, &s.to_string())
        .await
        .expect("keys");
    assert!(keys.is_empty(), "redis still holds {keys:?}");
    let refs: i64 = sqlx::query_scalar("SELECT count(*) FROM tabula.jobs WHERE subject_ref = $1")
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
    h.run(&[job], Harness::finalizer(None)).await;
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

/// tabula's keeper copies each finalised erasure into the blob-store ledger, and copies it again
/// when the object goes missing.
#[tokio::test]
async fn the_keeper_restores_a_missing_ledger_object() {
    let h = Harness::new(None).await;
    let user = h.db.seed_user("subject", &[], AccountStatus::Active).await;
    let job = h.freeze(user, None, 3).await;
    h.run(&[job], Harness::finalizer(None)).await;
    let subject = SubjectRef::new(user.as_uuid().to_string()).expect("subject");
    let entry = (subject.tenant().clone(), ledger_key().digest(&subject));

    assert_eq!(h.keeper().pass().await.expect("pass").copied, 1);
    assert!(h.ledger().recorded().await.expect("read").contains(&entry));
    for object in h.ledger().objects().await.expect("objects") {
        h.blobs.delete(&object).await.expect("delete");
    }
    assert!(!h.ledger().recorded().await.expect("read").contains(&entry));
    assert_eq!(h.keeper().pass().await.expect("pass").copied, 1);
    assert!(h.ledger().recorded().await.expect("read").contains(&entry));
}

/// The upkeep pass audits an erasure that ran out of attempts.
#[tokio::test]
async fn the_upkeep_pass_audits_a_failed_erasure() {
    let h = Harness::new(None).await;
    let failing = h.db.seed_user("failing", &[], AccountStatus::Active).await;
    let failed = h.freeze(failing, None, 1).await;
    h.run(&[failed], Harness::finalizer(Some(FinalizeStep::Delete)))
        .await;
    assert_eq!(h.status(failed).await, JobStatus::Failed);

    let upkeep = Upkeep {
        pool: h.pool().clone(),
        store: Arc::clone(&h.store),
        audit: Arc::new(NoopAuditSink),
        lookback: Duration::from_hours(1),
        interval: Duration::from_mins(1),
    };
    let report = upkeep.pass(OffsetDateTime::now_utc()).await.expect("pass");
    assert_eq!(report.audited, 1, "the failed erasure was not audited");
}

/// Pins the backup-restore resurrection: restoring a database backup taken before an erasure
/// brought the erased account back, with its ledger row gone too. The blob-store copy is not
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
    h.run(&[job], Harness::finalizer(None)).await;
    assert_eq!(h.user_status(user).await, None);
    h.keeper()
        .pass()
        .await
        .expect("copy the ledger into the blob store");

    // The restore: the account is back, and the ledger table is as old as the backup.
    sqlx::query("INSERT INTO users (id, email, username, password_hash) VALUES ($1, 'back@example.test', 'back', 'x')")
        .bind(user.as_uuid())
        .execute(h.pool())
        .await
        .expect("restore the account");
    sqlx::query("DELETE FROM tabula.erasure_ledger")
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

    h.run(&report.queued, Harness::finalizer(None)).await;
    assert_eq!(
        h.user_status(user).await,
        None,
        "the restored account survived"
    );
    assert_eq!(h.user_status(bystander).await.as_deref(), Some("active"));
    assert_eq!(h.ledger_rows().await, 1);
}
