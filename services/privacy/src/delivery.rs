//! Tells an export's subject that it is ready: an in-app notification, and its live push.
//!
//! In-app only. An operator-started export is announced to its subject too, never to the operator.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tabula_core::{ClaimedTask, SectionError};
use tabula_store_pg::PgJobStore;
use tankovault_bus::Bus;
use tankovault_config::{NatsConfig, ResolvedTls};
use tankovault_contracts::messages::UserNotification;
use tankovault_db::PgPool;
use tankovault_db::repo::tracking::{self, CreatedNotification};
use tankovault_domain::{NotificationKind, UserId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::OnceCell;
use uuid::Uuid;

/// How long one push waits for the broker.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Writes the notification row and pushes it to the subject's open sessions.
#[derive(Clone)]
pub struct Delivery {
    pool: PgPool,
    store: Arc<PgJobStore>,
    bus: Option<Arc<LiveBus>>,
}

/// The broker, connected on first use and retried until it answers, so one that is down when this
/// service starts only costs the pushes it misses.
pub struct LiveBus {
    nats: NatsConfig,
    tls: Option<ResolvedTls>,
    bus: OnceCell<Bus>,
}

impl LiveBus {
    /// Describes the broker without connecting to it.
    #[must_use]
    pub fn new(nats: NatsConfig, tls: Option<ResolvedTls>) -> Self {
        Self {
            nats,
            tls,
            bus: OnceCell::new(),
        }
    }

    async fn get(&self) -> Option<&Bus> {
        let connect = self
            .bus
            .get_or_try_init(|| Bus::connect(&self.nats.url, self.tls.as_ref()));
        match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
            Ok(Ok(bus)) => Some(bus),
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "NATS unreachable; skipping live push");
                None
            }
            Err(_) => {
                tracing::warn!("NATS did not answer in time; skipping live push");
                None
            }
        }
    }
}

impl Delivery {
    /// Delivers through `pool`, and live through `bus` when there is one.
    #[must_use]
    pub fn new(pool: PgPool, store: Arc<PgJobStore>, bus: Option<LiveBus>) -> Self {
        let bus = bus.map(Arc::new);
        Self { pool, store, bus }
    }

    /// Whether the task's subject still has an account that is not being erased.
    ///
    /// # Errors
    /// As [`Self::notify`].
    pub async fn subject_exists(&self, task: &ClaimedTask) -> Result<bool, SectionError> {
        let principal =
            tankovault_db::repo::permissions::resolve(&self.pool, subject_of(task)?).await;
        Ok(principal
            .map_err(|e| {
                tracing::warn!(error = %e, "could not look up an export's subject");
                SectionError::transient("the account could not be looked up")
            })?
            .is_some_and(|p| p.status != tankovault_domain::AccountStatus::Erasing))
    }

    /// Notifies the task's subject once, however often the task is retried. Does nothing when the
    /// account is gone or nothing is left to download.
    ///
    /// # Errors
    /// A permanent error for a subject that is not a user id, a transient one when a store fails.
    pub async fn notify(&self, task: &ClaimedTask) -> Result<(), SectionError> {
        let subject = subject_of(task)?;
        let artifacts = self
            .store
            .artifacts(&[task.job_id])
            .await
            .map_err(|e| transient(&e))?
            .remove(&task.job_id)
            .unwrap_or_default();
        let live: Vec<_> = artifacts.iter().filter(|a| a.purged_at.is_none()).collect();
        let Some(expires_at) = live.iter().map(|a| a.expires_at).min() else {
            tracing::info!(job = %task.job_id, "export has nothing left to announce");
            return Ok(());
        };
        // Never data, a URL or a ticket: the row is listed, exported and pushed.
        let payload = json!({
            "job_id": task.job_id.as_uuid(),
            "volumes": live.len(),
            "expires_at": expires_at.format(&Rfc3339).map_err(|e| transient(&e))?,
        });
        let created = tracking::notification_insert_once(
            &self.pool,
            subject,
            NotificationKind::PrivacyExportReady.as_str(),
            &format!("privacy_export:{}", task.job_id),
            &payload,
        )
        .await
        .map_err(|e| transient(&e))?;
        if let (Some(created), Some(bus)) = (created, self.bus.as_deref()) {
            self.push(bus, created).await;
        }
        Ok(())
    }

    /// Best effort: the row is the durable copy.
    async fn push(&self, bus: &LiveBus, created: CreatedNotification) {
        let Some(bus) = bus.get().await else {
            return;
        };
        let counts =
            match tracking::notifications_unread_counts(&self.pool, &[created.user_id]).await {
                Ok(counts) => counts,
                Err(e) => {
                    tracing::warn!(error = %e, "unread-count query failed; skipping live push");
                    return;
                }
            };
        let live = UserNotification {
            user_id: created.user_id,
            notification_id: created.notification_id.as_uuid(),
            kind: NotificationKind::PrivacyExportReady.to_string(),
            payload: created.payload,
            created_at: OffsetDateTime::now_utc(),
            unread_count: counts.get(&created.user_id).copied().unwrap_or(0),
        };
        if let Err(e) = bus.publish_user_notification(&live).await {
            tracing::warn!(error = %e, "live notification push failed");
        }
    }
}

fn subject_of(task: &ClaimedTask) -> Result<UserId, SectionError> {
    task.subject
        .as_ref()
        .and_then(|s| Uuid::parse_str(s.id()).ok())
        .map(UserId::from_uuid)
        .ok_or_else(|| SectionError::permanent("the export has no subject"))
}

/// The detail goes to the log, not to the job: a job's error is shown to its subject.
fn transient(err: &dyn std::fmt::Display) -> SectionError {
    tracing::warn!(error = %err, "export delivery failed");
    SectionError::transient("the notification could not be written")
}
