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
| `tessera-pg` | the `tessera` schema and its migrations, `PgStore`, the change feed, the shared `DPoP` replay guard | Postgres |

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
- Spawn `tessera_pg::run_feed` per instance before serving requests; while the cache reports
  `Degraded`, check tokens against the database.

`tessera-pg` keeps its own offline query cache in `crates/tessera/pg/.sqlx/`;
`cargo run -p xtask -- sqlx-prepare` migrates its schema and regenerates it.
