//! The operator's catalogue maintenance reads and the destructive writes behind them: the
//! series list an operator triages from, the deployment-wide totals, bulk deletion, and the
//! purge.
//!
//! Everything here deletes through `series` and `chapters`, never `TRUNCATE … CASCADE`, so the
//! declared `ON DELETE` action decides each dependant's fate. A cascade would ignore it and
//! empty `sync_decisions`, `sync_history` and `sync_remote_entries`, journals that are
//! `ON DELETE SET NULL` so they outlive the rows they mention.
//!
//! A purge empties the *catalogue* and leaves the `tags` and `authors` vocabularies standing:
//! no foreign key reaches them from `series`, both are small, and the next scan reuses their
//! slugs.
//!
//! A series' chapter count here is the sum of `series_sources.chapter_count` over its sources,
//! never a count of `chapters` rows. The browse filters use the largest single source's count
//! and the series page counts distinct whole chapters, so the three figures can differ.

use crate::error::DbResult;
use crate::repo::like;
use sqlx::{Connection as _, FromRow, PgConnection, PgExecutor, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Which rows a maintenance listing is narrowed to.
///
/// Named states, not free-form predicates: each is a shape of junk an operator hunts for here,
/// such as a series no provider carries or one carried but never populated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeriesHealth {
    /// No health constraint.
    #[default]
    Any,
    /// No `series_sources` row at all: nothing will ever scan it again.
    Orphaned,
    /// Sourced, but no chapter has ever been discovered.
    Empty,
}

/// What the maintenance listing is asking for.
#[derive(Debug, Clone, Default)]
pub struct MaintenanceFilter {
    /// Case-insensitive substring of the canonical title. Empty lists everything.
    pub search: String,
    /// Restrict to series carried by this provider slug.
    pub provider_slug: Option<String>,
    /// Which shape of junk to hunt for.
    pub health: SeriesHealth,
    /// Rows per page.
    pub limit: i64,
    /// Rows to skip.
    pub offset: i64,
}

/// One row of the maintenance list: what the series is, and how much would go with it.
#[derive(Debug, Clone)]
pub struct MaintenanceRow {
    /// The series, which is what a deletion names.
    pub id: Uuid,
    /// Its title, so an operator can recognise what they are about to delete.
    pub canonical_title: String,
    /// Its medium, as a text-cast token.
    pub content_type: String,
    /// Its publication status, as a text-cast token.
    pub status: String,
    /// Its year, `None` when the catalogue has none.
    pub release_year: Option<i32>,
    /// Slugs of every provider carrying this series, so the operator can see what a deletion
    /// would have to be re-scanned from.
    pub providers: Vec<String>,
    /// Provider pages under it.
    pub source_count: i64,
    /// Chapter links under those pages.
    pub chapter_count: i64,
    /// Readers with this series on a watchlist: the part of the blast radius a rescan cannot
    /// restore.
    pub watcher_count: i64,
    /// When the series was created.
    pub created_at: OffsetDateTime,
    /// When it was last written, which is how stale a row reads.
    pub updated_at: OffsetDateTime,
}

/// A page of the maintenance list plus the unfiltered-by-page total.
pub struct MaintenancePage {
    /// The page, in the listing's order.
    pub items: Vec<MaintenanceRow>,
    /// Rows the filter matched, ignoring `limit` and `offset`.
    pub total: i64,
}

/// The deployment-wide totals the purge panel states its blast radius from.
#[derive(Debug, Clone, FromRow)]
pub struct CatalogueTotals {
    /// Canonical series held.
    pub series_total: i64,
    /// Provider pages held.
    pub sources_total: i64,
    /// Chapter links held.
    pub chapters_total: i64,
    /// Series with no source row left.
    pub orphaned_series: i64,
    /// Series with a source but no chapter.
    pub empty_series: i64,
    /// Watchlist entries that a full purge would take with it.
    pub watchlist_entries: i64,
    /// Reading positions that a full purge would take with it.
    pub progress_rows: i64,
}

/// What a deletion actually removed, per table.
///
/// Counted before the delete, since `rows_affected` reports only the rows the statement named
/// and nothing about what cascaded.
#[derive(Debug, Clone, Copy, Default, FromRow)]
pub struct DeletionReport {
    /// Series rows removed.
    pub series: i64,
    /// Provider pages that cascaded away with them.
    pub sources: i64,
    /// Chapter links that cascaded away.
    pub chapters: i64,
    /// Watchlist entries that cascaded away. Not re-scannable.
    pub watchlist_entries: i64,
    /// Reading positions that cascaded away. Not re-scannable.
    pub progress_rows: i64,
}

impl std::ops::AddAssign for DeletionReport {
    fn add_assign(&mut self, other: Self) {
        self.series += other.series;
        self.sources += other.sources;
        self.chapters += other.chapters;
        self.watchlist_entries += other.watchlist_entries;
        self.progress_rows += other.progress_rows;
    }
}

/// Lists the catalogue for maintenance, newest first.
///
/// Ordered by `created_at DESC` and not sortable: the panel narrows with the health filter, and
/// a bound sort key would put a `CASE` in the `ORDER BY` that no index can serve.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; a filter matching nothing is `{items: [], total: 0}`.
pub async fn list_for_maintenance(
    pool: &PgPool,
    filter: &MaintenanceFilter,
) -> DbResult<MaintenancePage> {
    #[derive(FromRow)]
    struct Row {
        id: Uuid,
        canonical_title: String,
        content_type: String,
        status: String,
        release_year: Option<i32>,
        providers: Vec<String>,
        source_count: i64,
        chapter_count: i64,
        watcher_count: i64,
        created_at: OffsetDateTime,
        updated_at: OffsetDateTime,
        total: i64,
    }

    let search = filter.search.trim();
    let pattern = Some(search)
        .filter(|s| !s.is_empty())
        .map(like::contains_pattern);
    let orphaned = filter.health == SeriesHealth::Orphaned;
    let empty = filter.health == SeriesHealth::Empty;

    // One aggregate pass over `series_sources`, not a correlated `EXISTS` per predicate: the
    // three filters and three display columns want the same per-series rollup, and six
    // semi-joins would each be charged against every row of `series`.
    //
    // `matched` then carries the predicate once, so the page and the total cannot disagree about
    // what "matching" means. Same shape as `repo::user_admin::directory`.
    let rows = sqlx::query_as!(
        Row,
        "WITH carried AS ( \
             SELECT ss.series_id, \
                    count(*) AS sources, \
                    COALESCE(sum(ss.chapter_count), 0)::bigint AS chapters, \
                    array_agg(DISTINCT p.slug) AS slugs \
             FROM series_sources ss JOIN providers p ON p.id = ss.provider_id \
             GROUP BY ss.series_id \
         ), matched AS ( \
             SELECT s.id, s.created_at FROM series s \
             LEFT JOIN carried c ON c.series_id = s.id \
             WHERE ($1::text IS NULL OR s.canonical_title ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR $2 = ANY(c.slugs)) \
               AND (NOT $3::bool OR c.series_id IS NULL) \
               AND (NOT $4::bool OR (c.series_id IS NOT NULL AND c.chapters = 0)) \
         ), page AS ( \
             SELECT id FROM matched ORDER BY created_at DESC, id LIMIT $5 OFFSET $6 \
         ) \
         SELECT s.id, s.canonical_title, \
                s.content_type::text AS \"content_type!\", \
                s.status::text AS \"status!\", \
                s.release_year, s.created_at, s.updated_at, \
                COALESCE(c.slugs, ARRAY[]::text[]) AS \"providers!\", \
                COALESCE(c.sources, 0) AS \"source_count!\", \
                COALESCE(c.chapters, 0) AS \"chapter_count!\", \
                w.count AS \"watcher_count!\", \
                (SELECT count(*) FROM matched) AS \"total!\" \
         FROM page \
         JOIN series s ON s.id = page.id \
         LEFT JOIN carried c ON c.series_id = s.id \
         CROSS JOIN LATERAL ( \
             SELECT count(*) FROM watchlist_entries we WHERE we.series_id = s.id \
         ) AS w(count) \
         ORDER BY s.created_at DESC, s.id",
        pattern,
        filter.provider_slug.as_deref(),
        orphaned,
        empty,
        filter.limit,
        filter.offset,
    )
    .fetch_all(pool)
    .await?;

    // With no rows there is nothing to read the total from, and it is 0 by definition.
    let total = rows.first().map_or(0, |r| r.total);
    Ok(MaintenancePage {
        total,
        items: rows
            .into_iter()
            .map(|r| MaintenanceRow {
                id: r.id,
                canonical_title: r.canonical_title,
                content_type: r.content_type,
                status: r.status,
                release_year: r.release_year,
                providers: r.providers,
                source_count: r.source_count,
                chapter_count: r.chapter_count,
                watcher_count: r.watcher_count,
                created_at: r.created_at,
                updated_at: r.updated_at,
            })
            .collect(),
    })
}

/// Returns the deployment-wide catalogue totals, for the purge panel's stated blast radius.
///
/// The two junk counts share one rollup, so the answer costs one pass over `series_sources` and
/// one join. Every column is a scalar subquery, so an empty catalogue yields zeros.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; every column is a scalar subquery, so an empty catalogue yields
/// zeros instead of [`crate::DbError::NotFound`].
pub async fn totals<'e, E: PgExecutor<'e>>(exec: E) -> DbResult<CatalogueTotals> {
    let totals = sqlx::query_as!(
        CatalogueTotals,
        "WITH carried AS ( \
             SELECT ss.series_id, COALESCE(sum(ss.chapter_count), 0)::bigint AS chapters \
             FROM series_sources ss GROUP BY ss.series_id \
         ), health AS ( \
             SELECT (c.series_id IS NULL) AS orphaned, \
                    (c.series_id IS NOT NULL AND c.chapters = 0) AS empty \
             FROM series s LEFT JOIN carried c ON c.series_id = s.id \
         ) \
         SELECT \
           (SELECT count(*) FROM health) AS \"series_total!\", \
           (SELECT count(*) FROM series_sources) AS \"sources_total!\", \
           (SELECT COALESCE(sum(chapters), 0)::int8 FROM chapter_rollup) AS \"chapters_total!\", \
           (SELECT count(*) FROM health WHERE orphaned) AS \"orphaned_series!\", \
           (SELECT count(*) FROM health WHERE empty) AS \"empty_series!\", \
           (SELECT count(*) FROM watchlist_entries) AS \"watchlist_entries!\", \
           (SELECT count(*) FROM read_progress) AS \"progress_rows!\""
    )
    .fetch_one(exec)
    .await?;
    Ok(totals)
}

/// Deletes the named series, and everything the schema hangs off them.
///
/// One transaction, since a half-applied bulk delete would leave no way to tell which half. Ids
/// naming nothing are skipped, so a bulk delete racing a merge does not fail wholesale.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn delete_series(conn: &mut PgConnection, ids: &[Uuid]) -> DbResult<DeletionReport> {
    if ids.is_empty() {
        return Ok(DeletionReport::default());
    }
    let mut tx = conn.begin().await?;
    let report = measure(&mut tx, ids).await?;
    sqlx::query!("DELETE FROM series WHERE id = ANY($1)", ids)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(report)
}

/// Deletes up to `batch` series, oldest first, and reports how many are left.
///
/// Batched, not one `DELETE FROM series`: a full catalogue cascades into a dozen tables, and one
/// transaction over all of it would hold row locks against every running scan for minutes. Each
/// call is its own transaction, so the purge is resumable; the caller repeats until `remaining`
/// reaches zero.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn purge_series_batch(
    conn: &mut PgConnection,
    batch: i64,
) -> DbResult<(DeletionReport, i64)> {
    let ids: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM series ORDER BY created_at LIMIT $1",
        batch.max(1)
    )
    .fetch_all(&mut *conn)
    .await?;

    let report = delete_series(conn, &ids).await?;
    let remaining = sqlx::query_scalar!("SELECT count(*) AS \"count!\" FROM series")
        .fetch_one(&mut *conn)
        .await?;
    Ok((report, remaining))
}

/// Deletes up to `batch` chapters and reports how many are left.
///
/// Series and their sources survive, so the next scan refills them. Batched for the same reason
/// as [`purge_series_batch`].
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn purge_chapters_batch(
    conn: &mut PgConnection,
    batch: i64,
) -> DbResult<(DeletionReport, i64)> {
    let deleted = sqlx::query!(
        // `ctid`, not a key: the primary key is the two-column `(series_source_id, number_milli)`,
        // which cannot go through an `IN` as one scalar, and a physical-order batch is the
        // cheapest thing to delete.
        "DELETE FROM chapters WHERE ctid IN (SELECT ctid FROM chapters LIMIT $1)",
        batch.max(1)
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();

    let remaining = sqlx::query_scalar!(
        "SELECT COALESCE(sum(chapters), 0)::int8 AS \"count!\" FROM chapter_rollup"
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok((
        DeletionReport {
            chapters: i64::try_from(deleted).unwrap_or(i64::MAX),
            ..DeletionReport::default()
        },
        remaining,
    ))
}

/// Counts what deleting `ids` will take with it, from inside the deleting transaction.
async fn measure(conn: &mut PgConnection, ids: &[Uuid]) -> DbResult<DeletionReport> {
    let report = sqlx::query_as!(
        DeletionReport,
        "SELECT \
           (SELECT count(*) FROM series s WHERE s.id = ANY($1)) AS \"series!\", \
           (SELECT count(*) FROM series_sources ss WHERE ss.series_id = ANY($1)) \
             AS \"sources!\", \
           (SELECT count(*) FROM chapters c JOIN series_sources ss \
              ON ss.id = c.series_source_id WHERE ss.series_id = ANY($1)) AS \"chapters!\", \
           (SELECT count(*) FROM watchlist_entries we WHERE we.series_id = ANY($1)) \
             AS \"watchlist_entries!\", \
           (SELECT count(*) FROM read_progress rp WHERE rp.series_id = ANY($1)) \
             AS \"progress_rows!\"",
        ids
    )
    .fetch_one(conn)
    .await?;
    Ok(report)
}

/// Deletes up to `batch` series that nothing refers to. Returns how many.
///
/// Nothing means no source, no reader's watchlist entry or progress, no tracker mapping, sync
/// override, conflict, match block or sync history, and no merge forwarding to it: deleting a
/// merge survivor would cascade away the row that resolves the absorbed id.
///
/// Nothing will ever scan such a series, and no reader loses anything with it. A series with
/// any of the references above is kept, because deleting it would cascade that reference away.
///
/// An orphan is still a candidate for a scan to attach to, so the candidates are locked first
/// with `SKIP LOCKED`, leaving one a scan is attaching to alone, and the delete re-checks the
/// predicate in its own statement. Under read committed that statement sees any source committed
/// in between, and from the lock on a new source's foreign-key check waits for this
/// transaction.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn delete_unreferenced_orphans(pool: &PgPool, batch: i64) -> DbResult<i64> {
    let mut tx = pool.begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT s.id FROM series s \
          WHERE NOT EXISTS (SELECT 1 FROM series_sources x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM watchlist_entries x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM read_progress x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_mappings x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM series_sync_overrides x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_conflicts x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_match_blocks x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_history x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM series_merges x WHERE x.survivor_id = s.id) \
          LIMIT $1 FOR UPDATE OF s SKIP LOCKED",
        batch.max(1),
    )
    .fetch_all(&mut *tx)
    .await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = sqlx::query!(
        "DELETE FROM series s WHERE s.id = ANY($1) \
            AND NOT EXISTS (SELECT 1 FROM series_sources x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM watchlist_entries x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM read_progress x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_mappings x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM series_sync_overrides x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_conflicts x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_match_blocks x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM sync_history x WHERE x.series_id = s.id) \
            AND NOT EXISTS (SELECT 1 FROM series_merges x WHERE x.survivor_id = s.id)",
        &ids,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(i64::try_from(deleted).unwrap_or(i64::MAX))
}

/// Deletes up to `batch` phantom mirror sources, returning how many went.
///
/// A phantom is a source with no chapters that was never scanned, filed under the same series
/// and provider as a live source whose path is its own with the last letter doubled, in either
/// direction (`…/sheng-qishi` beside the live `…/sheng-qishii`). The mirror family publishes
/// both; the dead one is never scanned and only ever acted as matching evidence. A reader who
/// pinned it is moved to the live twin first, since `ON DELETE SET NULL` would silently unpin,
/// and its match constraints are copied onto the live twin before the cascade removes them.
/// A phantom named by an unreverted merge's undo journal stays: reverting that merge moves it back
/// and restores pins to it, and both fail once it is gone. A live twin named by one is no
/// replacement either, since the revert takes it back to the other series along with the pin.
/// A series that survived a merge in the last hour keeps its phantoms too: the sweep commits the
/// merge before it writes the journal, and `series_merges` is the only trace visible in between.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn prune_phantom_twins(pool: &PgPool, batch: i64) -> DbResult<i64> {
    let mut tx = pool.begin().await?;
    let rows = sqlx::query!(
        "WITH held AS ( \
           SELECT DISTINCT jsonb_array_elements_text(undo -> 'moved_sources')::uuid AS id \
             FROM merge_decisions WHERE undo IS NOT NULL AND reverted_at IS NULL \
         ) \
         SELECT d.id AS dead, t.live AS \"live!\" \
           FROM series_sources d \
           CROSS JOIN LATERAL ( \
             SELECT l.id AS live FROM series_sources l \
              WHERE l.series_id = d.series_id AND l.provider_id = d.provider_id \
                AND l.id <> d.id \
                AND (l.chapter_count > 0 OR l.last_scanned_at IS NOT NULL) \
                AND l.id NOT IN (SELECT id FROM held) \
                AND ( rtrim(l.source_path, '/') \
                        = rtrim(d.source_path, '/') || right(rtrim(d.source_path, '/'), 1) \
                   OR rtrim(d.source_path, '/') \
                        = rtrim(l.source_path, '/') || right(rtrim(l.source_path, '/'), 1) ) \
              ORDER BY l.chapter_count DESC LIMIT 1 \
           ) t \
          WHERE d.chapter_count = 0 AND d.last_scanned_at IS NULL \
            AND length(rtrim(d.source_path, '/')) > 1 \
            AND d.id NOT IN (SELECT id FROM held) \
            AND NOT EXISTS (SELECT 1 FROM series_merges m WHERE m.survivor_id = d.series_id \
                              AND m.merged_at > now() - interval '1 hour') \
          LIMIT $1 FOR UPDATE OF d SKIP LOCKED",
        batch.max(1),
    )
    .fetch_all(&mut *tx)
    .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let dead: Vec<Uuid> = rows.iter().map(|r| r.dead).collect();
    let live: Vec<Uuid> = rows.iter().map(|r| r.live).collect();
    sqlx::query!(
        "UPDATE watchlist_entries w SET pinned_source_id = u.live \
           FROM UNNEST($1::uuid[], $2::uuid[]) AS u(dead, live) \
          WHERE w.pinned_source_id = u.dead",
        &dead,
        &live,
    )
    .execute(&mut *tx)
    .await?;
    // A capped dismissal can rest on the phantom alone; the cascade would erase the judgement.
    sqlx::query!(
        "INSERT INTO match_constraints (kind, a_source_id, b_source_id, actor_id, reason, created_at) \
         SELECT c.kind, least(u.live, o.other), greatest(u.live, o.other), c.actor_id, c.reason, \
                c.created_at \
           FROM UNNEST($1::uuid[], $2::uuid[]) AS u(dead, live) \
           JOIN match_constraints c ON u.dead IN (c.a_source_id, c.b_source_id) \
           CROSS JOIN LATERAL (SELECT CASE WHEN c.a_source_id = u.dead \
                                           THEN c.b_source_id ELSE c.a_source_id END AS other) o \
          WHERE o.other <> u.live \
         ON CONFLICT (a_source_id, b_source_id, kind) DO NOTHING",
        &dead,
        &live,
    )
    .execute(&mut *tx)
    .await?;
    // Re-checked at delete time: a scan that reached the phantom since the select made it live.
    let deleted = sqlx::query!(
        "DELETE FROM series_sources WHERE id = ANY($1) \
            AND chapter_count = 0 AND last_scanned_at IS NULL",
        &dead,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(i64::try_from(deleted).unwrap_or(i64::MAX))
}
