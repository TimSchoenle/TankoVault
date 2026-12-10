//! The canonical series ⇆ external id correspondence, cached so a later sync skips matching.

use crate::error::DbResult;
use sqlx::PgExecutor;
use tankovault_domain::{SeriesId, UserId};
use uuid::Uuid;

/// Who asserted a mapping (`sync_mappings.origin`).
///
/// Only [`Self::is_trusted`] origins count as two series agreeing on a work: the user-library
/// resolver and the push-path search accept a fuzzy title match, and a wrong mapping read as
/// agreement turns an alias into an automatic merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappingOrigin {
    /// Written before origins were recorded, and not yet re-verified.
    Unknown,
    /// Enrichment fetched the record and its titles identify the series.
    EnrichmentVerified,
    /// A provider's page linked the tracker record.
    AdapterLink,
    /// The user-library resolver matched a remote entry by title.
    UserResolver,
    /// The push path found the record by searching.
    PushSearch,
    /// An operator set it.
    Operator,
}

impl MappingOrigin {
    /// Returns the stored slug.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::EnrichmentVerified => "enrichment_verified",
            Self::AdapterLink => "adapter_link",
            Self::UserResolver => "user_resolver",
            Self::PushSearch => "push_search",
            Self::Operator => "operator",
        }
    }

    /// Returns whether a mapping of this origin is matching evidence.
    #[must_use]
    pub const fn is_trusted(self) -> bool {
        matches!(
            self,
            Self::EnrichmentVerified | Self::AdapterLink | Self::Operator
        )
    }
}

/// Records (or refreshes) the mapping between a canonical series and its external id at `provider`.
/// Idempotent on `(series_id, provider)`.
///
/// Re-asserting the same id from a weaker origin keeps the trusted origin it already has; a
/// different id takes the new origin with it.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; a first mapping and a re-point are indistinguishably `Ok(())`.
pub async fn upsert_mapping<'e, E: PgExecutor<'e>>(
    exec: E,
    series_id: SeriesId,
    provider: &str,
    external_id: &str,
    origin: MappingOrigin,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO sync_mappings (series_id, provider, external_id, origin) \
         VALUES ($1,$2,$3,$4) \
         ON CONFLICT (series_id, provider) DO UPDATE \
            SET origin = CASE WHEN sync_mappings.external_id = EXCLUDED.external_id \
                               AND sync_mappings.origin IN \
                                   ('enrichment_verified', 'adapter_link', 'operator') \
                              THEN sync_mappings.origin ELSE EXCLUDED.origin END, \
                external_id = EXCLUDED.external_id, updated_at = now()",
        series_id.as_uuid(),
        provider,
        external_id,
        origin.as_str(),
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Resolves a provider's external id to a canonical series, if already mapped. Used to
/// short-circuit title re-matching on subsequent syncs.
///
/// Several series can map to one external id, since the primary key is `(series_id, provider)`,
/// so this picks the most recently confirmed: which duplicate a reconciliation drives must not
/// vary between runs. [`mapping_linked_series`] reaches the others. `None` sends the caller to
/// title matching.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; unmapped is `Ok(None)`, sending the caller to title-matching.
pub async fn mapping_series_for_external<'e, E: PgExecutor<'e>>(
    exec: E,
    provider: &str,
    external_id: &str,
) -> DbResult<Option<SeriesId>> {
    let id = sqlx::query_scalar!(
        "SELECT series_id FROM sync_mappings WHERE provider = $1 AND external_id = $2 \
         ORDER BY updated_at DESC, series_id LIMIT 1",
        provider,
        external_id,
    )
    .fetch_optional(exec)
    .await?;
    Ok(id.map(SeriesId::from_uuid))
}

/// Returns every canonical series mapped to one external id at `provider`, the *linked group*.
///
/// Catalogue duplicates routinely resolve onto one remote work, and the remote holds a single
/// entry for all of them, so a value settled for that entry is settled for every member. A
/// caller that touches only the series it started from leaves the rest permanently stale: the
/// remote-driven reconciliation pass drives one member and the local-driven pass skips the
/// others as already handled.
///
/// Ordered so a run's choice of member is reproducible.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unmapped external id is an empty `Vec`.
pub async fn mapping_linked_series<'e, E: PgExecutor<'e>>(
    exec: E,
    provider: &str,
    external_id: &str,
) -> DbResult<Vec<SeriesId>> {
    let ids = sqlx::query_scalar!(
        "SELECT series_id FROM sync_mappings WHERE provider = $1 AND external_id = $2 \
         ORDER BY updated_at DESC, series_id",
        provider,
        external_id,
    )
    .fetch_all(exec)
    .await?;
    Ok(ids.into_iter().map(SeriesId::from_uuid).collect())
}

/// Resolves a canonical series to its external id at `provider`, if mapped. Used by push to target
/// the correct remote entry.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; unmapped is `Ok(None)`.
pub async fn mapping_external_for_series<'e, E: PgExecutor<'e>>(
    exec: E,
    series_id: SeriesId,
    provider: &str,
) -> DbResult<Option<String>> {
    let ext = sqlx::query_scalar!(
        "SELECT external_id FROM sync_mappings WHERE series_id = $1 AND provider = $2",
        series_id.as_uuid(),
        provider,
    )
    .fetch_optional(exec)
    .await?;
    Ok(ext)
}

/// Lists the provider slugs a user has linked an account for.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; no accounts is an empty `Vec`.
pub async fn list_linked_providers<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
) -> DbResult<Vec<String>> {
    let providers = sqlx::query_scalar!(
        "SELECT provider FROM external_accounts WHERE user_id = $1 ORDER BY provider",
        user_id.as_uuid(),
    )
    .fetch_all(exec)
    .await?;
    Ok(providers)
}

/// Removes a series↔external mapping for `provider`, returning `true` if a row was removed. The
/// next pull or push re-resolves the series from scratch, by title match or search.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; nothing to remove is `Ok(false)`, not
/// [`crate::DbError::NotFound`].
pub async fn delete_mapping<'e, E: PgExecutor<'e>>(
    exec: E,
    series_id: SeriesId,
    provider: &str,
) -> DbResult<bool> {
    let result = sqlx::query!(
        "DELETE FROM sync_mappings WHERE series_id = $1 AND provider = $2",
        series_id.as_uuid(),
        provider,
    )
    .execute(exec)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Stamps a mapping that re-verification confirmed as `enrichment_verified`, if run `run` still
/// holds the re-verification claim. An operator's mapping keeps its origin.
///
/// Returns `false` when the claim was taken over: the claim row is locked in the same
/// transaction, so a stalled run cannot stamp after another run took over.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn stamp_mapping_verified(
    pool: &sqlx::PgPool,
    run: Uuid,
    series_id: SeriesId,
    provider: &str,
    external_id: &str,
) -> DbResult<bool> {
    let mut tx = pool.begin().await?;
    let held = sqlx::query_scalar!(
        "SELECT id FROM mapping_reverify_state WHERE id AND running AND run_id = $1 FOR UPDATE",
        run,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if held.is_none() {
        return Ok(false);
    }
    sqlx::query!(
        "UPDATE sync_mappings SET origin = 'enrichment_verified' \
          WHERE series_id = $1 AND provider = $2 AND external_id = $3 AND origin <> 'operator'",
        series_id.as_uuid(),
        provider,
        external_id,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Records or refreshes the mapping for several series in one statement, the batched form of
/// [`upsert_mapping`].
///
/// `DISTINCT ON (series_id) … ORDER BY ord DESC` is required: two remote ids resolving to one
/// series would otherwise abort the statement instead of letting the last win.
///
/// One unknown `series_id` fails the whole batch; an empty `pairs` issues no statement.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an empty `pairs` is `Ok(())` with no round trip.
pub async fn upsert_mappings<'e, E: PgExecutor<'e>>(
    exec: E,
    provider: &str,
    pairs: &[(SeriesId, String)],
    origin: MappingOrigin,
) -> DbResult<()> {
    if pairs.is_empty() {
        return Ok(());
    }
    let series_ids: Vec<Uuid> = pairs.iter().map(|(s, _)| s.as_uuid()).collect();
    let external_ids: Vec<String> = pairs.iter().map(|(_, e)| e.clone()).collect();
    sqlx::query!(
        "INSERT INTO sync_mappings (series_id, provider, external_id, origin) \
         SELECT DISTINCT ON (series_id) series_id, $1, external_id, $4 \
         FROM UNNEST($2::uuid[], $3::text[]) WITH ORDINALITY \
              AS t(series_id, external_id, ord) \
         ORDER BY series_id, ord DESC \
         ON CONFLICT (series_id, provider) DO UPDATE \
            SET origin = CASE WHEN sync_mappings.external_id = EXCLUDED.external_id \
                               AND sync_mappings.origin IN \
                                   ('enrichment_verified', 'adapter_link', 'operator') \
                              THEN sync_mappings.origin ELSE EXCLUDED.origin END, \
                external_id = EXCLUDED.external_id, updated_at = now()",
        provider,
        &series_ids,
        &external_ids,
        origin.as_str(),
    )
    .execute(exec)
    .await?;
    Ok(())
}
