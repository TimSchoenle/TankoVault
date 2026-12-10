//! Canonical series: the row every provider source attaches to, and the lookup-and-write half
//! of deciding which existing series a newly-scanned one *is*.

use crate::error::{DbError, DbResult};
use sqlx::{FromRow, PgExecutor};
use std::collections::{HashMap, HashSet};
use tankovault_domain::matching::{Canonicaliser, Decision, Query};
use tankovault_domain::{
    ContentType, MetadataSource, MetadataValue, ProviderId, Series, SeriesId, SeriesStatus,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// Canonical-series metadata to upsert (from an adapter's `fetch_series`).
pub struct SeriesUpsert {
    /// The title to present the work under.
    pub canonical_title: String,
    /// That title under [`tankovault_domain::normalize_title`], which is the matching key.
    pub normalized_title: String,
    /// Synopsis, `None` when the adapter found none.
    pub description: Option<String>,
    /// Cover image link, `None` when the adapter found none.
    pub cover_url: Option<String>,
    /// Medium, `Unknown` when the provider states none.
    pub content_type: ContentType,
    /// Publication status, `Unknown` when the provider states none.
    pub status: SeriesStatus,
    /// Year of first publication, `None` when the provider states none.
    pub release_year: Option<i32>,
}

impl SeriesUpsert {
    /// This scan's offer for the prioritised fields, for [`super::merge_metadata`].
    #[must_use]
    pub fn candidate(&self) -> super::MetadataCandidate<'_> {
        super::MetadataCandidate {
            canonical_title: Some(&self.canonical_title),
            description: self.description.as_deref(),
            cover_url: self.cover_url.as_deref(),
            content_type: Some(self.content_type),
            status: Some(self.status),
            release_year: self.release_year,
        }
    }
}

#[derive(FromRow)]
struct SeriesRow {
    id: Uuid,
    canonical_title: String,
    normalized_title: String,
    description: Option<String>,
    cover_url: Option<String>,
    content_type: ContentType,
    status: SeriesStatus,
    release_year: Option<i32>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<SeriesRow> for Series {
    type Error = DbError;
    fn try_from(r: SeriesRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: SeriesId::from_uuid(r.id),
            canonical_title: r.canonical_title,
            normalized_title: r.normalized_title,
            description: r.description,
            cover_url: r.cover_url,
            content_type: r.content_type,
            status: r.status,
            release_year: r.release_year,
            created_at: r.created_at,
            updated_at: r.updated_at,
        })
    }
}

/// Which series a scanned source resolved to, and whether resolving it created that series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolution {
    /// The series the source belongs to.
    pub series_id: SeriesId,
    /// `true` when this call inserted the series. A caller whose source then lands elsewhere
    /// (a concurrent registration won) owns that series and must not leave it behind empty.
    pub created: bool,
}

/// Resolves which canonical series a scanned source belongs to (`docs/ARCHITECTURE.md` §10).
///
/// A trigram candidate lookup, then whatever the caller's [`Canonicaliser`] decides: attach to
/// an existing series, create one and file a merge candidate against the near miss, or create
/// one outright.
///
/// Called once per entry inside the caller's transaction, so each entry resolves against series
/// its predecessors just created; concurrent cross-provider creation can still race and produce
/// two series, converged later by the merge queue.
///
/// Always yields a series id, creating one if nothing matches.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; never [`crate::DbError::NotFound`].
pub async fn resolve_canonical_series(
    conn: &mut sqlx::PgConnection,
    meta: &SeriesUpsert,
    source: SourceRef<'_>,
    canonicaliser: &dyn Canonicaliser,
) -> DbResult<Resolution> {
    let policy = source_policy(conn, source).await?;
    let created = |series_id| Resolution {
        series_id,
        created: true,
    };
    // A provider whose path is the identity (saymanhwa's generated gallery titles) never attaches
    // by title, whatever an ordinary provider already filed under that title.
    if !policy.title_identity {
        return create_series(conn, meta).await.map(created);
    }
    let mut candidates = crate::repo::matching::find_candidates(
        &mut *conn,
        &meta.normalized_title,
        canonicaliser.candidate_limit(),
    )
    .await?;
    // Language editions are separate series: a candidate of another language is not one, so it
    // can neither win the attach nor make a same-language attach contested.
    if let Some(lang) = policy.language.as_deref() {
        let ids: Vec<uuid::Uuid> = candidates.iter().map(|c| c.series_id.as_uuid()).collect();
        let other: Vec<uuid::Uuid> = sqlx::query_scalar!(
            "SELECT s.id AS \"id!\" FROM unnest($1::uuid[]) AS s(id) \
              WHERE EXISTS (SELECT 1 FROM series_sources ss \
                             WHERE ss.series_id = s.id AND ss.language IS NOT NULL) \
                AND NOT EXISTS (SELECT 1 FROM series_sources ss \
                                 WHERE ss.series_id = s.id AND ss.language = $2)",
            &ids,
            lang,
        )
        .fetch_all(&mut *conn)
        .await?;
        candidates.retain(|c| !other.contains(&c.series_id.as_uuid()));
    }

    // Tags/authors aren't threaded into `SeriesUpsert` (written separately in
    // `ingest_series`), so that scoring bonus never fires here.
    let query = Query {
        normalized_title: meta.normalized_title.clone(),
        content_type: meta.content_type,
        release_year: meta.release_year,
        tags: Vec::new(),
        authors: Vec::new(),
    };

    match canonicaliser.canonicalise(&query, &candidates) {
        Decision::Attach { series, .. }
            if policy.language.is_some() && language_differs(conn, source, series).await? =>
        {
            create_series(conn, meta).await.map(created)
        }
        Decision::Attach {
            series,
            score,
            signals,
        } => {
            journal_attach(conn, meta, source, &candidates, series, score, signals).await?;
            Ok(Resolution {
                series_id: series,
                created: false,
            })
        }
        Decision::Ambiguous {
            candidate,
            score,
            signals,
        } => {
            let id = create_series(conn, meta).await?;
            // Signals travel with the row so an operator can tell a whitespace variant from a
            // coincidence, and the sweep can re-judge without re-deriving how it got there.
            let labels = signals.labels();
            crate::repo::matching::record_merge_candidate(
                &mut *conn,
                id,
                candidate,
                score,
                &labels,
                "ambiguous title match",
            )
            .await?;
            Ok(created(id))
        }
        Decision::Create => create_series(conn, meta).await.map(created),
    }
}

/// How the incoming source's provider identifies it: its path's language, and whether its title
/// is an identity at all.
struct SourcePolicy {
    language: Option<String>,
    title_identity: bool,
}

async fn source_policy(
    conn: &mut sqlx::PgConnection,
    source: SourceRef<'_>,
) -> DbResult<SourcePolicy> {
    let row = sqlx::query!(
        "SELECT source_language(config, $2) AS language, \
                source_title_identity(config) AS \"title_identity!\" \
           FROM providers WHERE id = $1",
        source.provider_id.as_uuid(),
        source.source_path,
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map_or(
        SourcePolicy {
            language: None,
            title_identity: true,
        },
        |r| SourcePolicy {
            language: r.language,
            title_identity: r.title_identity,
        },
    ))
}

/// Returns whether `source` has a known language that none of `series`' known languages match.
///
/// Language editions are separate series (matching plan v2, 2.8); an unknown language on either
/// side blocks nothing. Locks `series` first and holds it to the caller's commit, so a concurrent
/// registration of another language waits and then sees this source.
async fn language_differs(
    conn: &mut sqlx::PgConnection,
    source: SourceRef<'_>,
    series: SeriesId,
) -> DbResult<bool> {
    sqlx::query!(
        "SELECT id FROM series WHERE id = $1 FOR UPDATE",
        series.as_uuid()
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(sqlx::query_scalar!(
        "SELECT EXISTS ( \
           SELECT 1 FROM providers p \
            CROSS JOIN LATERAL (SELECT source_language(p.config, $2) AS lang) l \
            WHERE p.id = $1 AND l.lang IS NOT NULL \
              AND EXISTS (SELECT 1 FROM series_sources ss \
                           WHERE ss.series_id = $3 AND ss.language IS NOT NULL) \
              AND NOT EXISTS (SELECT 1 FROM series_sources ss \
                               WHERE ss.series_id = $3 AND ss.language = l.lang)) AS \"differs!\"",
        source.provider_id.as_uuid(),
        source.source_path,
        series.as_uuid(),
    )
    .fetch_one(&mut *conn)
    .await?)
}

/// The provider source a resolution is for, as the attach journal names it.
#[derive(Debug, Clone, Copy)]
pub struct SourceRef<'a> {
    /// The provider listing the source.
    pub provider_id: ProviderId,
    /// The source's path on that provider.
    pub source_path: &'a str,
}

/// Journals an ingest attach as a `merge_decisions` row (`trigger = 'ingest_attach'`, outcome
/// `attached`), in the caller's transaction.
///
/// Attaching is the majority write path and was unjournalled, so the half of all sources held by
/// something other than the canonical title could not be traced to how they got there
/// (matching plan v2, F9). The row carries no undo: taking an attach back is a detach.
async fn journal_attach(
    conn: &mut sqlx::PgConnection,
    meta: &SeriesUpsert,
    source: SourceRef<'_>,
    candidates: &[tankovault_domain::matching::Candidate],
    series: SeriesId,
    score: f32,
    signals: tankovault_domain::matching::MatchSignals,
) -> DbResult<()> {
    let matched = candidates.iter().find(|c| c.series_id == series);
    let matched_title = matched.map_or("", |c| c.normalized_title.as_str());
    let labels = signals.labels();
    let evidence = serde_json::json!({
        "source": {
            "provider_id": source.provider_id,
            "source_path": source.source_path,
            "listing_title": meta.canonical_title,
            "normalized_title": meta.normalized_title,
        },
        "matched_series_title": matched_title,
        "matched_source_titles": matched.map(|c| &c.source_titles),
        "candidates": candidates.len(),
    });
    let empty = serde_json::json!({});
    let terms = serde_json::json!([]);
    crate::repo::matching::record_merge_decisions(
        &mut *conn,
        &[crate::repo::matching::NewMergeDecision {
            sweep_id: None,
            trigger: "ingest_attach",
            actor: None,
            pair: (series, series),
            titles: (matched_title, &meta.canonical_title),
            verdict: "auto",
            reason: "ingest_attach",
            blocked_by: &[],
            outcome: "attached",
            survivor_id: Some(series),
            absorbed_id: None,
            score,
            base_score: score,
            signals: &labels,
            terms: &terms,
            evidence: &evidence,
            policy: &empty,
            undo: None,
        }],
    )
    .await?;
    Ok(())
}

/// Inserts a fresh canonical series from scanned metadata, returning its new id.
async fn create_series(conn: &mut sqlx::PgConnection, meta: &SeriesUpsert) -> DbResult<SeriesId> {
    let id = SeriesId::new();
    // Provenance is stamped only where the adapter actually said something: a stub carries a
    // title and nothing else, and claiming authorship of its placeholders would let them
    // outrank a real value under an adapter-first order.
    let attributed = |present: bool| present.then_some(MetadataSource::Adapter);
    sqlx::query!(
        "INSERT INTO series (id, canonical_title, normalized_title, description, \
         cover_url, content_type, status, release_year, title_source, description_source, \
         cover_source, content_type_source, status_source, release_year_source) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
        id.as_uuid(),
        &meta.canonical_title,
        &meta.normalized_title,
        meta.description.as_deref(),
        meta.cover_url.as_deref(),
        meta.content_type as ContentType,
        meta.status as SeriesStatus,
        meta.release_year,
        attributed(meta.canonical_title.is_answer()) as Option<MetadataSource>,
        attributed(
            meta.description
                .as_deref()
                .is_some_and(MetadataValue::is_answer)
        ) as Option<MetadataSource>,
        attributed(
            meta.cover_url
                .as_deref()
                .is_some_and(MetadataValue::is_answer)
        ) as Option<MetadataSource>,
        attributed(meta.content_type.is_answer()) as Option<MetadataSource>,
        attributed(meta.status.is_answer()) as Option<MetadataSource>,
        attributed(meta.release_year.is_some()) as Option<MetadataSource>,
    )
    .execute(&mut *conn)
    .await?;
    Ok(id)
}

/// Fetches one canonical series by id.
///
/// # Errors
/// [`crate::DbError::NotFound`] if no series has this id; otherwise [`crate::DbError::Sqlx`].
pub async fn get_series<'e, E: PgExecutor<'e>>(exec: E, id: SeriesId) -> DbResult<Series> {
    let row = sqlx::query_as!(
        SeriesRow,
        "SELECT id, canonical_title, normalized_title, description, cover_url, \
         content_type AS \"content_type: ContentType\", status AS \"status: SeriesStatus\", \
         release_year, created_at, updated_at \
         FROM series WHERE id = $1",
        id.as_uuid(),
    )
    .fetch_optional(exec)
    .await?;
    row.ok_or(DbError::NotFound)?.try_into()
}

/// Returns one series, but only if the adult gate lets this reader see it.
///
/// A gated series a reader has not opted into is [`DbError::NotFound`], the same as an id that
/// never existed. A distinct "exists but forbidden" answer would turn the detail route into an
/// oracle confirming which ids are adult to anyone willing to enumerate.
///
/// Separate from [`get_series`], whose other callers serve no reader: the scan worker, the sync
/// engine and the notification decorator need the row whoever may look at it.
///
/// # Errors
/// [`DbError::NotFound`] when no such series exists *or* it is gated for this reader;
/// [`crate::DbError::Sqlx`] otherwise.
pub async fn get_series_visible<'e, E: PgExecutor<'e>>(
    exec: E,
    id: SeriesId,
    include_adult: bool,
) -> DbResult<Series> {
    let row = sqlx::query_as!(
        SeriesRow,
        "SELECT id, canonical_title, normalized_title, description, cover_url, \
         content_type AS \"content_type: ContentType\", status AS \"status: SeriesStatus\", \
         release_year, created_at, updated_at \
         FROM series WHERE id = $1 AND (NOT adult_gated OR $2)",
        id.as_uuid(),
        include_adult,
    )
    .fetch_optional(exec)
    .await?;
    row.ok_or(DbError::NotFound)?.try_into()
}

/// Returns which of `ids` are adult-gated, for the badge on rows a reader can already see.
///
/// Only asked about series that passed the gate, so this labels what is on screen. It is not a
/// gate and must not be used as one.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an empty `ids` is an empty set.
pub async fn adult_gated_many<'e, E: PgExecutor<'e>>(
    exec: E,
    ids: &[SeriesId],
) -> DbResult<HashSet<SeriesId>> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let uuids: Vec<Uuid> = ids.iter().map(|id| id.as_uuid()).collect();
    let rows: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM series WHERE id = ANY($1) AND adult_gated",
        &uuids,
    )
    .fetch_all(exec)
    .await?;
    Ok(rows.into_iter().map(SeriesId::from_uuid).collect())
}

/// The two fields a list row needs to name a series it links to.
pub struct SeriesDisplay {
    /// The canonical title.
    pub title: String,
    /// The cover link, `None` when no provider supplied one.
    pub cover_url: Option<String>,
}

/// Returns the title and cover of each of `ids` in one lookup, so a page of rows that reference
/// series by id is named in one query. Ids that match no row are absent from the map.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an empty `ids` is an empty map.
pub async fn series_display_many<'e, E: PgExecutor<'e>>(
    exec: E,
    ids: &[SeriesId],
) -> DbResult<HashMap<SeriesId, SeriesDisplay>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let uuids: Vec<Uuid> = ids.iter().map(|id| id.as_uuid()).collect();
    let rows = sqlx::query!(
        "SELECT id, canonical_title, cover_url FROM series WHERE id = ANY($1)",
        &uuids,
    )
    .fetch_all(exec)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                SeriesId::from_uuid(r.id),
                SeriesDisplay {
                    title: r.canonical_title,
                    cover_url: r.cover_url,
                },
            )
        })
        .collect())
}
