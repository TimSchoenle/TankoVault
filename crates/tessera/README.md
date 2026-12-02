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
| `tessera-core` | signing-key ring, token mint and verify, the revocation cache, refresh decisions, opaque handles | none |

The Postgres store, the change feed and the axum integration follow as sibling crates.
