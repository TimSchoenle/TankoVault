# tessera

The session system: access tokens that carry their own authorization claims, a per-subject epoch
that flags them stale without a database read per request, rotating refresh tokens with reuse
detection, and (later) DPoP sender-constraining. The design is the session-redesign plan
(`docs/SESSION_REDESIGN.md`, proposed in TimSchoenle/TankoVault#769).

The family is built to leave this repository unchanged. The `tessera-boundary` rule in
`cargo run -p xtask -- repo-lint` fails if any crate under `crates/tessera` reaches a host crate,
directly or through anything else.

| Crate | Owns | I/O |
|---|---|---|
| `tessera-core` | Ed25519 token keys with issuer and audience, `at+jwt` token mint and verify, the request gate, the revocation cache, refresh decisions and the session flows over a `Store`, `DPoP` proofs and nonces, device labels, opaque handles | none |
| `tessera-tower` | `AuthLayer`, a tower layer over `http::Request` that authenticates once and leaves the `Outcome` in the extensions (adding `DPoP-Nonce` for bound tokens); credential headers; `WWW-Authenticate` challenges | HTTP types only |
| `tessera-axum` | the `Authenticated` extractor, the configurable refresh cookie (`__Host-` rules enforced at construction), refresh transports for browsers (cookie) and native clients (a header, accepted only with a `DPoP` proof and delivered only to bound sessions), user-agent classification; re-exports `tessera-tower` | HTTP types only |
| `tessera-feed` | the `ChangeSource` contract and the loop that keeps a `RevocationCache` within its revocation lag: subscribe before loading, confirm every hint, re-read the whole marker window on each poll, degrade on any doubt | none (Tokio) |
| `tessera-pg` | the `tessera` schema and its migrations, `PgStore`, `PgChangeSource` over `LISTEN`/`NOTIFY`, the shared `DPoP` replay guard | Postgres |
| `tessera-sqlite` | `tessera_`-prefixed tables and their migrations, `SqliteStore` (write transactions begin `IMMEDIATE`), a polling `SqliteChangeSource`, the `DPoP` replay guard | SQLite |
| `tessera-redis` | `RedisChangeSource`: hints and heartbeats by Redis pub/sub, everything else (and every confirmation) from a wrapped store's source; `RedisHints::publish` for the host | Redis |
| `tessera-memory` | `MemoryStore`, `MemoryReplayGuard` and `MemoryChangeSource` for an application that runs as one process; nothing survives a restart | none |
| `tessera-testkit` | the behaviour every backend must show (session flows, replay guard, change source), as cases each backend's tests run against itself | none |

## Adopting it

- Run `tessera_pg::migrate` **before** the host's own migrations: host triggers call
  `tessera.bump_epoch`, and the `tessera` schema references no host table. Its history lives in
  `tessera._sqlx_migrations`.
- Bump a subject's epoch in the same transaction as any change its tokens' claims depend on, by
  calling `tessera.bump_epoch(subject, reason)` from a trigger. It is `SECURITY DEFINER`, so a
  host role needs only `EXECUTE`. The subject must be spelled exactly as `Subject::to_ref`
  spells it.
- Lock host rows before calling into `Sessions`, never after: the session system takes the
  subject lock second, and `Host::load_claims` must only read.
- Spawn `tessera_pg::run_feed` (or `tessera_feed::run_feed` over another backend's
  `ChangeSource`) per instance before serving requests; while the cache reports `Degraded`, check
  tokens against the database.

## Choosing a backend

- **Postgres** (`tessera-pg`): several instances on one database; hints arrive by
  `LISTEN`/`NOTIFY`.
- **SQLite** (`tessera-sqlite`): one machine, any number of processes on one database file.
  SQLite has one write lock per database, so every write transaction begins `IMMEDIATE` and they
  run one at a time; that is the subject lock, for every subject at once. Bump an epoch from the
  host's triggers by inserting into the `tessera_epoch_bumps` view, or with
  `SqliteStore::bump_epoch`. Open connections with `tessera_sqlite::connect_options` (WAL, foreign
  keys, a busy timeout). The change source polls `tessera_changes`, a log triggers fill in commit
  order, so its interval must be well under the revocation lag; prune the log with
  `SqliteChangeSource::prune`.
- **Redis hints** (`tessera-redis`): wraps the Postgres or SQLite source and takes hints from
  Redis pub/sub instead of `LISTEN` or polling. A publish is not transactional: the host calls
  `RedisHints::publish` after committing, and a lost publish waits for the feed's next re-read,
  so for an unpublished change the effective lag is `FeedConfig::poll`, not the revocation lag.
  Set `poll` no longer than you can afford that.
- **In memory** (`tessera-memory`): one process, no persistence. Bump an epoch with
  `MemoryStore::bump_epoch` inside the transaction that changes the subject; transactions run
  one at a time, so never open a second one on the same task while holding one.

A new backend implements `Store`, `ReplayGuard` and `ChangeSource`, and runs
`tessera_testkit::{session_suite, replay_suite, feed_suite}` against itself.

`tessera-pg` and `tessera-sqlite` keep their own offline query caches in their `.sqlx/`;
`cargo run -p xtask -- sqlx-prepare` migrates their schemas (a scratch SQLite file for the latter)
and regenerates them.
