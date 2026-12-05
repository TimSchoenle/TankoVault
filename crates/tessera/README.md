# tessera

The session system: access tokens that carry their own authorization claims, a per-subject epoch
that flags them stale without a database read per request, rotating refresh tokens with reuse
detection, and `DPoP` sender-constraining (RFC 9449).

The family depends on nothing in the repository that hosts it, so it can move to its own. Here,
the `tessera-boundary` rule in `cargo run -p xtask -- repo-lint` fails if any `tessera` crate
reaches a host crate, directly or through anything else.

| Crate | Owns | I/O |
|---|---|---|
| `tessera-core` | Ed25519 token keys with issuer and audience, `at+jwt` token mint and verify, the request gate, the revocation cache, refresh decisions and the session flows over a `Store`, `DPoP` proofs and nonces, device labels, opaque handles | none |
| `tessera-tower` | `AuthLayer`, a tower layer over `http::Request` that authenticates once, claims a state-changing request's proof in the shared `ReplayGuard`, and leaves the `Outcome` in the extensions (adding `DPoP-Nonce` for bound tokens); credential headers; `WWW-Authenticate` challenges | HTTP types only |
| `tessera-axum` | the `Authenticated` extractor, the `TokenResponse` body, the configurable refresh cookie (`__Host-` rules enforced at construction), refresh transports for browsers (cookie) and native clients (a header, accepted only with a `DPoP` proof and delivered only to bound sessions), user-agent classification; re-exports `tessera-tower` | HTTP types only |
| `tessera-feed` | the `ChangeSource` contract and the loop that keeps a `RevocationCache` within its revocation lag: subscribe before loading, confirm every hint, re-read the whole marker window on each poll, degrade on any doubt; the watch on a signing key file renewed in place; the loop backends prune in | the key file (Tokio) |
| `tessera-pg` | the `tessera` schema and its migrations, `PgStore`, `PgChangeSource` over `LISTEN`/`NOTIFY`, the shared `DPoP` replay guard | Postgres |
| `tessera-sqlite` | `tessera_`-prefixed tables and their migrations, `SqliteStore` (write transactions begin `IMMEDIATE`), a polling `SqliteChangeSource`, the `DPoP` replay guard | SQLite |
| `tessera-redis` | `RedisChangeSource`: hints and heartbeats by Redis pub/sub, everything else (and every confirmation) from a wrapped store's source; `RedisHints::publish` for the host; `RedisReplayGuard`, the shared `DPoP` replay guard | Redis |
| `tessera-memory` | `MemoryStore`, `MemoryReplayGuard` and `MemoryChangeSource` for an application that runs as one process; nothing survives a restart | none |
| `tessera-testkit` | the behaviour every backend must show (session flows, replay guard, change source), as cases each backend's tests run against itself | none |

## Quick start

`crates/tessera/axum/examples/minimal.rs` is a complete application in under 300 lines: sign-in
with a `DPoP` proof, a protected route, refresh and sign-out, all in memory. Run it with
`cargo run -p tessera-axum --example minimal`; CI compiles it with every other target. On
Postgres, the wiring is three steps:

1. **Implement `Host`** for your application: its `Subject` (how a user id is spelled in a
   token), its `Claims` (what every token carries, with `VersionedClaims::VERSION`), and
   `load_claims`, which says whether a subject may hold a session.
2. **Start it** before your own migrations:
   `let started = tessera_pg::start(pool, host, keys, policy, cancel).await?;` runs the
   migrations, builds `Sessions` and spawns the change feed into a fresh revocation cache.
3. **Gate requests** with
   `Authenticator::new(&started.sessions, started.cache, dpop, started.replay)` behind
   `AuthLayer`, and take `Authenticated<Claims>` in handlers. When `needs_database` is set, the
   cache could not vouch for the token: settle it with `Sessions::confirm` before acting.

Sign-in handlers call `Authenticator::prove_key` for the proof's key, then `Sessions::start`;
refresh calls `Sessions::refresh`, and sign-out `Sessions::logout`. A token response carries
`Minted::token_type()` as its `token_type`, never a literal: it says `Bearer` for an unbound
session, which is how a client detects the downgrade (RFC 9449 §5).
`tessera_axum::TokenResponse::issue` builds that body and the refresh cookie from a `Minted`. The example also serves a
browser client at `http://127.0.0.1:3000` that shows each token and the last `DPoP` proof it sent.
The rest of this document is what a host must keep true once it is running.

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
- End sessions only through `Sessions::end_session` and `Sessions::end_all`, inside the host's
  own transaction when the end belongs to a host change (a password reset, a suspension). Both
  run `Host::end_credentials` in that transaction, so credentials the host ties to a session
  (download tickets, step-up grants) are revoked atomically with it. Both return an `Ended`
  receipt: pass it to `Sessions::finish` after the commit, which audits each ended session. A
  statement of the host's own skips both.
- Name the host's own end reasons with an enum of its own, `impl From<YourEnd> for HostReason`
  via `HostReason::from_static`, and `impl From<YourEnd> for EndReason` through it (Rust does not
  chain the two), so `end_all(.., YourEnd::PasswordChanged.into(), ..)` reads as the host's
  vocabulary. A reason is `[a-z][a-z0-9_]{0,63}` and not one of tessera's
  four (`logout`, `reuse_detected`, `refused`, `dpop_key_mismatch`); audit records carry it as
  `EndReason::Host`.
- Spawn `tessera_pg::run_feed` (or `tessera_feed::run_feed` over another backend's
  `ChangeSource`) per instance before serving requests; while the cache reports `Degraded`, settle
  each token with `Sessions::confirm`, which answers as the cache would from storage. The feed degrades the cache itself whenever it stops for any
  reason but its cancellation token, a panic or an aborted task included.
- Admit access tokens with `tessera_tower::Authenticator` (through `AuthLayer`, or
  `Authenticator::authenticate_at` from a host's own extractor), which claims the proof of every
  state-changing request in the `ReplayGuard` all instances share, and verify sign-in and refresh
  proofs with `Authenticator::prove_key`, which claims them there only. Build it with
  `Sessions::shared_keys`, so a key renewal reaches the gate without a restart. Spawn
  `spawn_maintenance` of the backend (`tessera_pg`, `tessera_sqlite` or `tessera_memory`) per
  instance: it prunes ended sessions, dead refresh tokens and the guard's expired claims.
  `RedisReplayGuard` needs no sweep: each claim is a key with a TTL.
- Keep a signing key that is renewed in place (a cert-manager Secret) with
  `tessera_feed::KeyFile` and `spawn_key_file_watch`: each renewal verifies at once and signs only
  after the stage delay, so no instance refuses a token another signed with a key it has not read.

## Changing the host claims

Every token carries its host claims version as `hv`, `VersionedClaims::VERSION` of the host's
claims type at mint time (a token without `hv` is read as version 1). A genuine token at another
version goes to `VersionedClaims::policy`: `Accept` parses it with the current type, `Refresh`
reports it `Verified::Outdated` and the client is told to refresh (`invalid_token`, like an
expired token), `Reject` refuses it as invalid. The default refreshes older versions and rejects
newer ones. Every version decision is made after the signature check.

- An additive field with `#[serde(default)]`: no bump.
- A field removed, renamed, made required or given a new meaning: bump, in steps.
  1. Expand: the type parses both shapes but still serialises the old one, and `policy(n + 1)`
     returns `Accept`; `VERSION` stays `n`. Minting the new shape here would label it `n`, and
     instances still on the previous release would refuse it.
  2. Switch, once every instance runs the expand release: serialise the new shape and set
     `VERSION = n + 1` in the same release; `policy(n)` returns `Accept` while the old shape still
     parses, else `Refresh`.
  3. Contract: drop the old shape.

  Skipping the expand release means that during the rollout, instances still on the old release
  refuse the new tokens as invalid, which a client answers by signing out.

`ver`, `hv` and `exp` must never change name or type: `verify` reads them before it knows which
format the rest is in.

## Choosing a backend

- **Postgres** (`tessera-pg`): several instances on one database; hints arrive by
  `LISTEN`/`NOTIFY`.
- **SQLite** (`tessera-sqlite`): one machine, any number of processes on one database file.
  SQLite has one write lock per database, so every write transaction begins `IMMEDIATE` and they
  run one at a time; that is the subject lock, for every subject at once. Bump an epoch from the
  host's triggers by inserting into the `tessera_epoch_bumps` view, or with
  `SqliteStore::bump_epoch`. Open connections with `tessera_sqlite::connect_options` (WAL, foreign
  keys, a busy timeout). The change source polls `tessera_changes`, a log triggers fill in commit
  order, so its interval must be well under the revocation lag; `spawn_maintenance` prunes it.
- **Redis hints** (`tessera-redis`): wraps the Postgres or SQLite source and takes hints from
  Redis pub/sub instead of `LISTEN` or polling. A publish is not transactional: the host calls
  `RedisHints::publish` after committing, and a lost publish waits for the feed's next re-read,
  so for an unpublished change the effective lag is `FeedConfig::poll`, not the revocation lag.
  Set `poll` no longer than you can afford that. `RedisReplayGuard` claims proofs on the same
  server; it needs `maxmemory-policy noeviction` (and persistence, if a restart must not forget
  claims), because an evicted or lost claim admits that proof's replay.
- **In memory** (`tessera-memory`): one process, no persistence. Bump an epoch with
  `MemoryStore::bump_epoch` inside the transaction that changes the subject; transactions run
  one at a time, so never open a second one on the same task while holding one.
- **Replay guards**: every instance must claim in one guard. `MemoryReplayGuard` is shared by one
  process only, `SqliteReplayGuard` by the processes on one database file; behind several
  instances, use `PgReplayGuard` or `RedisReplayGuard`.

A new backend implements `Store`, `ReplayGuard` and `ChangeSource`, and runs
`tessera_testkit::{session_suite, replay_suite, feed_suite}` against itself.

`tessera-pg` and `tessera-sqlite` keep their own offline query caches in their `.sqlx/`;
regenerate them with `cargo sqlx prepare` against a database their own migrations have built (a
scratch file for SQLite). Here, `cargo run -p xtask -- sqlx-prepare` does both.
