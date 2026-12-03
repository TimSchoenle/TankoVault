# Session redesign

The ground-up replacement of the session and access-token system: authorization claims in a
DPoP-bound token, a per-user epoch that flags stale tokens without a database read per request,
and the whole mechanism packaged as the extractable `tessera` crate family. Planned, not started.

**Audience:** the engineer or agent implementing this. **Status:** design agreed, no step
implemented; two items in [§17](#17-open-items) still need a decision before step 12. **Source:**
a planning pass over the code at `6454173b` (2026-12-02). File:line citations refer to that
commit; re-check them before relying on a line number.

Read [`CLAUDE.md`](../CLAUDE.md) and [`ENGINEERING_GUIDE.md`](ENGINEERING_GUIDE.md) first. Their
rules apply to every step and are repeated only where a step is likely to trip one.

---

## 1. Summary

Today's design is a "stateless" HS256 JWT that is checked against Postgres on every request
anyway. The 15-minute lifetime buys neither revocation (the per-request read already gives that)
nor freshness (likewise), but it forces a renewal every ~14 minutes, and the frontend's
timer-only renewal fails after a laptop sleep or a throttled background tab, which is what breaks
the Home continue-reading rail.

The replacement:

- **Authorization state travels in the token** (permissions, MFA enrolment, adult visibility,
  session id, user epoch). The hot path is a signature check plus two in-memory lookups: **zero
  database round trips**.
- **A change that affects a token flags it.** A per-user epoch counter and a per-session revoked
  flag live in Postgres, are bumped by database triggers in the same transaction as the change,
  and are mirrored into every API instance's memory over `LISTEN/NOTIFY`. A token minted before
  the bump answers `401 token_stale`; the client refreshes once and retries. Refresh is the only
  path that reads the database and mints claims.
- **Tokens are sender-constrained with DPoP (RFC 9449).** The access token and the refresh
  cookie are bound to a non-extractable device key, so a stolen token or cookie is useless off
  the device.
- **Sessions become first-class**, with a stable id, an absolute lifetime, a device label and an
  audit record for every way they end.
- **It ships as `tessera`**, a host-agnostic crate family modelled on `crates/dsr`, so it can be
  lifted into another project.

## 2. The system today, and what is wrong with it

### 2.1 How it works

- `crates/auth/src/lib.rs`: HS256 access JWT (user id, username, `exp`, refresh-family id as the
  session id) and opaque, hashed refresh tokens.
- `services/api/src/auth/session.rs`: `/v1/auth/refresh` rotates an httpOnly
  `__Host-refresh_token` cookie (`SameSite=Strict`, `Path=/`), with reuse detection that revokes
  the family, a 60 s `ROTATION_GRACE` for raced rotations, and `lock_sessions` serialising
  rotation against revocation. Each rotation sets `expires_at = now + refresh_ttl` (`:334`), so a
  session slides forever.
- `services/api/src/state.rs:350-410`: the `AuthUser` extractor verifies the JWT, then runs
  `resolve_for_session` (`crates/db/src/repo/permissions.rs:86-112`) on **every** request: one
  query with an `array_agg` over grants and three `EXISTS` subqueries (TOTP, security keys, live
  family). `step_up::resolve` adds a second query when `X-Step-Up` is present.
- Frontend: the token is held in memory only (`web/frontend/src/state/mod.rs`); renewal is a
  pure timer loop (`web/frontend/src/components/shell.rs:175-245`) firing 60 s before `exp`.

### 2.2 Problems

1. **The design is incoherent.** The JWT is verified and then looked up anyway; its expiry does
   no revocation work. Its one remaining job is bounding how long a token exfiltrated by XSS keeps
   working after the script stops.
2. **A database round trip per authenticated request**, plus a pool checkout.
3. **Renewal breaks after sleep.** Nothing listens for `visibilitychange` or `online`, nothing
   retries a 401, so Home's `feed()`, `stats()` and `continue_reading()`
   (`web/frontend/src/views/home.rs:39-96`) fire with an expired token and fail.
4. **Capability sync and the unread count refetch on every renewal** (`shell.rs:265`, `:379`),
   tying their freshness to the token lifetime.

### 2.3 Bugs found during planning (all fixed by this design)

1. **False theft alarm.** After an admin revocation or a password reset elsewhere, the victim
   device's next refresh presents a token that was revoked but never rotated; `refresh` takes the
   reuse path and audits `token_reuse_detected` (`session.rs:114-133`). Fixed by `replaced_by`
   (§3.3).
2. **`refresh_tokens` is never pruned**: one row per rotation per session, forever. Only erasure
   deletes (`crates/db/src/repo/privacy/sections/erase.rs:187`).
3. **Sessions have no stable id.** `SessionDto.id` is the current token row and changes on every
   rotation (`crates/db/src/repo/users/sessions.rs:14-16`).
4. **Stream tickets are bound to the user, not the session** (`services/api/src/stream_tickets.rs:50`).
5. **Logout, self-revoke, password change and password reset write no audit record**
   (`session.rs:249-272`, `me/account.rs:178-194,258-274`, `auth/password.rs:181-206`).
6. **Stale doc:** `docs/ARCHITECTURE.md:903,953` says the cookie is scoped to `/v1/auth`; the code
   uses `Path=/`.
7. **Refresh scheduling compares `exp` against the local clock** (`state/mod.rs:150`), which
   misfires on a skewed client clock.

### 2.4 Constraints found during planning

- **The API runs as several replicas** (`docs/OPERATIONS.md:287-290,478-480`;
  `stream_tickets.rs:83`). Its only hard dependency is Postgres; NATS and Redis are optional. So
  invalidation uses Postgres `LISTEN/NOTIFY`, which the repo already uses in
  `crates/dsr/store-pg/src/lib.rs`. No pgbouncer-style transaction pooler is configured; one would
  break `LISTEN`, and Degraded mode (§3.6) covers that case.
- **Authorization state is written from more than one process**: the API, the separate privacy
  service (erasure freezes, batch deletes of grants and factors) and operators' hand-written SQL.
  Hence **epoch bumps are database triggers**, not Rust hooks.

## 3. Target architecture

### 3.1 Access token (format version 2)

Header: `alg` (`EdDSA` by default; pinned per key, never read from the token), `typ=at+jwt`
(RFC 9068, required) and `kid`. Claims:

| Claim | Meaning |
|---|---|
| `ver` | `2`; anything else is refused (after the rollout window) |
| `iss` | the issuing deployment (its public origin); required and matched |
| `aud` | the service the token is for (TankoVault: `tankovault-api`); required and matched |
| `sub` | subject ref (text; TankoVault: the user UUID, lower-case hyphenated) |
| `name` | username, cosmetic, already read by the frontend |
| `sid` | session id (`tessera.sessions.id`), required |
| `uep` | the subject's epoch at mint time; the staleness key |
| `perms` | permission tokens; compacted to `["system.superuser"]` when held. Unknown tokens are dropped, as `PermissionSet::from_tokens` does, so rolling deploys stay safe |
| `mfa` | a confirmed TOTP or at least one security key |
| `adult` | `adult_opt_in AND age_attested_at IS NOT NULL` |
| `cnf.jkt` | RFC 7638 thumbprint of the DPoP key (§4) |
| `iat`, `exp`, `jti` | as today |

Not in the claims: email, IP, user agent, account status (only `active` accounts are minted, and
any status change bumps the epoch), feature flags (deployment-wide, already in memory). A reader's
token is about 350 bytes; the worst case with every permission is about 1.2 KB, and the super-user
compaction keeps the owner's small.

**Signing.** Asymmetric, through a `TokenSigner` trait (§8.8): the built-in `Ed25519Signer`
holds a PKCS#8 key in memory (zeroized on drop); a host may plug a KMS or HSM signer, `EdDSA` or
`ES256`. `TokenKeys` holds the signer (absent on a verify-only service) and the public keys that
verify, each parsed from a JWK, validated (an Ed25519 key must be a valid, non-weak point) and
named by its RFC 7638 thumbprint as `kid`. Verification looks the key up by `kid` among
configured keys only, uses the algorithm that key was configured with, never follows
`jku`/`x5u`. Unknown or missing `kid` rejects. `iss`, `aud` and `typ` close the remaining
confusion cases: a token from another deployment, for another service, or of another type is
refused even under a matching key. The DPoP nonce MAC keeps its own symmetric `NonceKeys`.

Why asymmetric although every verifier is in `services/api` today: anything that verifies can no
longer mint, chosen secrets disappear (keys are generated), and a second verifier or a KMS needs no
redesign. Cost: about 50 µs per Ed25519 verification beside the DPoP proof's ES256, and 43 more
bytes per token.

**Key rotation** (runbook in `docs/OPERATIONS.md`), in three deploys, none signing anyone out:
**stage** (every instance gets the new public key as `next`), **promote** (instances sign with the
new key; the old public key becomes `previous`), **retire** (drop `previous` after `access_ttl`
plus leeway). `xtask keygen` prints a new key and its public JWK.

The test `the_token_carries_no_authorization_claim` (`crates/auth/src/token.rs:220-246`) is
retired with approval (rule 5): its premise, that a token cannot be un-issued, no longer holds once
the epoch exists. It is replaced by `authorization_claims_are_honoured_only_at_the_current_epoch`
and a test pinning the forbidden claim set to secrets and personal data.

### 3.2 Server-side state

All session state lives in tessera's own schema, `tessera`, so the crate never alters a host table.

| Table | Columns |
|---|---|
| `tessera.sessions` | `id uuid PK` (the old `family_id`), `subject text COLLATE "C"`, `created_at`, `absolute_expires_at`, `last_refreshed_at`, `revoked_at`, `revoked_reason` (CHECK in `logout`, `user_revoked`, `admin_revoked`, `password_changed`, `password_reset`, `email_changed`, `reuse_detected`, `refused`, `erasure`, `dpop_key_mismatch`), `jkt text` (NOT NULL once DPoP is required), `device_browser text`, `device_os text` |
| `tessera.refresh_tokens` | `id`, `session_id → sessions ON DELETE CASCADE`, `token_hash UNIQUE`, `expires_at`, `revoked_at`, `replaced_by`, `created_at` |
| `tessera.subject_epochs` | `subject text COLLATE "C" PK`, `epoch bigint`, `bumped_at timestamptz` (indexed) |
| `tessera.dpop_jti` | `key bytea PK`, `expires_at`; `UNLOGGED`, pruned by the sweep (§4.4) |

Subjects are `text COLLATE "C" NOT NULL CHECK (length BETWEEN 1 AND 128)`; `COLLATE "C"` keeps
comparison a byte compare. Indexes: `sessions (subject) WHERE revoked_at IS NULL`,
`sessions (revoked_at)`, `subject_epochs (bumped_at)`.

SQL contract (documented in the crate README, the way `crates/dsr/README.md` documents its join):

- `tessera.bump_epoch(subject text, reason text) RETURNS bigint`: upsert, epoch + 1,
  `pg_notify('tessera_auth', …)`. `SECURITY DEFINER` with `SET search_path = tessera, pg_temp`, so a
  host role needs only `EXECUTE`.
- `tessera.forget_subject(subject text)`: deletes the subject's sessions and tokens, writes a
  tombstone epoch.
- An `AFTER UPDATE OF revoked_at` trigger on `tessera.sessions` notifies the session revocation.
- Hosts may join `tessera.sessions` and `tessera.subject_epochs`.

NOTIFY is delivered only on commit and never on rollback, which is exactly the semantics needed.

**Text subject refs: the one silent failure mode.** If the host's triggers and its Rust
`Subject::to_ref()` format the same id differently, bumps never match and stale tokens are never
refused, with no error. TankoVault uses `Uuid::to_string()` and `NEW.id::text`, which agree. It is
pinned three ways: an end-to-end test per trigger asserting the cache verdict is `Stale`; a
round-trip property test; and `tessera-pg` refusing refs containing whitespace or control
characters. Cost against `uuid`: 37 bytes against 16 per value, indexes about 1.5 to 2 times
larger on tables of hundreds to thousands of rows, about 20 ns more per in-memory hash. Not
measurable next to the ES256 verify.

### 3.3 Epoch triggers (host-owned)

These name TankoVault tables, so they live in the host's `migrations/` series and call
`tessera.bump_epoch(NEW.id::text, …)`:

| Trigger | Fires on |
|---|---|
| `users` AFTER UPDATE | `status`, `adult_opt_in`, `age_attested_at` or `username` `IS DISTINCT FROM`. **Not** `last_login_at`, `notification_prefs`, `email_verified_at`, `password_hash` |
| `user_permissions` statement-level AFTER INSERT / DELETE with transition tables | any grant change; one bump per user per statement, so privacy batch deletes stay cheap |
| `user_totp` | DELETE, or UPDATE OF `confirmed_at`. Not `last_step` |
| `user_webauthn_credentials` | INSERT / DELETE where `purpose = 'security_key'`, UPDATE OF `purpose`. Not `last_used_at`, labels, or passkeys |
| `users` AFTER DELETE | `tessera.forget_subject(OLD.id::text)`. No cross-schema foreign key, by design |

**Lock order invariant: host rows, then the tessera subject row, never the reverse.** The crate
takes its own `FOR NO KEY UPDATE` lock on the `subject_epochs` row (`lock_subject`), and
`bump_epoch` updates that same row, so a bump and a refresh serialise. Host code that locks
`users` first (`permissions::replace`, `lock_sessions` callers, the erasure freeze) reaches the
subject lock second through its trigger. The crate never locks host rows, and `Host::load_claims`
runs under the subject lock and must only read. A concurrency test pins this (§13).

Which marker each event moves:

| Event | Session revoked | Epoch bumped |
|---|---|---|
| Logout, revoke one session, reuse detected, DPoP key mismatch | that session | no |
| Password change, password reset, email change | all sessions | yes |
| Admin revoke-sessions, suspend with `revoke_sessions` | all sessions | yes |
| Suspend without revoke, reinstate | no | yes (status trigger) |
| Erasure freeze, user delete | all sessions | yes, then tombstone |
| Permission grant/revoke, MFA enrol/remove, adult toggle, rename | no | yes (trigger) |

### 3.4 Revocation cache (per API instance)

An `ArcSwap<Snapshot>` (copy-on-write; `arc-swap` is already a workspace dependency) holding:

- `subject_floor: HashMap<Box<str>, (epoch, evict_at)>`: a token is current only if `uep >= epoch`;
- `revoked_sessions: HashMap<Uuid, evict_at>`;
- `health: Healthy | Degraded { since }`.

**What an instance retains, and for how long.** It never holds a token; tokens live in the
client's memory and, briefly, in the request being processed, and refresh tokens exist only as
SHA-256 digests in Postgres. It holds markers of a few dozen bytes. A marker is kept for
`access_ttl + 2 × leeway` (about 31 minutes) after its bump: every token is minted under the
subject lock or from a single-statement snapshot, so any token with an epoch below the marker was
issued before the bump committed and expires by its own `exp` within one access TTL. After that
the marker can change no answer and is evicted. Size is the number of subjects bumped plus
sessions revoked in the last half hour; a hard cap of 1,000,000 entries turns the cache Degraded
until the window drains.

**Startup and every reconnect, in order:** `LISTEN tessera_auth`; load the window
(`subject_epochs WHERE bumped_at > now() - window`, `sessions WHERE revoked_at > now() - window`);
merge by `max(epoch)` so a duplicate notification is harmless; mark Healthy. The state starts
Degraded, and the listener is up before the server binds (as the feature gate is, `main.rs:243-246`).

**Liveness.** A heartbeat every 2 s sends `pg_notify('tessera_auth', '{"hb":<nonce>}')` through
the pool; if the echo does not arrive within `auth.revocation_lag_secs` (default 5) the cache goes
Degraded, which catches half-open TCP connections `PgListener` cannot see. `try_recv` returning
`Ok(None)` means the connection was lost: Degraded, reconnect, reload. A 30 s delta poll on
`bumped_at` is defence in depth against a missed notification.

**Local fan-out.** A `tokio::sync::broadcast` of `Epoch`, `SessionEnded` and `SubjectGone` events
lets SSE streams react (§3.7).

**Metrics:** `auth_revocation_state`, `auth_revocation_entries`, `auth_notify_lag_seconds`,
`auth_token_stale_total{reason}`, `auth_degraded_fallback_total`; a `revocation` entry in `/ready`
reports "degraded", not "down".

### 3.5 Hot path

`DpopAuthLayer` (in `tessera-axum`) verifies **once per request** and puts the result in request
extensions, so the extractor, the optional extractor, the account gate and the rate limiter never
verify twice:

1. Parse `Authorization: DPoP <token>`. Verify the signature with the `kid` key, HS256 pinned,
   with library expiry checking disabled so the result can be classified: bad signature, unknown
   `kid` or parse failure is `401 unauthorized`; a genuine token past `exp` plus leeway is
   `401 token_stale`.
2. Verify the DPoP proof (§4.1).
3. Cache verdict. **Healthy:** a revoked `sid` is `401 unauthorized` (refresh will also fail);
   `subject_floor[sub] > uep` is `401 token_stale`. **Degraded:** one authoritative query
   (`subject_epochs` joined to `sessions` and the host's account status) gives the same verdicts; a
   database error is 503 and never admits.
4. Build the principal from the claims. The mandatory-MFA gate reads `mfa` from the claims.

### 3.6 Paths that stay authoritative

1. **Refresh, the mint.** Under the subject lock: compare-and-swap revoke of the presented token
   with `replaced_by` set; read claims, epoch and session in one statement; refuse a revoked
   session, one past `absolute_expires_at`, or one idle past `last_refreshed_at + idle`; check the
   proof's `jkt` against `sessions.jkt`; mint with that epoch. Theft is reported only when the
   presented token has a `replaced_by` (rotated); a token revoked by a session-ending event is
   `SessionEnded`, which fixes bug 2.3.1. **Race with a bump:** the bump updates the subject row the
   refresh holds locked, so either it committed first and the read sees it, or it waits, bumps past
   the minted `uep` and notifies, making the new token stale at once. A refresh can never mint a
   current-looking stale token.
2. **Login, register, MFA verify, passkey finish:** create the session row and read claims and
   epoch under the subject lock (sign-in takes the lock; today it does not).
3. **`reauthorize`** inside a write transaction after `lock_sessions`: session revoked is
   `Unauthorized`, refused status is `refused_status`, `epoch != uep` is `TokenStale`, then the
   step-up check. Callers are unchanged; this preserves
   `a_session_or_elevation_ended_during_the_wait_can_no_longer_act`.
4. **Every request presenting `X-Step-Up`.** `renew_step_up` (`crates/db/src/repo/users/mfa.rs:420-445`)
   also joins the epoch and the session and checks the shared DPoP `jti` in the same statement, at
   no extra round trip. Step-up grants gain `session_id` and are honoured only for that session.
   Every mutating admin action requires a step-up (`state.rs:257-271`), so admin writes see
   revocations with zero delay.
5. **Degraded mode:** every request.

### 3.7 Tickets and SSE

- Stream tickets bind `(subject, sid, epoch, jkt)`; the mint is a normal DPoP request, the ticket
  stays single-use with a 30 s life, and redemption checks the cache verdict.
- An open stream subscribes to the local broadcast: `SessionEnded`/`SubjectGone` ends it; an
  epoch bump past its `uep` sends `event: session` `{"reason":"claims_changed"}` (the admin stream
  closes instead, since its authority came from the claims). The `take_until(access_ttl)` cap stays
  as a backstop.
- **`/v1/me/stream` opens without NATS.** It merges NATS notifications (only when the bus is
  present; notifications stay NATS-only) with the local feed: `session` events and `features`
  events when this instance's `FeatureGate` snapshot changes. The 503 is kept only for a
  ticket-store failure.
- Export download tickets and `void_tickets` are unchanged and called after commit at every
  session-ending site, through `Host::sessions_ended`.

## 4. DPoP (RFC 9449)

### 4.1 Proof and verification

A single `DPoP` header carries a compact JWS:

- header `{"typ":"dpop+jwt","alg":"ES256","jwk":{"kty":"EC","crv":"P-256","x","y"}}`;
- payload `{"jti","htm","htu","iat","ath","nonce"}`. `jti` is at least 128 random bits. `ath` is
  `b64url(SHA-256(access token))` on every request carrying a token and absent on login, register,
  MFA verify, passkey finish and refresh. `nonce` is always required.

`htu` is normalised per RFC 3986 §6.2.2-6.2.3 (lower-case scheme and host, default port dropped,
percent-encoding normalised, query and fragment stripped) and compared with **`auth.dpop_origin`
plus the request path**, never with `Host`, which the client controls. `auth.dpop_origin` defaults
to `auth.webauthn_origin`, then `email.base_url`; it may carry a path prefix for a deployment
behind a stripping proxy, and boot refuses it unless it is `https` (production profile) with no
query.

Verification order; every failure rejects:

1. exactly one compact JWS;
2. `typ == "dpop+jwt"`;
3. `alg == "ES256"` (allow-list; the header never selects the algorithm);
4. `jwk` is EC P-256 with no private member (`d` checked in the raw header JSON), and `x`/`y` are
   canonical 43-character unpadded base64url (the thumbprint serialises them verbatim, so a
   non-canonical encoding fails closed as a mismatch);
5. signature; 6. `htm`; 7. `htu`; 8. nonce; 9. `iat` within ±300 s; 10. `jti` unseen; 11. `ath`;
12. `jkt(jwk)` equals the token's `cnf.jkt` (resource requests) or `sessions.jkt` (refresh).

A token carrying `cnf` presented as `Bearer` is refused with
`WWW-Authenticate: DPoP error="invalid_token"`. Once DPoP is required, `Bearer` is accepted nowhere.

### 4.2 Algorithm and dependencies

**ES256 only.** It is the curve WebCrypto implements everywhere for non-extractable keys,
`SubtleCrypto.sign` returns raw `r‖s` (the JWS encoding), and Windows CNG/TPM and the macOS Secure
Enclave both hold P-256 natively. Ed25519 in WebCrypto is not universal; RSA proofs are large and
keys slow to generate.

| Where | Dependency | Status |
|---|---|---|
| Server | none new | `jsonwebtoken` 11.1.0 with `rust_crypto` already provides ES256 (via `p256`), `DecodingKey::from_jwk`, the `jwk` header field, `Jwk::thumbprint(SHA256)` and `EncodingKey::from_ec_der`. The nonce HMAC uses the workspace `hmac` and `sha2`. `tessera-core` promotes `serde_json` from dev-dependency |
| Web | `web-sys` features only (§4.3) | `js-sys`, `wasm-bindgen-futures` already present |
| Desktop phase 1 | `p256 = "0.14"` (`ecdsa`) and `getrandom`, desktop-only, **approved** | both already transitive in `web/frontend/Cargo.lock`; `sha2` 0.11 reused for `ath` |
| Desktop phase 2, Windows | `windows = "0.62"`, feature `Win32_Security_Cryptography` | already transitive; see [§17](#17-open-items) on `unsafe` |
| Desktop phase 2, macOS | `security-framework = { version = "3.7", features = ["OSX_10_15"] }`, **approved** | already transitive (under `keyring`); a safe binding |
| Frontend tests | `wasm-bindgen-test = "0.3"`, dev-dependency of `tessera-keys` only, **approved** | must match `wasm-bindgen` 0.2.130 |

### 4.3 Keys

**Web.** At sign-in, `crypto.subtle.generateKey({ECDSA, P-256}, extractable = false, ["sign"])`;
the public half is exported as a JWK; `{privateKey: CryptoKey, publicJwk}` is stored in IndexedDB
database `tankovault-dpop`, store `keys`, by structured clone, so the key bytes are never readable
by script. A reload loads the key and refreshes with a proof. Sign-out deletes the key; every
sign-in generates a new one. All tabs share the one key and each request in each tab signs its own
proof. **Key loss** (IndexedDB cleared, cookie still present): the refresh `jkt` mismatches, the
server revokes the session with `dpop_key_mismatch`, audits it as `Denied` and answers 401, and the
client signs out. The server cannot tell key loss from a stolen cookie used elsewhere, and either
way the legitimate client can no longer use the session. Without IndexedDB (private mode) the key
lives in memory for the life of the tab.

Wrappers are typed and live in `src/platform/web.rs`, delegating to `tessera-keys`; no `eval`,
**no CSP change** (WebCrypto and IndexedDB are not governed by CSP fetch directives). New `web-sys`
features: `Crypto`, `SubtleCrypto`, `CryptoKey`, `CryptoKeyPair`, `EcKeyGenParams`, `EcdsaParams`,
`JsonWebKey`, `IdbFactory`, `IdbDatabase`, `IdbObjectStore`, `IdbTransaction`,
`IdbTransactionMode`, `IdbRequest`, `IdbOpenDbRequest`, `IdbVersionChangeEvent`,
`BroadcastChannel`, `Event`, `EventTarget`, `VisibilityState`. None is behind
`web_sys_unstable_apis` in `web-sys` 0.3.107 (only `IdbDatabase::transaction_with_*_and_options`,
unused, and `LockManager`, the reason BroadcastChannel was chosen over Web Locks).

**Desktop phase 1 (step 7).** A `p256::ecdsa::SigningKey` from `getrandom` bytes. Its 32-byte
scalar is stored in the same OS-credential-store document as the refresh cookie: `StoredSession`
(`web/frontend/src/api/session_store.rs:44-51`) gains `dpop: { kind, secret?, handle? }`, so key and
cookie are written together, cleared together by `forget()`, and dropped together on a server
switch. `SigningKey` zeroizes on drop; signing is native because the desktop HTTP client is native
`reqwest`. Limit: local malware that reads the credential store gets both, as today. The gain is
that tokens and cookies leaked through logs, proxies or dumps are useless.

**Desktop phase 2 (step 12, shipped separately): keys that cannot be exported.** At sign-in the
first backend that works wins: hardware, then (Windows) an OS-non-exportable software key, then
phase 1. The store keeps `kind` and a non-secret `handle`; `secret` is set only for phase 1.

- **Windows** (`tessera-keys` feature `windows-cng`): `NCryptOpenStorageProvider(MS_PLATFORM_CRYPTO_PROVIDER)`
  (TPM), `NCryptCreatePersistedKey(NCRYPT_ECDSA_P256_ALGORITHM, "TankoVault-DPoP-<random>")` with
  export policy 0, `NCryptFinalizeKey`; the public key from `NCryptExportKey(BCRYPT_ECCPUBLIC_BLOB)`;
  signing by `NCryptSignHash` over SHA-256 of the signing input (returns `r‖s`). Without a TPM
  (including GitHub's hosted runners) it falls back to `MS_KEY_STORAGE_PROVIDER` with export policy
  0: non-exportable through the API and DPAPI-protected, but not hardware-backed. Sign-out calls
  `NCryptDeleteKey`.
- **macOS** (`macos-se`): `SecKey::new` with the Secure Enclave token in the data-protection
  keychain; the public key from `external_representation()` (`04‖X‖Y`); signing with
  `ECDSASignatureMessageX962SHA256` (DER, converted to `r‖s` with `p256::ecdsa::Signature::from_der`).
  No Secure Enclave or a missing entitlement falls back to phase 1. Cannot ship yet; see §17.
- **Linux:** phase 1 through the Secret Service.

Key loss (TPM cleared, key deleted) makes signing fail; the client treats it as key loss and signs
out. Migration from phase 1 is by natural session end (90 days at most); there is no rebind
endpoint, which would be a new authenticated surface for a one-off migration.

### 4.4 Binding, replay protection, nonces

**Refresh binding** (RFC 9449 §5, public clients): every sign-in path requires a proof and stores
its `jkt` on the session; refresh requires a proof from the same key. **The cookie alone is no
longer enough.** The key never changes within a session.

**Effect on the XSS model.** A running injected script can still use the key (it cannot export
it); the CSP remains the first defence. After the script stops, an exfiltrated token or cookie is
useless off the device. What remains is pre-signed proofs for method and URL pairs chosen in
advance, carrying the nonce current at the time: they die with that nonce, within 4 minutes, and
writes are single-use across instances. **The post-XSS window falls from 30 minutes of arbitrary
requests to at most 4 minutes of pre-chosen pairs.**

**Replay protection:**

- **`ath`** binds each resource proof to one access token.
- **Stateless HMAC nonces:** `b64url(bucket_be32 ‖ HMAC-SHA256(K, "tessera dpop nonce v1" ‖ bucket ‖ jkt)[..16])`.
  `K` is the current access-token signing key with domain separation, so there is no new secret;
  nonces under the previous key are accepted during a rotation. Bucket length
  `auth.dpop_nonce_secs` (default 120); current and previous buckets are accepted, so a nonce lives
  2 to 4 minutes. Every instance shares `K`, so validity is identical everywhere with no state.
  Sent as `DPoP-Nonce` on every authenticated response and every `use_dpop_nonce` error. Binding to
  `jkt` stops nonce sharing across keys; nonces also absorb client clock skew.
- **Per-instance `jti` time wheel**: one hash set per nonce bucket keyed by `(jkt, jti)`, dropped
  a bucket at a time. About 10 MB at 1,000 requests per second; hard cap 2,000,000 entries, past
  which the instance fails closed with `use_dpop_nonce` until the oldest bucket drains.
- **Shared `jti` check** on refresh, on every request with `X-Step-Up`, and on every POST, PUT,
  PATCH and DELETE: Redis `SET NX PX` when configured and healthy (`ReplayGuard` over the existing
  client), otherwise the Postgres `tessera.dpop_jti` table. Folded into the refresh transaction and
  the `renew_step_up` statement, so neither adds a round trip; other writes add one small insert on
  requests that already write. An unreachable store is **503, never admission**. GET and HEAD use
  only the per-instance wheel, so **reads stay at zero database round trips**.

**Residual risk, stated plainly:** a proof captured passively (a log, a TLS break) together with
its token can be replayed as a GET of the same path, any query string, on a different instance,
within the nonce lifetime. Writes cannot be replayed anywhere. DPoP never binds request bodies; the
shared single-use check closes that for writes. Mitigation: `Authorization`, `DPoP` and
`DPoP-Nonce` stay out of every log, checked by a new repo-lint rule against the redaction list in
`crates/service/src/http.rs`.

### 4.5 Requests that are not fetch calls

| Request | How it is authorised |
|---|---|
| `/v1/me/stream`, `/v1/admin/stream` (`EventSource` sends no headers) | DPoP-authenticated ticket mint; ticket single-use, 30 s, bound to `(subject, sid, epoch, jkt)` |
| `/v1/privacy/downloads/{ticket}` (`<a href>`) | Unchanged: single-use digest ticket under the secret path prefix; minting needs DPoP and step-up |
| Cover `<img>` | External public URLs; the API serves no image routes |
| Watchlist export, `/v1/me/export`, passkey ceremonies, AniList proxy | Fetch through the generated client, so DPoP |
| Public routes with optional auth (`state.rs:439-452`, `series.rs:751-760`) | No credentials means anonymous. **Changed:** a presented credential failing with `use_dpop_nonce`, `token_stale` or `invalid_dpop_proof` now answers 401 so the client retries, instead of silently serving the anonymous view and hiding the reader's adult opt-in |
| Rate-limit bucket (`lib.rs:330-345`), account gate (`account_gate.rs:97-103`) | Read the auth layer's result; the bucket keeps a signature-only peek, which grants nothing |

### 4.6 Clock skew, errors, OpenAPI

The client tracks `server_offset` from each response's `Date` header and uses it for `iat`;
refresh scheduling uses `expires_in` relative to the response's arrival, not `exp` against the
local clock (fixes bug 2.3.7). The server's `iat` window is ±300 s because the nonce supplies
freshness.

| ProblemKind (401) | `WWW-Authenticate` |
|---|---|
| `use_dpop_nonce` | `DPoP error="use_dpop_nonce"`, plus `DPoP-Nonce` |
| `invalid_dpop_proof` | `DPoP error="invalid_dpop_proof", algs="ES256"` |
| `token_stale` | `DPoP error="invalid_token", algs="ES256"` |
| `unauthorized` | `DPoP algs="ES256"` |

Refresh also answers 401 rather than RFC 9449's token-endpoint 400, so the client has one rule.
`ProblemKind` grows to 20 values (`services/api/src/error.rs:23-53`, `every_variant`, and the
frontend's `every_published_problem_kind_is_classified`). The OpenAPI security scheme **keeps the id
`bearer_auth`** with `type: http, scheme: DPoP`, so the `security(("bearer_auth" = []))`
annotations do not churn; `DPoP-Nonce` and `WWW-Authenticate` are documented on the shared 401.

## 5. Frontend

### 5.1 Refresh, retry and wake

- **`ensure_fresh(force)`** in `tessera-client`: record the generation, take the in-tab lock, return
  if the generation moved meanwhile or (unless forced) the token is not near expiry; otherwise
  refresh and classify as today: 200 sets the token and bumps the generation, 401 clears the
  session, anything else is transient and keeps it. The scheduled loop calls it.
- **`Api::call`** makes at most two retries, never loops, and **re-signs every attempt**:
  `use_dpop_nonce` retries once immediately; `token_stale` or `unauthorized` runs
  `ensure_fresh(force)` then retries once (the client cannot tell an expired token from a revoked
  session, so the refresh endpoint decides, and its 401 is the sign-out); `invalid_dpop_proof`
  resynchronises the clock offset and retries once. At refresh, `invalid_dpop_proof` or 401 signs
  out, `account_suspended` signs out, `account_erasing` routes to `ErasureInProgress`.
- **Wake:** `platform::on_wake(cb)`. Web: `visibilitychange` to visible, `online`, `pageshow`.
  Desktop: window focus via the wry event handler. Both: a clock-jump detector (sleep 15 s, a jump
  over 45 s is a wake). Each wake calls `ensure_fresh(false)`.
- Home's three resources move to `Api::call` first; the other call sites keep working through the
  retry.

### 5.2 Tab coordination (web)

BroadcastChannel `tessera-session`; JSON messages `intent{tab, at}`,
`token{tab, gen, access_token, expires_in, nonce}`, `signed_out{tab}`, `key_reset{tab}`. After the
in-tab lock a tab posts `intent` and waits 75 ms; the lowest `(at, tab)` refreshes; the others adopt
its `token` within 5 s or refresh themselves. This is best-effort mutual exclusion; the server's
60 s rotation grace absorbs the rest. A sign-in broadcasts `token`; sign-out broadcasts `signed_out`
(only the originating tab deletes the key); a regenerated key broadcasts `key_reset`. The channel
carries a token every tab already holds and that is useless without the key; no CSP change. Desktop
is single-instance and does nothing. **Lands in step 1**, with bearer tokens, before DPoP.

### 5.3 Generated client

`xtask openapi` adds `with_inner_type(quote!(crate::hooks::Signer))` and `mod hooks;` to the client
header. `crates/api-client/src/hooks.rs` is hand-written, so rule 6 holds: it implements
`ClientHooks<Signer> for Client`, whose `pre` sets `Authorization: DPoP` and a fresh proof from the
request's method and URL, and whose `post` records `DPoP-Nonce` and `Date`. Because the proof is
built per `reqwest::Request`, every retry re-signs. The memoised default-header client in
`web/frontend/src/api/mod.rs` goes away.

### 5.4 Capability and unread sync

- **Permissions** come from the token's `perms` claim, decoded unverified for the UI only; the
  server stays authoritative. **Features** come from `GET /v1/features` (§6). `CapabilitySet`'s
  public API (`can`, `can_any`, `has_feature`, `is_staff`, `label_key`) is unchanged, so none of its
  29 consumers change.
- `use_capability_sync` becomes `use_features_sync`: fetched on boot, sign-in, sign-out, wake and
  the SSE `features` event; it sets the admission state from `account_required` and ignores
  transport faults (`shell.rs:274-279`).
- `use_unread_count` keys on the account and refetches on SSE (re)connect and on wake, not on
  renewal.
- `live.rs` handles `event: session` by calling `ensure_fresh(true)`.
- After the reader's own claim-changing actions (adult toggle, MFA change, rename) the client
  calls `ensure_fresh(true)` to save a retry. `Session::set_display_name` stays only for instant
  feedback in the renaming tab.

## 6. Dropping `/v1/me/capabilities`

| Job today | Moves to |
|---|---|
| The caller's permissions | the token's `perms` claim |
| Deployment feature flags | new `GET /v1/features` → `DeploymentFeatures { features }`, `no-store`, substrate (no feature rule) |
| The signed-out admission probe (`account_required` against `unauthorized`) | the same endpoint. It is deliberately off the sign-in surface, so a private deployment answers `401 account_required` there and a public one answers 200 |

One endpoint can do both because feature state is already public on an open deployment (a gated
route answers `404 feature_disabled` naming the feature), and a private deployment walls the
endpoint like everything else.

Server: add `services/api/src/features.rs`; delete `me/capabilities.rs`, its `me/mod.rs` lines and
its route; swap the path in `the_substrate_is_never_behind_a_flag`; remove it from
`exempt_from_mandatory_mfa` (the `mfa:false` claim lets the client route to enrolment); update the
account-gate docs and test. Publish `AccessTokenClaims` as an OpenAPI component so `openapi.json`
stays the connector (rule 7). Verify progenitor emits a type for an unreferenced component; if it
does not, add a frontend test pinning the claim keys and `Permission` names against
`openapi.json`, in the style of `web/frontend/src/api/mod.rs`'s stream-URL tests.

**This is a breaking API change:** `feat(api)!:` with a `BREAKING CHANGE:` footer, shipped as its own
step. Old desktop builds are cut off by the raised minimum version. Access matrix: delete the
`me_gates()` row; add `/v1/features` to `public_gates()`. Tests re-pointed:
`services/api/tests/account_gate.rs` (probe and wall tests to `/v1/features`; suspended and erasing
tests to `/v1/me/profile` and to refresh), `feature_gating.rs`, `auth_lifecycle.rs`.

## 7. Device label and privacy

- `tessera.sessions.device_browser` and `device_os` hold a short family token each (`firefox`,
  `windows`). **No raw user agent, no IP.** Written at creation; filled on refresh only when NULL
  (sessions migrated from before this change).
- `tessera_axum::device::classify` is a hand-written ordered substring table, **no dependency**.
  Browser: `Edg/` Edge, `OPR/` Opera, `FxiOS`/`Firefox/` Firefox, `CriOS`/`Chrome/` Chrome,
  `Safari/` without `Chrome` Safari, else Other (order matters: Edge's UA contains Chrome and
  Safari). OS: iPhone/iPad/iPod before macOS, Android before Linux, `CrOS`, Windows, `Mac OS X`,
  Linux, else Other. The desktop app sends `User-Agent: TankoVault-Desktop/<version> (<os>)`, which
  the host maps to the app. Tested against a fixture table of real UA strings.
- `SessionDto` gains `device: Option<{browser, os}>`, `current`, `last_active_at`,
  `absolute_expires_at`; `id` becomes the stable session id (`family_id` kept, deprecated, for one
  release).
- **It is personal data.** A new privacy section (the registry gains schema-qualified tables):
  export lists each session's created, last active, expiry, ended at, reason and device; erasure
  deletes and is verifiable; `tankovault_grant_privacy_role()` gains `USAGE ON SCHEMA tessera`,
  `SELECT, DELETE` on the session tables and `EXECUTE` on both functions, checked by
  `services/privacy/tests/role.rs`. Retention: ended sessions are deleted 30 days after ending by
  the same sweep that prunes rotated refresh tokens older than the idle timeout. `docs/PRIVACY.md`
  states what is stored, why and for how long.

## 8. Packaging: the `tessera` crate family

### 8.1 The pattern it follows

`crates/dsr` is the template: a host-agnostic `dsr-core` without I/O, a sibling `dsr-store-pg` with
its own schema, migration history table and `.sqlx/`, and the `dsr-engine-boundary` repo-lint rule
that fails if anything under `crates/dsr` reaches a host crate. xtask already special-cases a
self-cached crate in `sqlx-prepare`; bootstrap already embeds an engine's migrations without
compiling its checked queries. `terrace-legal` plus `terrace-legal-axum` and
`web/frontend/crates/inkstone-ui` are further precedents.

### 8.2 Crates

| Crate | Path | Owns | I/O |
|---|---|---|---|
| `tessera-core` | `crates/tessera/core` | `TokenKeys`, `TokenSigner` and `Ed25519Signer`, `TokenProfile`, `NonceKeys`, mint/verify, claim envelope, revocation cache, refresh decisions (rotation, grace, reuse, absolute and idle limits), `dpop` (verify, nonces, `JtiWheel`, thumbprint, `sign_proof`), `DeviceLabel`, `Host`/`Store`/`ReplayGuard` traits, `opaque` handles | none |
| `tessera-pg` | `crates/tessera/pg` | `PgStore`, schema `tessera` and its migrations, `PgRevocationFeed` (listen, heartbeat, reload, poll, metrics), `PgReplayGuard`, the SQL contract | Postgres |
| `tessera-feed` | `crates/tessera/feed` | `ChangeSource` trait and the generic follow loop (deadlines, heartbeat, re-read, confirmation, degrade) | async runtime |
| `tessera-memory` | `crates/tessera/memory` | in-memory `Store`, `ReplayGuard` and `ChangeSource` for single-process apps | none |
| `tessera-sqlite` | `crates/tessera/sqlite` | `Store`, `ReplayGuard`, polling `ChangeSource`, migrations | SQLite |
| `tessera-redis` | `crates/tessera/redis` | `ChangeSource` with Redis pub/sub hints, confirmed against a store | Redis |
| `tessera-tower` | `crates/tessera/tower` | the HTTP gate as a tower `Layer` over `http::Request<B>`, credential parsing, `WWW-Authenticate` challenges | HTTP types only |
| `tessera-axum` | `crates/tessera/axum` | extractor, configurable refresh cookie and refresh transports (cookie or header), `device::classify`, re-exports the tower layer | HTTP types only |
| `tessera-client` | `web/frontend/crates/tessera-client` | `Keeper` (`ensure_fresh`, `call_with_retry`), proof building, nonce and clock offset, `ath` cache, tab-coordination state machine, unverified claim reading | none (no Dioxus, no `web-sys`) |
| `tessera-keys` | `web/frontend/crates/tessera-keys` | `ProofSigner` backends behind features: `web`, `software`, `windows-cng`, `macos-se` | platform |

Postgres and axum are **sibling crates, not features**: sqlx's offline cache is per package; xtask
and bootstrap need a migrations directory they can embed without compiling checked queries; a
verify-only host can link `tessera-core` without sqlx; and a feature-gated `query!` module would
drag that cache into every `--all-features` workspace build. `tessera-axum` has no `utoipa`
feature: the host keeps its `#[utoipa::path]` handlers and DTOs so `openapi.json` stays
byte-identical.

### 8.3 Boundary

The crates never depend on `tankovault-*`, `dsr-*` or any local package outside their family,
dev-dependencies included. `xtask/src/repo_lint/boundary.rs` generalises from one engine directory
to a list of families and adds a `tessera-boundary` rule. The dependency direction is host to
crate: `tankovault-auth` re-exports `tessera_core::opaque::{generate_handle, hash_handle}`, and a
test pins that existing stored digests stay valid.

### 8.4 Migrations

Crate-owned, in `crates/tessera/pg/migrations`, schema `tessera`, history table
`tessera._sqlx_migrations`: `0001_sessions.sql`, `0002_epochs.sql`, `0003_dpop.sql`. Host-owned, in
`migrations/`: `0075_tessera_adopt` (copy families into `tessera.sessions` and
`tessera.refresh_tokens`; `absolute_expires_at = greatest(first sign-in + 90 days, now() + 7 days)`
so the deploy does not sign everyone out at once; seed `subject_epochs`), `0076_auth_epoch_triggers`,
the step-up `session_id` column, the `0074` grants-function update, and finally
`0077_drop_public_refresh_tokens`.

**`tessera_pg::migrate` runs before the host's migrator**, because host triggers reference crate
functions and the crate references no host table (the opposite of dsr, which runs after because a
host migration grants on it). Bootstrap gains `migrate_tessera()`; the test harness runs it first;
xtask `sqlx-prepare` migrates `tessera` first, then `dsr`, and turns its single self-cached crate
into a list. Host queries that join `tessera.*` stay in the workspace `.sqlx/`.

### 8.5 Public API (`tessera-core`)

```rust
pub trait Subject: Clone + Eq + Hash + Debug + Send + Sync + 'static {
    /// Must be byte-identical to what the host's triggers pass to `tessera.bump_epoch`.
    fn to_ref(&self) -> Cow<'_, str>;
    fn from_ref(r: &str) -> Option<Self>;
}
pub trait HostClaims: Serialize + DeserializeOwned + Clone + Send + Sync + 'static {}

pub trait Host: Send + Sync + 'static {
    type Subject: Subject;
    type Claims: HostClaims;            // flattened beside the reserved claims
    type Refusal: Debug + Send + Sync;  // why a subject may not hold a session
    type Store: Store<Self::Subject>;
    /// Runs under the subject lock; must only read (lock order: host rows, then subject).
    fn load_claims(&self, tx: &mut StoreTx<'_, Self>, subject: &Self::Subject)
        -> impl Future<Output = Result<Admission<Self::Claims, Self::Refusal>, StoreError<Self>>> + Send;
    fn audit(&self, event: AuditEvent<Self::Subject>, meta: &RequestMeta) -> impl Future<Output = ()> + Send;
    fn sessions_ended(&self, subject: &Self::Subject) -> impl Future<Output = ()> + Send { async {} }
}
pub enum Admission<C, R> { Admit(C), Refuse(R), Gone }

impl<H: Host> Sessions<H> {
    pub fn new(host: H, store: H::Store, keys: KeyRing, policy: Policy, cache: RevocationCache) -> Self;
    pub async fn start(&self, meta: &RequestMeta, subject: H::Subject, proof: &VerifiedProof,
                       device: Option<DeviceLabel>) -> Result<Minted, StartError<H>>;
    pub async fn refresh(&self, meta: &RequestMeta, presented: &SecretString,
                         proof: &VerifiedProof) -> Result<Minted, RefreshError<H>>;
    pub async fn logout(&self, meta: &RequestMeta, presented: &SecretString) -> Result<(), StoreError<H>>;
    pub async fn end_session(&self, tx: &mut StoreTx<'_, H>, subject: &H::Subject, sid: SessionId,
                             reason: EndReason) -> Result<bool, StoreError<H>>;
    pub async fn end_all(&self, tx: &mut StoreTx<'_, H>, subject: &H::Subject,
                         reason: EndReason) -> Result<u64, StoreError<H>>;
    pub fn authenticate(&self, req: &AuthInput<'_>) -> Result<Principal<H>, AuthRejection>;
    pub async fn authenticate_degraded(&self, req: &AuthInput<'_>) -> Result<Principal<H>, AuthRejection>;
    pub async fn reauthorize(&self, tx: &mut StoreTx<'_, H>, p: &Principal<H>) -> Result<(), AuthRejection>;
    pub async fn list(&self, subject: &H::Subject) -> Result<Vec<SessionInfo>, StoreError<H>>;
    pub fn cache(&self) -> &RevocationCache;
}

pub enum AuthRejection { Missing, Invalid, Stale, SessionEnded, UseNonce, InvalidProof, Unavailable }
pub enum RefreshError<H> { NoSession, Expired, SessionEnded, ReuseDetected, KeyMismatch,
                           Refused(H::Refusal), Store(StoreError<H>) }
pub enum EndReason { Logout, UserRevoked, AdminRevoked, PasswordChanged, PasswordReset,
                     EmailChanged, ReuseDetected, Refused, Erasure, DpopKeyMismatch }
```

Reserved claims are `ver, sub, sid, uep, cnf, iat, exp, jti`; host claims are
`#[serde(flatten)]`, and `tessera_core::testing::assert_no_reserved_claims::<C>()` lets a host check
it does not collide. Native `impl Future + Send`, no `async-trait`.

### 8.6 What stays in `services/api` as glue

`session_host.rs` (new) implements `Host` as `TankoHost`: `Subject = UserId`,
`Claims = TankoClaims { name, perms, mfa, adult }`, `Refusal = AccountStatus`; `load_claims` is
today's resolve projection without the session `EXISTS`; `audit` maps to `AuditSink`
(`auth.refresh`, `auth.session.end` with the reason); `sessions_ended` voids export tickets. Also
host-side: `AuthUser` wrapping `Principal` with step-up and `ClientContext`; the `#[utoipa::path]`
handlers and DTOs; step-up (`renew_step_up` joining `tessera.*`); stream tickets and SSE; config to
`Policy` and `KeyRing`; the host migrations; the privacy sections.

### 8.7 Dependencies

No new crate enters either dependency graph except `wasm-bindgen-test` (dev-only). Server crates
use only existing workspace dependencies (`jsonwebtoken`, `secrecy`, `sha2`, `hmac`, `rand`,
`base64`, `serde`, `serde_json`, `time`, `uuid`, `thiserror`, `arc-swap`, `tokio`, `tokio-util`,
`tracing`, `metrics`, `sqlx`, `axum`, `axum-extra`; dev: `testcontainers` pinned as `dsr-store-pg`
pins it). Frontend crates use `futures-util`, `serde`, `serde_json`, `base64`, `web-sys`,
`wasm-bindgen`, `js-sys`, and the approved desktop promotions in §4.2.

`tessera-keys` has its own `[lints]` table, identical to the frontend workspace's except
`unsafe_code = "deny"` instead of `forbid`, with `#[expect(unsafe_code, reason = …)]` only on
`src/windows.rs`, a `// SAFETY:` comment on every block, and a repo-lint check that the table
otherwise matches. That exception is pending confirmation (§17).

### 8.8 Reuse in other projects

The crates stay in this workspace behind the boundary lint (decision 39); extracting them later is
a move, not a rewrite. What another project plugs in, and what it gets:

| Seam | Trait or type | Built in | A project may supply |
|---|---|---|---|
| Subject | `Subject` | none | its user, tenant or device id |
| Claims | `Host::Claims` | none | any serde type, flattened beside the reserved claims |
| Authorization and audit | `Host` | none | its admission, claims and audit sink |
| Signing | `TokenSigner` | `Ed25519Signer` | a KMS or HSM signer (`EdDSA` or `ES256`) |
| Verification | `TokenKeys::verifying` | JWK public keys | a verify-only service, fed from `jwks()` |
| Storage | `Store` | Postgres, SQLite, in-memory | its own database |
| Revocation feed | `ChangeSource` | Postgres `LISTEN/NOTIFY`, SQLite and in-memory polling, Redis pub/sub | its own bus |
| Replay guard | `ReplayGuard` | Postgres, SQLite, in-memory | a shared cache |
| HTTP | tower `Layer` | `tessera-tower`; axum extractor in `tessera-axum` | any tower-based server |
| Refresh transport | `RefreshTransport` | cookie (browsers), header (native clients, DPoP-bound only) | name and path of either |
| Client | `Refresher` | `tessera-client` (no Dioxus, no `web-sys`) | any Rust or WASM frontend |
| Proof keys | `ProofSigner` | `tessera-keys` backends | its platform's key store |
| Policy | `Policy`, `TokenProfile` | defaults | lifetimes, issuer, audience |

Rules that keep it reusable: no host names in the crates (the boundary lint), no framework type in
`tessera-core`, every backend a sibling crate rather than a feature (§8.2), and every security
property tested in the crate that owns it, so a new host inherits the tests' guarantees rather
than re-proving them.

A header-transported refresh token is accepted only with a DPoP proof and delivered only to a
DPoP-bound session: outside a browser there is no `HttpOnly` cookie to keep it from the
application, so the key binding is what makes a leaked token useless.

## 9. Lifetimes and configuration

| Variable (`TANKOVAULT_AUTH__…`) | Today | New |
|---|---|---|
| `ACCESS_TTL_MINUTES` | 15 | **30**, validated 5 to 60 |
| `REFRESH_TTL_DAYS` | 30 | 30, now documented as the idle timeout |
| `SESSION_MAX_DAYS` | none | **90**, absolute; must be at least the idle timeout. Cookie `Max-Age = min(idle, remaining absolute)` |
| `JWT_PREVIOUS_SECRET` | none | optional `SecretString`, verify-only; validated like the current key and different from it |
| `REVOCATION_LAG_SECS` | none | 5 |
| `DPOP` | none | `optional`, later `required` |
| `DPOP_NONCE_SECS` | none | 120 |
| `DPOP_ORIGIN` | none | see §4.1 |

Leeway drops from 60 s to 30 s: epochs are counters, so leeway matters only for `exp`. After any
config change: update `docs/CONFIGURATION.md` (`cargo run -p xtask -- config-docs` prints the
surface), run `just regenerate`, check with `cargo run -p xtask -- config-contract`. Verify that
the config derive accepts `Option<SecretString>` with `#[config(secret)]` (`mfa_encryption_key` is
precedent).

**Why 30 minutes is safe.** While an injected script runs it can mint tokens through refresh
anyway, so the lifetime bounds only replay after the script stops. With DPoP that replay is already
limited to pre-signed proofs (§4.4), and any session can be ended from the session list within the
notify latency.

## 10. Security analysis

L is the notify latency: milliseconds in practice, at most `revocation_lag_secs` (5 s) before an
instance goes Degraded and checks the database per request.

| Threat or event | Today | New | Worst case |
|---|---|---|---|
| Logout, revoke one session, operator forced sign-out | next request (DB read) | session in the revoked set via NOTIFY | ≤ L; 0 on elevated, `reauthorize` and refresh paths |
| Password change or reset, email change | next request | all sessions revoked plus epoch bump | ≤ L; refresh refuses at once |
| Reuse detected (theft) | family revoked, audited | same, exact via `replaced_by` | ≤ L |
| Suspension, erasure | next request | epoch bump, refresh refuses | ≤ L |
| Permission, MFA, adult change, rename | next request | epoch bump; mutations authoritative via step-up | ≤ L for reads, 0 for mutations |
| Stolen access token | usable to `exp` (16 min) or revocation | useless off-device (DPoP); pre-signed proofs ≤ 4 min | ≤ 4 min of pre-chosen pairs |
| Stolen refresh cookie | reuse detection, no absolute cap | useless without the key; session revoked as `dpop_key_mismatch`; 90-day cap | 0 off-device |
| Refresh CSRF | `SameSite=Strict`, `__Host-` | unchanged, plus a required proof | |
| Algorithm confusion | HS256 pinned | HS256 and ES256 allow-lists; `kid` allow-list | |
| Signing-key compromise | rotate, everyone signed out | drop the key; access tokens die, sessions re-mint transparently | |
| NOTIFY lost, listener dead | n/a | heartbeat → Degraded → per-request DB check; DB down → 503 | ≤ L before fallback |
| Mint racing a bump | n/a | subject lock; bump notifies after commit | no stale token survives |
| Operator SQL edit | next request | triggers fire | ≤ L |
| False theft alarm after a revocation | present (bug 2.3.1) | fixed | |

**Security bar:**

| # | Requirement | Status |
|---|---|---|
| 1 | No revocation regression | Meets, with a bounded relaxation: reads ≤ L, writes, elevated requests, `reauthorize` and refresh 0 |
| 2 | Fail closed everywhere | Meets: unknown `kid`, parse failure, wrong `alg`, a `jwk` with `d`, bad nonce, seen `jti`, full `jti` cap, unreachable shared guard, missing snapshot, listener past its bound, malformed subject ref all reject; Degraded checks the database; a ref-format mismatch is pinned by a test |
| 3 | Keys as secrecy types, `kid` rotation with overlap, algorithm pinned | Meets |
| 4 | Bounded post-XSS replay | Meets: a token or cookie is useless off-device; pre-signed proofs ≤ 4 min; remaining: abuse while the script runs, and cross-instance GET replay of a passively captured proof |
| 5 | Refresh cookie and reuse detection preserved; absolute lifetime | Meets: cookie unchanged and now key-bound; 90 days absolute, 30 idle |
| 6 | No secrets or extra personal data in claims | Meets: `cnf.jkt` is a public-key hash; `perms`, `mfa`, `adult` were already served to the same client |
| 7 | Audit for every session-ending and theft event | Meets once added: `auth.session.end` for every reason (today four are missing), reuse, `dpop_key_mismatch` |
| 8 | No CSP widening, no `eval` | Meets |
| 9 | End-to-end tests for every path, including multi-instance and disconnect | Meets (§13); the browser test covers a reopened IndexedDB connection, not a literal page reload |

## 11. Performance

| | Today | New |
|---|---|---|
| Auth DB round trips per request | 1, plus 1 with `X-Step-Up` | **0** when healthy; 1 with `X-Step-Up` (now authoritative), 1 in `reauthorize` paths, 1 in Degraded mode |
| Server CPU per request | HMAC ~2 µs plus a pool checkout | HMAC ~2 µs, ES256 verify ~80-150 µs (`ring`, already a dependency, ~40 µs if profiling demands), `ath` ~1 µs, nonce ~2 µs, lookups < 0.1 µs; an LRU of parsed verifying keys by `jkt` skips JWK parsing |
| Refreshes per active session | one per ~14 min | one per ~29 min, plus one per epoch bump affecting the user, plus wake refreshes only when expired |
| `refresh_tokens` growth | unbounded | about half, and pruned |
| Request size | | DPoP proof ~560 bytes; token +50 bytes |
| Client signing | | web SubtleCrypto 0.1-0.3 ms; desktop phase 1 ~50-100 µs; TPM milliseconds (tens on slow TPMs); Secure Enclave 1-5 ms |
| Writes without Redis | | one `UNLOGGED` insert for the shared `jti` |
| Background per instance | none | one `LISTEN` connection, a 0.5 qps heartbeat, a 30 s delta poll |

At 500 requests per second the ES256 verify is about 5% of one core.

## 12. Rollout and step order

Every step compiles, is tested, and ships on its own.

1. **`tessera-client` and frontend resilience:** `ensure_fresh`, retry once, `on_wake`,
   BroadcastChannel coordination; Home migrated. No server dependency. **This alone fixes the
   reported Home bug.**
2. **`tessera-core`** with unit tests; `tankovault-auth` re-exports `opaque`. No behaviour change.
3. **`tessera-pg`:** migrations 0001-0003, store, feed, replay guard, integration tests against a
   toy host; xtask `sqlx-prepare` list; boundary lint; bootstrap and harness migrate `tessera`
   first. Not used by the API yet.
4. **`tessera-axum`:** `DpopAuthLayer`, cookies (the API's copy still present), operations,
   `device::classify`.
5. **api-client hooks** with a no-op signer; regenerate. No behaviour change.
6. **API switch-over A:** host migrations 0075/0076 and step-up `session_id`; `TankoHost`; sessions
   minted through tessera as version-2 tokens; the extractor still decides from the database
   (reading `tessera.sessions`, admitting legacy tokens) while the feed runs in **shadow mode**,
   computing the cache verdict beside it and counting mismatches, which validates trigger coverage
   in production before anything depends on it; the new ProblemKinds; `SessionDto` changes;
   `GET /v1/features` and `AccessTokenClaims`; privacy section and `PRIVACY.md`;
   `auth.dpop = "optional"` (a proof at login creates a bound session, a proof at refresh binds an
   unbound one; bound sessions require `DPoP`, unbound keep `Bearer`); regenerate OpenAPI, sqlx and
   the config contract.
7. **Frontend DPoP:** `tessera-keys` `web` and `software` backends, the `frontend-browser` CI job,
   desktop `User-Agent`. The desktop release raises the minimum supported version.
8. **API switch-over B:** cache verdict on the hot path, Degraded fallback; DPoP enforced for bound
   tokens; shared `jti` guard; stream tickets bound; SSE local events without NATS; access TTL 30;
   `reauthorize` through the crate.
9. **Frontend reads authorization from claims:** `CapabilitySet` from claims plus `/v1/features`;
   SSE `session` and `features` events.
10. **Remove `/v1/me/capabilities`** (breaking; §6).
11. **After one idle window (30 days):** `auth.dpop = "required"`, `sessions.jkt NOT NULL`, `Bearer`
    refused everywhere; refresh-token and ended-session pruning; migration 0077; delete the old
    code (`crates/auth/src/token.rs` mint and verify, `crates/db/src/repo/users/{sessions,refresh_tokens}.rs`,
    `permissions::resolve_for_session`, the legacy-token path, shadow mode); `xtask dpop`; docs.
8a. **Reusable signing and adapters:** `TokenSigner` with `Ed25519Signer`, `iss`/`aud`/`typ`,
   staged rotation, `NonceKeys` (in `tessera-core`); configurable refresh cookie, header refresh
   transport, `tessera-tower` (in #771); the API's signing-key, nonce-key, issuer and audience
   configuration, `xtask keygen`, the rotation runbook.
8b. **Backends:** `tessera-feed` with `ChangeSource`, `tessera-memory`, `tessera-sqlite`,
   `tessera-redis`; tessera-pg moves onto `ChangeSource` with its tests unchanged in substance.
12. **Phase 2, separately:** `windows-cng` and `macos-se` backends, the `frontend-windows-keys` CI
    job, backend selection and fallback. Blocked on §17.

**Test harness.** `bearer()` becomes `h.sign_in(user) -> TestSession { key, token }` using fixed
PKCS#8 DER test keys and `tessera_core::dpop::sign_proof`; `h.request(session, req)` signs every
request; nonces come from a test-only `Nonces::issue`. About 160 call sites change. Tests that
change state after minting must sign in again or expect `token_stale`. A helper builds two
`AppState`s on one database.

**Operators.** `docs/OPERATIONS.md:472-475` documents `curl -H "authorization: Bearer $TOKEN"`,
which stops working under `required`. `xtask dpop` (approved, no new dependency) replaces it:
`xtask dpop session start --origin <url> --key key.der --user <name>` (password and TOTP from stdin
or `TANKOVAULT_PASSWORD`, held as `SecretString`), `xtask dpop curl <METHOD> <path> [--data @file]
[--step-up]`, `xtask dpop session end`. Keys are generated with OpenSSL as documented in the
runbook. The session file (`<config dir>/tankovault-dpop/<origin>/session.json`, mode 0600) holds
the refresh cookie and the key path and is documented as a credential. `OPERATIONS.md` also gains
key rotation, the `LISTEN` requirement, Degraded mode and the `auth.dpop` rollout.

## 13. Tests

Every regression test's doc comment names the bug it pins (rule 8).

**Frontend (`tessera-client`, both features):** `a_screen_opened_after_sleep_refreshes_before_it_asks`
(the Home bug); concurrent callers share one refresh; a 401 is retried exactly once; a refresh 401
signs out and never retries; a transient refresh failure is not a sign-out; every retry attempt
carries a new `jti` and the current `ath` (a replayed proof on retry is refused);
`use_dpop_nonce` retried exactly once; a clock jump is reported as a wake; three tabs produce one
refresh, a broadcast token is adopted, a lost leader times out into a self-refresh;
`a_renewal_does_not_refetch_capabilities_but_a_claims_change_does`.

**`tessera-core`:** key ring (current signs, previous verifies only, unknown `kid` rejects, header
`alg` ignored); reserved-claim collisions; an expired genuine token is `Stale`, not `Invalid`;
super-user compaction; claims carry no email or address; cache verdicts, `>=` on epochs, merge by
max, eviction timing, Degraded past the cap and before the first load; the refresh decision table
as a pure function (rotation, grace on a live family, reuse beyond grace, replay into a dead family
is reuse, revoked without successor is `SessionEnded`, absolute and idle limits); `opaque` digests
byte-identical to today's; subject ref round trip; the DPoP verifier against wrong `htu`/`htm`
(query-only difference accepted), `alg` `none`/`HS256`/`RS256`, a `jwk` with `d`, non-canonical
`x`, thumbprint mismatch, nonce rotation (previous bucket accepted, older refused with a new nonce,
another `jkt`'s nonce refused, previous-key nonces accepted), `iat` ±299 s accepted and ±301 s
refused, `jti` cap fails closed.

**`tessera-pg` (`--features integration`, testcontainers):** a toy host with a toy trigger calling
`tessera.bump_epoch`; rotation and reuse ported from `services/api/tests/auth_flows.rs`, including
the lock-wait tests; a bump racing a refresh never mints a current-looking stale token; host-locks-
then-bumps against refresh loops never deadlocks (pins the lock order); **two feeds on one
database** (the multi-instance NOTIFY path); **`pg_terminate_backend` on the LISTEN backend goes
Degraded, then reloads Healthy** (the disconnect fail-closed path); a starved heartbeat degrades
within the lag bound; `forget_subject` tombstones; the `SECURITY DEFINER` bump works from an
`EXECUTE`-only role.

**Host triggers (Docker):** one per claim input proving it bumps, end to end to a `Stale` verdict
for `UserId::to_ref()`; negative cases (`last_login_at`, `last_step`, `last_used_at`, labels,
passkeys, `notification_prefs` do not bump); a batch delete bumps once per user.

**API integration (Docker):** a revoked permission makes the token stale on the next request; a
suspension ends access and refresh; **logout on one instance kills the access token on another**;
a killed listener falls back to the database and still refuses a revoked session; requests before
the first snapshot are checked against the database; a revoked session's cookie is not reported as
theft; the absolute lifetime ends a session however active; `reauthorize` refuses a stale epoch; an
elevated request with a stale epoch answers `token_stale`; a step-up grant from session A does not
work with session B; a stream ticket from a revoked session is refused; an open stream ends on
revocation and announces a claims change; SSE without a bus still delivers `session` and `features`;
a rename makes tokens stale; proof replay refused on the same instance and, for writes, on another;
a replayed GET proof is accepted on a second instance only inside the nonce lifetime (pins the
stated residual risk); a stolen access token without the key is refused as `Bearer` and with another
key's proof; a stolen cookie without the key is refused, revoked as `dpop_key_mismatch` and audited;
an unreachable shared guard on a write is 503; every session-ending reason writes its audit event;
`/v1/features` probe with the wall up and absent; privacy export and erasure of sessions; both access
matrices gain a stale-token leg, a revoked-session leg, a missing-proof leg, a bad-proof leg and a
`Bearer`-with-bound-token leg; `a_replay_into_a_dead_family_is_reuse_even_inside_the_grace_window`
kept unchanged; legacy tokens admitted through the database (temporary).

**Keys:** IndexedDB (`wasm-bindgen-test`, headless Chrome and Firefox): generate, store, drop every
handle and close the connection, reopen, load, sign, verify against the stored public JWK, unchanged
thumbprint, private export refused. A literal page reload cannot be scripted inside
`wasm-bindgen-test`; a reopened connection is what a reload depends on. Desktop phase 1:
`StoredSession` keeps `dpop` across rotation and drops it on server switch and `forget`. Phase 2:
fixed-vector conversions (`BCRYPT_ECCPUBLIC_BLOB` to JWK, DER to `r‖s`), backend selection with
fakes, key loss leads to sign-out, the Windows software-KSP integration test. Device classifier
fixture table.

## 14. CI and tooling

- **`frontend-browser`** job in `.github/workflows/ci.yml`: gated on frontend changes,
  `ubuntu-latest`, pinned actions as elsewhere, `wasm32-unknown-unknown`, `wasm-bindgen-cli` pinned to
  the lockfile's `wasm-bindgen` (0.2.130) with a `renovate:` comment and a repo-lint invariant that
  the two match; runs `cargo test -p tessera-keys --features web --target wasm32-unknown-unknown`
  under `wasm-bindgen-test-runner` against the preinstalled Chrome and Firefox drivers. Tests live
  in `tessera-keys/tests/browser.rs` behind `#![cfg(target_arch = "wasm32")]`. Added to the `ci`
  verdict job's `needs`. Safari goes on the manual release checklist.
- **`frontend-windows-keys`** (phase 2): `windows-latest`, `cargo test -p tessera-keys --features windows-cng`,
  exercising the software-KSP path (create, sign, verify with `p256`, export refused, delete).
- **`xtask ci`:** both jobs are CI-only gates (browser, driver or Windows host), listed as such in
  `xtask/src/ci.rs`'s doc and in `CLAUDE.md`'s "What `xtask ci` cannot tell you". The offline
  `frontend wasm` gate and its `ci.yml` step gain `--all-targets` so the browser tests at least
  compile offline. The gate count stays the same.
- CI adds `cargo test -p tessera-pg -p tessera-axum --features integration`.
- New repo-lint checks: the `tessera-boundary` rule, header redaction for `Authorization`, `DPoP`
  and `DPoP-Nonce`, `tessera-keys` lint parity, the `wasm-bindgen-cli` pin.

## 15. File list

- **New crates:** `crates/tessera/{README.md, core, pg, axum}`,
  `web/frontend/crates/{tessera-client, tessera-keys}`.
- **Host migrations:** `0075_tessera_adopt`, `0076_auth_epoch_triggers`, step-up `session_id`, the
  `0074` grants-function update, `0077_drop_public_refresh_tokens`.
- **Privacy:** `crates/db/src/repo/privacy/sections/{mod,erase,queries}.rs`, `docs/PRIVACY.md`.
- **`services/api`:** new `session_host.rs`, `features.rs`; edited `state.rs`,
  `auth/{session,login,register,mfa,passkey,password}.rs`, `me/{account,notifications,mfa}.rs`,
  `admin/{stream.rs, users/access.rs}`, `step_up.rs`, `stream_tickets.rs`, `account_gate.rs`,
  `series.rs`, `lib.rs`, `openapi.rs`, `error.rs`, `config.rs`, `main.rs`; deleted
  `me/capabilities.rs`; tests `account_gate`, `feature_gating`, `auth_lifecycle`, `auth_flows`,
  `me_access_matrix`, `admin_access_matrix` plus new DPoP and multi-instance suites.
- **Deleted in step 11:** `crates/auth/src/token.rs` mint and verify;
  `crates/db/src/repo/users/{sessions,refresh_tokens}.rs`; `permissions::resolve_for_session`.
- **Test support:** `crates/test-support/src/lib.rs`, `services/api/test-support/src/lib.rs`.
- **Bootstrap:** `services/bootstrap/src/lib.rs` (`migrate_tessera` first).
- **`crates/api-client`:** hand-written `src/hooks.rs`; `lib.rs` regenerated.
- **`xtask`:** `main.rs` (client generation, `sqlx-prepare` list), `ci.rs`,
  `repo_lint/boundary.rs`, new repo-lint checks, new `dpop.rs`.
- **Frontend:** `src/api/{auth.rs (new), mod.rs, error.rs, session_store.rs}`,
  `src/state/{mod.rs, jwt.rs, capabilities.rs, account_wall.rs}`, `src/components/shell.rs`,
  `src/live.rs`, `src/views/home.rs`, `src/platform/{mod,web,desktop}.rs`, `Cargo.toml`.
- **CI:** `.github/workflows/ci.yml`.
- **Docs:** `ARCHITECTURE.md` §16 and §17.4 (including the stale cookie path),
  `OPERATIONS.md`, `CONFIGURATION.md`, `OBSERVABILITY.md`, `PRIVACY.md`, `CLAUDE.md`.

## 16. Alternatives considered

- **Keep the per-request database read and only lengthen the TTL.** Simplest, but keeps the round
  trip the redesign exists to remove.
- **Opaque session ids instead of a JWT.** Forces the per-request read and drops the one bound the
  expiry still gives.
- **Redis as the invalidation bus or a hard dependency.** Redis and NATS are optional today;
  Postgres `LISTEN/NOTIFY` needs no new infrastructure.
- **Epoch bumps in Rust code.** Would miss the privacy service and operators' SQL.
- **mTLS sender-constraining (RFC 8705) for reader sessions.** Rejected: a browser page cannot
  provision or select a client certificate, so the SPA (the main client) could not use it; TLS
  usually terminates at a proxy, which would have to forward the certificate in a header the API
  must trust; it needs a per-device CA, renewal and revocation; and it adds no protection over DPoP
  (both stop off-device replay, neither stops on-device abuse). mTLS **between TankoVault's own
  services** (API, privacy, render, solver) remains a reasonable, separate hardening project.
- **Web Locks for tab coordination.** Behind `web_sys_unstable_apis`; BroadcastChannel is stable.
- **Ed25519 or RSA for DPoP.** Ed25519 is not universal in WebCrypto; RSA proofs are large and
  key generation slow.
- **A rebind endpoint for phase-2 key migration.** A new authenticated surface for a one-off
  migration; natural session end suffices.

## 17. Open items

1. **Windows CNG against `forbid(unsafe_code)`.** The frontend workspace forbids unsafe code
   (`web/frontend/Cargo.toml:346`) and chose `winsafe` over `windows` for that reason (`:273-276`).
   Every NCrypt call in `windows` is `unsafe fn`, and no safe NCrypt wrapper is in the graph. The
   plan confines it to `tessera-keys/src/windows.rs` under a crate-local `deny` with a narrow
   `#[expect]` and a lint-parity check. Confirm that exception, or drop the Windows hardware backend
   (Windows then uses phase 1). Blocks step 12 only.
2. **macOS has no desktop release target.** The release matrix builds Windows and Linux only
   (`.github/workflows/release-please.yaml:1552-1559`), and Secure Enclave keys need a code-signed
   app with a keychain-access-group entitlement. The `macos-se` backend compiles behind its `cfg`
   but cannot ship until a signed macOS build and CI job exist.

3. **cert-manager signing keys (later, not scheduled).** Load the token signing key from a
   cert-manager `Certificate` Secret (`privateKey: {algorithm: Ed25519, encoding: PKCS8,
   rotationPolicy: Always}`): PEM decoding in the host, and a file watch that stages a renewed key
   as `next`, promotes it after a delay longer than the kubelet's Secret sync (about two minutes),
   and keeps the old public key as `previous` for `access_ttl` plus leeway, so a renewal signs
   nobody out. A test with a cert-manager-generated key confirms the PKCS#8 layout. Optional
   beyond that: CA-anchored verification against a trust-manager bundle, which needs an X.509
   path-validation dependency (needs approval) and the signing certificate in each token (`x5c`)
   or a fetched JWKS. Not started; the reuse seams (§8.8) already allow it without changing
   `tessera-core`.

## 18. Decision log

| # | Decision | Answer |
|---|---|---|
| 1 | Core architecture | Claims in the token; per-subject epoch and per-session revocation in Postgres; in-memory mirror via `LISTEN/NOTIFY`; refresh is the only path that reads the database and mints |
| 2 | Access TTL | 30 min |
| 3 | Session lifetimes | 90 days absolute, 30 days idle |
| 4 | How epochs are bumped | Database triggers |
| 5 | Degraded mode | Recheck against the database per request |
| 6 | `the_token_carries_no_authorization_claim` | Retired and replaced (§3.1) |
| 7 | Step-up grants | Bound to the session |
| 8 | Old desktop clients | Raise the minimum version |
| 9 | Table growth | Prune rotated refresh tokens older than the idle timeout; delete ended sessions 30 days after they end |
| 10 | Packaging | Extractable crate family |
| 11 | Its name | `tessera` |
| 12 | Subject id | Text ref, `COLLATE "C"` |
| 13 | Sign-in lock | Sign-in takes the subject lock |
| 14 | Privacy registry | Supports schema-qualified tables |
| 15 | Device label | Browser and OS family only; personal data; exported, erased, 30-day retention |
| 16 | Tab coordination | BroadcastChannel |
| 17 | Rename | Bumps the epoch |
| 18 | `/v1/me/capabilities` | Dropped; permissions from claims; features and admission via `GET /v1/features` |
| 19 | SSE without NATS | Session and feature events from the local feed; notifications stay NATS-only |
| 20 | DPoP | In scope now, RFC 9449 |
| 21 | Desktop phase-1 dependencies | `p256` (`ecdsa`) and `getrandom`, direct, desktop-only |
| 22 | Browser test | `wasm-bindgen-test` plus a headless Chrome and Firefox CI job |
| 23 | Desktop phase 2 | Planned: Windows CNG/TPM, macOS Secure Enclave, Linux phase 1; shipped separately |
| 24 | Operator helper | `xtask dpop` plus an updated `OPERATIONS.md` |
| 25 | Security scheme id | Keep `bearer_auth`, scheme `DPoP` |
| 26 | DPoP origin | `auth.dpop_origin`, defaulting to the WebAuthn origin, then `email.base_url`; may carry a path prefix |
| 27 | Access-token signing | HS256 with a `kid` ring holding one previous key |
| 28 | Proof algorithm | ES256 only |
| 29 | Crate split | Sibling crates, not features |
| 30 | Schema | Own schema `tessera`, migrated before the host |
| 31 | Where the epoch lives | `tessera.subject_epochs` with a crate-owned lock row; lock order host rows, then subject |
| 32 | Theft against an ended session | `replaced_by` distinguishes rotation from a session-ending revocation |
| 33 | Stale tokens | `token_stale` problem type; the client retries at most twice |
| 34 | Replay protection | Stateless HMAC nonces (120 s buckets); per-instance `jti` wheel; shared `jti` check on writes, elevated requests and refresh (Redis if present, else a Postgres `UNLOGGED` table) |
| 35 | Claims contract | `AccessTokenClaims` published as an OpenAPI component |
| 36 | Phase-1 to phase-2 keys | By natural session end; no rebind endpoint |
| 37 | Platform key code | Isolated in `tessera-keys` |
| 38 | mTLS for reader sessions | Rejected (§16); service-to-service mTLS is a separate project |
| 39 | Reuse | Crates stay in this workspace; extract later if needed |
| 40 | Access-token signing (supersedes 27) | Asymmetric through a pluggable `TokenSigner`; `Ed25519Signer` built in, `ES256` for KMS/HSM; staged rotation with `next` and `previous` |
| 41 | Audience restriction | `iss` and `aud` required on every token, `typ=at+jwt` required |
| 42 | Backends | Postgres, SQLite, in-memory, and a Redis change feed, behind `Store`, `ReplayGuard` and `ChangeSource` |
| 43 | Adapters and clients | A generic tower layer, the axum extractor, and non-browser clients through a DPoP-bound header refresh transport |
| 44 | New dependencies | `ed25519-dalek` (direct; already in the build), sqlx `sqlite`, `redis` with tokio |
| 45 | Windows CNG `unsafe` (§17.1) | Approved, confined to `tessera-keys/src/windows.rs` under a narrow `#[expect]` |
| 46 | macOS Secure Enclave (§17.2) | Later: compile-only until a signed macOS build exists |
| 47 | Desktop key and refresh cookie in memory | `secrecy` types in the frontend workspace (new dependency, approved) |
| 48 | Step 11 timing | Built now as a draft PR, held until 30 days after step 8 is deployed |
| 49 | Recurring CodeQL false positives | Restructure the code (explicit `set_secure(true)`, random test keys); no CodeQL config change |

Decisions 1-26 and 38 were made by the project owner; 27-37 are planning recommendations adopted
without objection.
