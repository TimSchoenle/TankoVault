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
| `tessera-core` | signing-key ring, token mint and verify, the revocation cache, refresh decisions, `DPoP` proofs and nonces, device labels, opaque handles | none |
| `tessera-axum` | the refresh cookie's rules, credential headers, `WWW-Authenticate` challenges, user-agent classification | HTTP types only |

The Postgres store and its change feed follow as a sibling crate.
