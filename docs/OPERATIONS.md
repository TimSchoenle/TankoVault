# Operations and hardening

The runtime every backend service shares, `crates/service`: what it provides and how an operator
configures it.

Configuration is layered (defaults → `$TANKOVAULT_CONFIG` TOML → `TANKOVAULT_*` env →
`$TANKOVAULT_SECRETS_DIR` files → `TANKOVAULT_<KEY>_FILE`), so every key below has an
environment form: nest with `__`, e.g. `rate_limit.auth.per_minute`
→ `TANKOVAULT_RATE_LIMIT__AUTH__PER_MINUTE`. The same spelling names a file in the secrets
directory (`rate_limit__auth__per_minute`). This document explains what the settings *mean*;
[`CONFIGURATION.md`](./CONFIGURATION.md) is the exhaustive key-by-key reference.

---

## 1. Operational endpoints

Mounted **outside** the middleware stack, so a rate limit or a body cap can never make a
healthy replica look unhealthy to its orchestrator.

| Path | Meaning |
|---|---|
| `GET /health` | **Liveness.** The process is up and its executor is scheduling. Checks nothing external: a failing dependency must not trigger a restart loop that deepens the outage. |
| `GET /ready` | **Readiness.** Probes every registered dependency concurrently, each bounded at 2s. `200` when all answer; `503` with a per-dependency JSON body otherwise. |
| `GET /metrics` | Prometheus exposition, or `404` when metrics are disabled. Served on its own listener (`TANKOVAULT_METRICS__LISTEN`, default `0.0.0.0:9090`), not the request-facing port. |

`/ready` body when something is down:

```json
{"status":"down","checks":[{"name":"postgres","status":"up"},
                           {"name":"nats","status":"down","detail":"connection refused"}]}
```

Per-service readiness dependencies:

| Service | Probes | Rationale |
|---|---|---|
| `api` | postgres | NATS absence only disables `/v1/me/stream`, which already degrades to `503`. |
| `control-plane` | postgres, nats | Cannot plan a run without one or publish it without the other. |
| `worker` | postgres, nats | Nothing to consume without NATS; nowhere to record it without Postgres. |
| `notifier` | postgres, nats | Same. |
| `sync` | postgres | A third-party provider outage is expected and degrades per-request; probing it would flap readiness on someone else's uptime. |
| `render`, `challenge-solver` | *(none)* | Stateless. The browser is launched lazily by design, so probing it would report a healthy replica as down until its first render. |
| `frontend` | api upstream | The only dependency it has. Without it, a frontend whose upstream is gone reports healthy and keeps serving an app that cannot load a page of data. |

The `worker` has no HTTP contract of its own but serves this listener anyway
(`TANKOVAULT_BIND_ADDR`, default `0.0.0.0:8085`), so a wedged worker is visible.

The `frontend` also exposes `GET /healthz` as a legacy alias of `/health`, kept only because
the retired nginx image published that path. Nothing in the stack uses it.

### The container healthcheck

Every service image carries a Docker `HEALTHCHECK`, which is what lets `depends_on` say
`service_healthy`, not `service_started`. It cannot be an HTTP probe: these are
`scratch` images with no shell, no `wget` and no `curl`, so there is nothing to run a
`CMD-SHELL` with. The binary probes **itself** instead:

```yaml
test: ["CMD", "/usr/local/bin/tankovault-service", "--healthcheck"]
```

`--healthcheck` is an argv branch taken at the very top of `main`, before config loading and
telemetry (`crates/service/src/healthcheck.rs`). It TCP-connects to the service's own
`bind_addr` (read from the same configuration the server binds, so a rebind is followed
automatically) and exits `0` or `1`.

It is a **liveness** probe by design, and deliberately not an HTTP `GET /ready`: "the listener
is accepting" is what should trigger a restart, whereas "Postgres is reachable" is a traffic
routing decision, and conflating them turns a database blip into a fleet-wide restart loop.
`/ready` answers the second question over HTTP for anything that can speak it.

---

## 2. Toggles

Each toggle is a **wiring** decision resolved once at boot, never an `if` at a call site.
These are deployment settings, distinct from the runtime **feature flags** in §4: see the
comparison there for which mechanism a given switch belongs in.

### `metrics`

```toml
[metrics]
enabled       = true            # false → no recorder is installed at all
route         = "/metrics"
listen        = "0.0.0.0:9090"  # own listener; null merges the scrape onto the primary port
http_requests = true            # per-request counter/histogram/gauge
```

`enabled = false` means the process-wide Prometheus recorder is never installed, so
`metrics::counter!` calls throughout the workspace dispatch to the crate's default dropping
recorder and retain nothing. Domain code is unchanged either way. The scrape route answers
`404`, not an empty body, so a misconfigured scrape target fails loudly in Prometheus
instead of drawing a silently flat graph.

`http_requests` is separate because the request histogram is the expensive part: a service
can keep cheap domain counters while dropping per-route cardinality.

Emitted metrics are **not listed here.** The inventory is
`tankovault_service::metrics::CATALOGUE` (`crates/service/src/metrics.rs`), which carries every
metric's type, unit, help text and emitting services, and is what publishes the `# HELP`/`# TYPE`
lines on the scrape. `xtask repo-lint` fails on any call site whose metric has no row there, and
on any row nothing emits.

This file deliberately holds no copy of that list. A second list is how the first one goes
stale, so there is one list and a gate on it.
[`OBSERVABILITY.md`](./OBSERVABILITY.md) groups the same metrics by concern with the label values
and the operator notes.

`route` is axum's **matched path** (`/v1/series/{id}`), never the concrete URI: an
unrouted path is attacker-controlled and would otherwise be an unbounded label source, so
those are folded into a single `unmatched` label. `status` is the **exact code**, not a class.

No metric carries the emitting service's name; `TANKOVAULT_TELEMETRY__SERVICE_NAME` is a log
field. Prometheus' `job` label is what identifies the service, which is why the scrape config
declares one job per service.

Probe traffic appears in none of these: `ops_router` is merged outside the middleware stack, so
`/health` and `/ready` never reach the metrics layer.

A request the client abandons is counted in `http_requests_in_flight` but **not** in
`http_requests_total` or `http_request_duration_seconds`, which are recorded from the response
that a dropped future never produces. This is why long-lived `/v1/me/stream` connections are
largely invisible in the counter and the histogram while being fully visible in the gauge.

**Collection, dashboards and alerts:** [`OBSERVABILITY.md`](./OBSERVABILITY.md). It carries the
metric inventory above with its label values, the recording and alerting rules, the runbook entry
for every alert, and (the part worth reading before writing a new rule) the list of documented
failure modes this stack currently emits **nothing** for.

### `telemetry.sentry`

```toml
[telemetry.sentry]
enabled            = false   # true → install the client, the panic hook and the tracing layer
dsn                = ""      # required when enabled; a credential, so mount it as a secret
traces_sample_rate = 0.0     # fraction of traces this service *starts*; 0.1 is a normal figure
capture_level      = "error" # least severe record that becomes an issue
breadcrumb_level   = "info"  # least severe record kept as the trail attached to one
send_default_pii   = false   # true → client IP, resolved user and unredacted request headers
```

Off is the default and the published compose value. `enabled = true` with no DSN **fails the
boot**: a reporter that reports nowhere is what `telemetry.otlp_endpoint` was removed for, and
refusing it is cheaper than finding out during an incident. So is a sample rate outside
`0.0..=1.0`, or a DSN that does not parse; the error names the key and never quotes the DSN.

Like `metrics`, this is installed once per process, so it is one of the two blocks a
configuration reload cannot apply ([CONFIGURATION.md §7.3](./CONFIGURATION.md#73-rotation-without-a-restart)).
Rotating a DSN is a restart.

**What reaches Sentry.** Four sources, all off together:

- Every `tracing` record at or above `capture_level` becomes an issue; everything down to
  `breadcrumb_level` becomes the breadcrumb trail attached to the next one. Both sit *under* the
  subscriber's `EnvFilter`, so `TANKOVAULT_TELEMETRY__LOG_FILTER` is a ceiling on them: a filter
  of `warn` silently removes every `info` breadcrumb.
- A panic in any handler. The `CatchPanicLayer` still turns the same panic into a `500` for that
  one request; the two are complementary, not alternatives.
- Every routed endpoint of every HTTP service, through the shared stack: a hub per request (so
  concurrent requests cannot share a breadcrumb trail) and one transaction named by the
  **matched path**: `/v1/series/{id}`, never the concrete URI, for the same cardinality reason
  the metrics layer uses it.
- Every unit of **background work**, as its own transaction: one per scan task
  (`scan_task`), scheduler sweep (`scheduler_sweep`), duplicate sweep (`merge_sweep`),
  dispatch reconciliation (`dispatch_reconcile`), model build (`recsys_build`), sync
  reconciliation (`sync_reconcile`), metadata enrichment (`metadata_enrichment`), audit and
  credential sweep, and one per broker delivery (`bus_delivery`). Each is an ordinary
  `tracing` span, so the same context lands on the log lines whether or not Sentry is on.
- Nothing else. Probe traffic is invisible: `ops_router` is merged outside the middleware
  stack, exactly as it is for metrics.

**`send_default_pii` is a security setting.** On, events carry the client IP, the resolved user
and the full request header set (`Authorization` and `Cookie` included) to a third party. Off
is also what keeps `sentry-tower` redacting sensitive headers, so leaving it off is two controls,
not one. A deployment that publishes a data policy should treat turning it on as a change
to that policy.

#### The trace, end to end

One reader action is one trace across every service it touches, and the broker is not where it
stops:

| From | Carried on | To | Transaction there |
|---|---|---|---|
| browser → `frontend` | none (the trace starts here) | proxy | request |
| `frontend` | HTTP header | `api` | request |
| `api` | HTTP header | `control-plane`, `sync`, `worker` | request |
| `control-plane` sweep | **NATS header** | `worker` | `scan_task` |
| `worker` progress event | **NATS header** | `control-plane` | `bus_delivery` |
| `worker` chapter event | **NATS header** | `notifier` | `bus_delivery` |
| `notifier` live push | **NATS header** | `api` SSE relay | none |
| `worker` solve | HTTP header | `challenge-solver`, `render` | request |

Two mechanisms, one header name. Over HTTP it is
`tankovault_service::trace_headers()`, attached at three choke points: the API's `Upstream`
client, the shared solve client in `crates/fetch`, and the frontend proxy. Over the broker it is
`tankovault_bus`, which writes the header on **every** publish and reads it on **every**
delivery, so a new subject inherits the behaviour instead of having to remember it. A message
published while tracing is off carries no header block at all, so the wire bytes of a
Sentry-less deployment are unchanged.

The frontend proxy *overwrites* any inbound `sentry-trace`: that value is a client claim, and
the first hop under our control is the parent worth recording.

Work a request **detaches** stays in its trace too: the targeted sync push, a transactional
email, an operator-triggered duplicate sweep or model build. A `tokio::spawn` starts with a
fresh Sentry hub, so each of those is wrapped in `tankovault_service::in_current_trace`, which
binds the spawning task's hub. The rule when adding one: call it *outside* the spawned future,
because it captures the hub that is current when it runs.

`traces_sample_rate` is the fraction of traces a service **starts**, not a switch for taking
part in one. A service left at `0.0` still continues a trace handed to it, so a rate set on the
edge alone still produces a whole trace, but set it uniformly, because the service that starts
a trace is the one whose rate decides whether it exists at all.

The one hop deliberately **not** propagated is the call out to TRAWL from `render` and
`challenge-solver`. It is a third party, and a trace id is not something to hand one.

#### `release`, and whether a stack trace is readable

Left unset, `release` is `tankovault@<version of the binary>`: one tag across the tier, because
the nine images are cut from one workspace version and deployed together. Set it only to override
that, and set it to the same string everywhere if you do: a per-service release splits one
regression across nine of them.

Whether an issue arrives with **functions and line numbers or with bare addresses** is decided by
the release pipeline, not by anything here. Published images are stripped, so the SDK sends the
build-id of each loaded module and Sentry resolves the frames against debug files the `symbols`
job uploaded for that build, including a source bundle, so the frame opens on the actual line.
This happens only for images built by `release-please.yaml`, and only for an organisation that has
opted in with the `SENTRY_ORG` / `SENTRY_PROJECT` `release` environment secrets; a locally built image or a
private fork that has not will report addresses. [`RELEASING.md`](./RELEASING.md#sentry-debug-information-and-the-release-object)
has the chain and the credentials.

The SPA and the desktop client carry no Sentry SDK, so nothing is reported from a reader's
browser or machine and no JavaScript source maps exist anywhere in this repository.

### `audit`

```toml
[audit]
enabled              = true
record_ip            = false   # personal data (GDPR Art. 4(1)); opt in deliberately
record_user_agent    = false
retention_days       = 365     # 0 disables the sweep and keeps records forever
sweep_interval_hours = 24
```

`enabled = false` installs `NoopAuditSink` behind the same trait object. It is deliberately
silent: logging each dropped event would recreate the audit trail in the log stream and
defeat the decision to switch auditing off.

The privacy toggles are enforced **in the sink**, at the single point where data is
persisted, so no handler can retain an IP by constructing its event differently.

Recorded actions include `authz.denied`, `auth.login` (every outcome), `auth.refresh`
(token-reuse detection), `account.export`, `account.delete` (preceded by `account.delete.attempt`), and every privileged provider,
scan, merge and sync mutation.

### `rate_limit`

```toml
[rate_limit]
enabled              = true
backend              = "memory"   # or "redis"
trust_forwarded_for  = false

[rate_limit.global]    # anything without a stricter class
per_minute = 300
burst      = 60
[rate_limit.auth]      # login, register, reset, refresh: the guessing control
per_minute = 10
burst      = 5
[rate_limit.expensive] # data export, scan triggers, sync push/pull
per_minute = 30
burst      = 10
```

`per_minute` is the bucket's **refill rate**; `burst` is its **depth**. A burst below the
sustained rate is the normal case: 300/min with a 60-deep bucket absorbs a page load without
letting one client spend a whole minute's budget instantly.

`enabled = false` leaves the layer unmounted entirely: no per-request cost, and no
`X-RateLimit-*` headers.

**Backends.** `memory` is process-local: correct for one replica, but with `N` replicas the
effective limit is `N` times the configured one. `redis` holds one token bucket per
`(class, client)` in a Lua check-and-consume, so the limit means what it says across a
fleet. When Redis is unreachable the Redis backend **degrades to per-replica limits** (an
outage must neither take the edge down nor lift the limit) and logs and counts every such
failure. Every command is bounded by a 250 ms timeout and the client reconnects with backoff.

> **`trust_forwarded_for` is a security setting.** Enable it *only* behind a reverse proxy
> that overwrites `X-Forwarded-For`/`X-Real-IP`. With it on and no such proxy, any client
> can forge a fresh identity per request and bypass the limiter entirely.

Buckets are keyed by client IP, deliberately not by anything the client supplies: keying
on a bearer token would let an attacker mint a fresh bucket per request by sending a
different (even invalid) one. A service that has already *verified* a principal in an outer
layer may insert a `ratelimit::Principal` request extension, which the limiter prefers:
except on the `auth` class, which stays keyed by address because accounts cost nothing to
create.

### `security`

```toml
[security]
max_body_bytes       = 1048576   # 1 MiB
request_timeout_secs = 30
security_headers     = true
hsts                 = false     # enable only where the edge terminates TLS
hsts_max_age_secs    = 63072000
trust_request_id     = false

[security.cors]
allowed_origins   = []           # empty = same-origin only
allow_credentials = false
max_age_secs      = 3600
```

The CORS default is an **empty allowlist**, which rejects every cross-origin request. This
replaces `CorsLayer::permissive()`, which reflected any origin and allowed any method and
header: on an API serving authenticated user data, that let any site on the internet read a
signed-in user's watchlist, progress and account settings. The reference deployment serves
the frontend and API from one origin (the axum `frontend` server proxies `/v1/*` to the API),
so no CORS hop exists; a split-origin deployment must name its origins explicitly.

Always-on response headers when `security_headers = true`: `X-Content-Type-Options: nosniff`,
`X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`,
`Cross-Origin-Resource-Policy: same-origin`.

### Middleware order

Fixed in `HttpStack` so no service can get it subtly wrong. Outermost first:

```text
request-id → tracing → metrics → security headers → CORS → rate limit
           → timeout → body cap → compression → handler
```

Security headers and CORS sit *above* the rate limiter so they are applied to its `429` and
to the timeout's `408`, not only to handler responses.

---

## 3. Authorization: permissions, not roles

Authorization is **per-capability**. There is no role, no tier, and no ordering: a principal
holds a set of named [`Permission`](../crates/domain/src/permissions.rs) grants, each endpoint
asks for the specific thing it does, and permissions never imply one another:
`users.write` does not confer `users.read`. The single exception is the super user grant below,
which is deliberately not a role either.

The previous `user < operator < admin` tier was removed, not extended. It could not
express least privilege (letting someone triage the merge queue also handed them provider
editing, scan triggering and every user's linked-account state), and it made the requirement
invisible in the model: `at_least(Operator)` says how privileged a caller must be, not what
they are allowed to do.

**Grants are resolved from the database on every authenticated request**, not read out of the
access token. The token carries identity only. That is a deliberate cost: one indexed lookup
per request buys immediate revocation, which a claim baked into a 15-minute token cannot
offer at any price.

| Concept | Where |
|---|---|
| The capability registry (every permission, its group and description) | `tankovault_domain::Permission` |
| Storage | `user_permissions` (one row per user × capability, with `granted_by` provenance) |
| Resolution | `tankovault_db::repo::permissions::resolve` |
| Enforcement | `AuthUser::require` / `require_all`: a refusal is audited as `authz.denied` |
| What a caller may do | the access token's `perms` claim (`AccessTokenClaims` in `openapi.json`); enabled features from `GET /v1/features` |
| Catalogue + preset bundles for the admin UI | `GET /v1/admin/permissions` |

**Presets are not roles.** The console offers Reader / Operator / Administrator bundles as a
starting point; applying one expands to a checklist the administrator then edits, and only the
resulting set is stored. Nothing in the database or in an authorization decision knows presets
exist.

### The super user

One account holds `system.superuser`, a grant that answers **every** permission check,
including checks for capabilities added by a later release, which the enumerated grants of a
fully-privileged administrator would not cover until someone re-granted them.

It is created by the installer and by nothing else:

- `bootstrap seed-admin` claims it for the account it creates, and only while that account is
  the **only** one in the database. Re-running the job, or seeding a second administrator later,
  promotes nobody; the job's log line says which happened.
- Migration `0042_super_user` grants it retroactively to the earliest account that holds
  `users.permissions`: an existing deployment's owner, who could already grant themselves
  anything. A deployment whose accounts include no such holder gets no super user.
- A partial unique index makes a second one impossible, whatever writes the row.

**A deployment with no super user is reconciled at boot.** The installer's claim only covers an
empty database, so it misses the deployment whose users registered before the seed job ran, and
the one whose owner was erased, and nothing in the API can mint the grant afterwards, so
neither state is recoverable by hand. `tankovault_db::repo::permissions::ensure_super_user`
therefore runs from the api's startup (and again from `bootstrap seed-admin`) and promotes
migration `0042`'s candidate: the **earliest active account holding `users.permissions`**, which
is nobody who could not already grant themselves everything enumerable. It is a no-op on an owned
deployment, and logs a warning (`promoted its earliest active administrator`) when it is not.
Suspended candidates are skipped: the grant is single-slot, and spending it on an account that
cannot sign in would leave the deployment unowned in a way that looks fixed.

**The owner cannot be suspended or erased from the console** (400, audited as
`super_user_target`). The last-administrator guard is not enough here: it permits the action as
soon as a second administrator exists, and unlike an ordinary grant this one dies with the row it
sits on, so the administrator who erases the owner ends the deployment's ownership and is then
the reconciler's own next candidate.

The permission editor cannot hand it out: it is absent from `GET /v1/admin/permissions`, from
every preset, and `PUT /v1/admin/users/{id}/permissions` refuses (400, audited) a request that
would add one. An edit that *omits* it leaves it alone instead of revoking it: the console's
checklist omits it on every save, so any other behaviour would demote the owner on their first
edit. Removing it is therefore a deliberate `DELETE` against `user_permissions`, or the account
erasing itself: an administrator cannot erase it (below), and the next boot would reconcile the
vacancy either way.

### Account status

Suspension is *not* modelled as the absence of every permission: an account with no grants can
still read its own watchlist, which is not what suspending it means. `users.status` is an
identity-level state checked **before** authorization: a suspended account cannot sign in,
cannot refresh, and is refused at the extractor with `403 account_suspended`.

### Calling the API from a shell

Every access token is bound to a `DPoP` key (RFC 9449), and a request carries a proof signed
with that key for its own method and path: `curl -H "authorization: Bearer …"` is refused. Use
`xtask dpop`, which keeps a key and a session and signs each request:

```bash
# A P-256 key, once. Keep it like a password: whoever holds it and the session file is you.
openssl ecparam -genkey -name prime256v1 -noout \
  | openssl pkcs8 -topk8 -nocrypt -outform DER > ops-key.der

# Sign in. The password (and, for an account with a second factor, the current TOTP code) is
# read from TANKOVAULT_PASSWORD / TANKOVAULT_TOTP, or else one line each from standard input.
cargo run -p xtask -- dpop session start --origin https://tanko.example --key ops-key.der --user ops

cargo run -p xtask -- dpop curl GET /v1/me/capabilities
cargo run -p xtask -- dpop session end
```

The session lives in `<config dir>/tankovault-dpop/<origin>/session.json`, written owner-only:
it holds the refresh cookie and the key's path, so treat it as a credential. `curl` fetches a
nonce when the API asks for one and refreshes the session when its token is stale. An admin
write needs a step-up grant as well, passed with `--step-up`.

### What the session system needs from the deployment

- **`LISTEN` on the API's database connection.** Each replica follows session changes (a
  sign-out, a revoked session, a changed permission) over Postgres notifications into an
  in-memory cache, and admits most requests from it without a database read. A connection pooler
  in transaction mode does not pass `LISTEN`; point the API at Postgres directly, or at a
  session-mode pool.
- **Degraded mode is safe, not free.** Until a replica's cache has loaded, and whenever its feed
  falls silent for more than a few seconds, the replica checks every
  request against the database instead. Nothing is admitted that should not be; each request
  costs two more small queries. The feed reconnects and reloads on its own.
- **Every token is bound.** Sign-ins and refreshes must carry a proof, and sessions bound to no
  key were ended by migration 0077. The clients in this repository prove a key on every
  request; a client that does not cannot sign in.

### Rotating the access-token signing key

Access tokens are signed with one Ed25519 key (`auth.token_signing_key`) and name it by `kid`;
an instance verifies only with keys it holds. A rotation takes three deploys and signs nobody
out:

1. **Stage.** `cargo run -p xtask -- keygen` prints a new private key and its public JWK. Set the
   public JWK as `TANKOVAULT_AUTH__TOKEN_NEXT_PUBLIC_KEY` on every replica and roll them. Each
   replica now accepts tokens the new key will sign, while all of them still sign with the old
   one. Keep the new private key in your secret store; nothing reads it yet.
2. **Promote**, once every replica runs the stage configuration. Set the new private key as
   `TANKOVAULT_AUTH__TOKEN_SIGNING_KEY`, move the old key's public JWK into
   `TANKOVAULT_AUTH__TOKEN_PREVIOUS_PUBLIC_KEY` (`keygen` printed it when that key was made; the
   API publishes nothing you need to copy it from), remove `TOKEN_NEXT_PUBLIC_KEY`, and roll the
   replicas. New tokens carry the new key; tokens the old key signed keep verifying.
3. **Retire**, one access-token lifetime (`auth.session.access_ttl`) plus a minute after the last
   replica was promoted. Remove `TOKEN_PREVIOUS_PUBLIC_KEY` and roll. Nothing the old key signed
   is still unexpired.

Skipping **stage** is safe for correctness but not for users: during the roll, a replica still
on the old configuration refuses the new key's tokens, and their holders refresh. Refresh tokens
are opaque and stored as digests, so no step of a rotation touches them.

#### Rotating with cert-manager

With `auth.signing_key_path`, a key renewed in place rotates without a deploy: each replica
rereads the file, stages the renewed key (it verifies at once), promotes it after
`auth.signing_key_stage_secs`, and retires the replaced key once its tokens have expired. cert-manager
can issue and renew the key as a self-signed certificate whose only use is its private key:

```yaml
apiVersion: cert-manager.io/v1
kind: Issuer
metadata: { name: tankovault-selfsigned }
spec: { selfSigned: {} }
---
apiVersion: cert-manager.io/v1
kind: Certificate
metadata: { name: tankovault-token-key }
spec:
  secretName: tankovault-token-key
  commonName: tankovault-access-tokens
  duration: 2160h      # 90 days
  renewBefore: 720h    # renewed 30 days before it expires
  privateKey:
    algorithm: Ed25519
    encoding: PKCS8
    rotationPolicy: Always   # a new key on every renewal, not the old key re-signed
  issuerRef: { name: tankovault-selfsigned, kind: Issuer }
```

Mount the Secret and point the API at its key:

```yaml
containers:
  - name: api
    env:
      - { name: TANKOVAULT_AUTH__SIGNING_KEY_PATH, value: /var/run/tankovault/token-key/tls.key }
    volumeMounts:
      - { name: token-key, mountPath: /var/run/tankovault/token-key, readOnly: true }
volumes:
  - name: token-key
    secret: { secretName: tankovault-token-key }
```

Mount the whole Secret, not one key with `subPath`: the kubelet never updates a `subPath`
mount, so the file would never be renewed. Keep `signing_key_stage_secs` above the kubelet's
sync period, or a replica that has not reread the Secret yet refuses the tokens its peers have
started signing.

A key that leaked is not rotated but replaced: set a new signing key without listing the old
one anywhere and roll every replica. Every outstanding access token is refused and its holder
refreshes; to end the sessions too, revoke them from the console.

### Rotating the DPoP nonce key

`auth.dpop_nonce_key` derives the nonces every replica accepts. To rotate it, set the new key as
`TANKOVAULT_AUTH__DPOP_NONCE_KEY`, move the old one to `TANKOVAULT_AUTH__DPOP_NONCE_PREVIOUS_KEY`,
and roll every replica; remove the previous key once two nonce buckets (`auth.dpop.nonce_bucket`
× 2) have passed. Nobody is signed out at any point: a client holding a nonce from the old key
is at worst asked for a new one, once.

### Keyed refresh-token digests

Refresh tokens are stored as SHA-256 digests by default. Setting `auth.refresh_token_key` (at
least 32 random bytes, the same on every replica, from the secrets directory or
`TANKOVAULT_AUTH__REFRESH_TOKEN_KEY_FILE`) stores every newly issued token as an HMAC-SHA-256
digest under that key instead, so a copy of the database alone no longer lets anyone check a
guessed token against it. Tokens stored before the switch are still found by their SHA-256
digest, so nobody is signed out; each one moves to the keyed digest on its next refresh.

To rotate the key, set the new one as `TANKOVAULT_AUTH__REFRESH_TOKEN_KEY` and the old one as
`TANKOVAULT_AUTH__REFRESH_TOKEN_PREVIOUS_KEY`. A previous key replaces the SHA-256 lookup, so set
one only once `auth.session.absolute` (90 days by default) has passed since the first key was
configured, or sessions still on a SHA-256 digest end. Remove the previous key, likewise, only
after another `auth.session.absolute`. Losing the current key signs everyone out.

### Guard rails that live in code, not in the schema

Three refusals are properties of the deployment that no constraint can express, enforced in
`services/api/src/admin/users.rs`:

1. **No self-administration.** Suspension, erasure and permission edits refuse to target the
   caller: `/v1/me` is where someone acts on their own account, and an administrator who can
   quietly grant themselves a capability produces a trail nobody can rely on.
2. **The last administrator is protected.** Revoking, suspending or erasing the final *active*
   holder of `users.permissions` is refused; it would leave no way to grant anything again,
   recoverable only by editing the database by hand.
3. **Erasure demands the username back**, typed by the administrator.

All three refusals are audited, not just the successes.

---

## 4. Feature flags: the control plane

Every product capability is switchable at runtime from the console. Flags are a **different
mechanism from the toggles in §2** and the distinction matters:

|  | Toggles (§2) | Feature flags |
|---|---|---|
| Resolved | Once, at boot | Per request, from a cached snapshot |
| Changed by | Redeploy | `PUT /v1/admin/feature-flags/{key}` |
| Scope | This process | The whole deployment |

What keeps a runtime flag from becoming `if flag { }` scattered through handlers is that the
check is **declarative**. `route_features()` in `services/api/src/lib.rs` is a table, sitting
next to the route registration, mapping route-pattern prefixes to features; one middleware
(`tankovault_service::flags::enforce`) reads it. Handlers contain no flag logic. Background
loops, which have no route to declare against, check their own flag at the top of each
iteration: there the loop *is* the feature.

- **Registry:** `tankovault_domain::Feature`: 45 features in 8 groups, each with a compiled
  default and an operator-facing description of what switching it off does.
- **Storage:** `feature_flag_overrides` holds *only* deviations from the shipped defaults. An
  empty table is a fully working deployment; a feature added in code appears in the console at
  its default with no migration and no seed row.
- **Three states, not two:** a feature is on or off, and *separately* at its default or
  explicitly overridden. `PUT` records a decision (which pins it against a future change of the
  default); `DELETE` withdraws it.

```bash
cargo run -p xtask -- dpop curl PUT /v1/admin/feature-flags/notifications.email \
  --step-up "$GRANT" --data '{"enabled":false,"note":"SMTP relay is bouncing"}'
```

(See [Calling the API from a shell](#calling-the-api-from-a-shell) for the session and the
step-up grant.)

**Propagation.** The replica serving the write refreshes before responding, so the operator's
next request already behaves the new way. Other replicas converge within
`features.refresh_secs` (default 15). A refresh that cannot reach the database keeps the
previous snapshot instead of falling back to defaults: a database blip must not silently
re-enable something an operator switched off.

**Response when a feature is off:** `404` with an RFC 9457 body naming the feature, so the
answer to "why is this 404ing" is in the response, not only on the flag page.

```json
{"type":"about:blank#feature_disabled","title":"feature_disabled","status":404,
 "detail":"the \"Watchlist\" feature is switched off on this deployment",
 "feature":"tracking.watchlist"}
```

**Two features are locked and refuse to be switched off:** `admin.feature_flags` and
`admin.users`. Disabling the flag surface removes the only way to turn anything back on;
disabling user administration removes the only way to grant the permission that reaches it.
Either would brick the deployment from the operator's side. The API rejects the write *and* the
runtime ignores a stored override for them, so a hand-edited database cannot do it either.

**Seven ship off by default.** `notifications.webhook` and `notifications.discord`, because they
send data to third parties from configuration the installer has not necessarily reviewed;
`catalogue.adult_content`, whose default-on failure mode is showing adult material to an
audience nobody decided to show it to; the two *requirements*, `accounts.mfa_required` and
`accounts.required`, which narrow who may use the deployment, not what it offers: see
below; `privacy.self_export`, which assembles a whole account's record in the API's memory per
request, so a large account can exhaust the container and take the API down (background export
jobs, `privacy.async_export`, deliver the same data instead and need the `privacy` service); and
`privacy.async_erasure`, which needs the `privacy` service to finish what it freezes. Everything
else ships on: flags exist so an operator can narrow a working deployment, not so a fresh install
arrives inert.

### Making the deployment private

`accounts.required` is the one flag whose refusal is **`401`, not `404`**, because it is a
requirement placed on the caller, not a route withdrawn from the API. With it on, every
route refuses a request that carries no valid access token:

```json
{"type":"about:blank#account_required","title":"account_required","status":401,
 "detail":"this deployment requires an account; sign in to continue"}
```

Its own problem type, not the generic `unauthorized`, so a client can tell "this deployment is
private" from "your session ended": the web app reads exactly that to send a signed-out visitor
to the sign-in screen instead of showing a page of failed panels.

What stays open is the surface a visitor needs in order to *get* an account: everything under
`/v1/auth` (sign-in, registration, password reset, email confirmation, both legs of a passkey or
second-factor sign-in) and `/v1/legal` (registering is the act of accepting the Terms). Nothing
else is open, including the public catalogue and `/v1/features`. The refusals are counted by
`http_account_required_total`, which stays at zero on a public deployment.

Turning it on does not create accounts. Pair it with `accounts.registration` **off** for a
closed instance whose accounts an administrator creates, or leave registration on for one that
is merely sign-in-walled.

---

## 5. GDPR data-subject endpoints

### Self-service

| Endpoint | Right | Feature | Notes |
|---|---|---|---|
| `GET /v1/me/export` | Art. 20, portability | `privacy.self_export` (ships off) | One JSON document, read one data area at a time inside a single read-only `REPEATABLE READ` transaction, so the export is a consistent snapshot. Served as an attachment. |
| `POST/GET /v1/me/privacy/exports`, `GET/DELETE …/{id}` | Art. 15/20 | `privacy.async_export` | Starts and follows a background export job run by the `privacy` service. One active job per account (`409` otherwise); another account's job id answers `404`. A finished job lists its volumes; `DELETE` cancels a running one or deletes a finished one's volumes at once (step-up). |
| `POST …/exports/{id}/volumes/{n}/ticket` | Art. 15/20 | `privacy.async_export` | Step-up. Mints a single-use, 60-second ticket for one volume. Only its digest is stored. |
| `GET /v1/privacy/downloads/{ticket}` | Art. 15/20 | `privacy.async_export` | No bearer token: the ticket is the credential. Streams the decrypted ZIP. Unknown, spent and expired tickets all answer `404`. |
| `DELETE /v1/me` | Art. 17, erasure | `privacy.self_erasure` | Requires the caller's own username echoed back in `{"confirm_username": "..."}`. Closes the caller's own open requests first, so the compliance record shows the erasure was carried out. With `privacy.async_erasure` on, answers `202` with an erasure job instead; see [Erasure as a job](#erasure-as-a-job). |

All of them act only on the authenticated principal; there is no operator override on these
paths. The export, the erasure and starting an export job draw from the `expensive` rate-limit
class; polling a job does not.

### The request queue

The self-service endpoints answer the two rights people actually exercise. They cannot satisfy
the rest of Chapter III, so a tracked queue sits alongside them (`gdpr_requests`, feature
`privacy.requests`):

- **Art. 16/18/21**: rectification, restriction and objection have no self-service shape.
  They are decisions someone has to make.
- **Art. 12(3)**: a one-month deadline needs a tracked object with a due date. An HTTP call
  that either happened or did not cannot be overdue.
- **Art. 5(2)**: the controller must be able to *demonstrate* it responded.
- When `privacy.self_erasure` is off, the right is not removed: it becomes mediated through
  this queue.

| Endpoint | Permission | Purpose |
|---|---|---|
| `POST/GET /v1/me/privacy/requests`, `DELETE …/{id}` | *(own account)* | File, list, withdraw |
| `GET /v1/admin/privacy/requests` | `privacy.read` | The queue, most-urgent-first, overdue flagged |
| `POST …/{id}/claim` | `privacy.write` | Take ownership; a second claim `409`s, not silently stealing it |
| `POST …/{id}/resolve` | `privacy.write` | Complete or reject. A rejection **must** state reasons (Art. 12(4)) |
| `POST …/{id}/extend` | `privacy.write` | Art. 12(3) extension; only ever moves the deadline later |
| `GET …/{id}/export` | `privacy.export` | Disclose the subject's record to fulfil an access request |
| `POST …/{id}/export-job` | `privacy.export` | Start a background export job for the subject (feature `privacy.async_export`). The operator receives the job, never the data: it is delivered to the subject's own account. The queue shows when it was delivered and first downloaded; resolving the request stays manual |
| `POST …/{id}/fulfil-erasure` | `privacy.write` **+** `users.delete` | Carry out an erasure and complete the request in one call; with `privacy.async_erasure` on, freeze the account and queue the job (`202`), whose finalise completes the request |
| `GET /v1/admin/privacy/jobs`, `GET …/jobs/{id}` | `privacy.read` | Erasure jobs (feature `privacy.async_erasure`): status, overdue against the request's deadline, and each step by level |
| `POST /v1/admin/privacy/jobs/{id}/retry` | `privacy.write` **+** `users.delete` | Run a failed erasure again from the steps that did not finish |

Recording an outcome and performing it are **separate endpoints with separate permissions**, so
the trail distinguishes *we said we did it* from *we did it*. `privacy.export` is split out from
`privacy.write` because it is the one action that discloses another person's entire record.

**No subject snapshot.** The queue stores no copy of the subject's email or username;
`user_id` is `ON DELETE SET NULL`. While a request is open its subject exists and is reachable
by join, and the moment an erasure completes the row degrades by itself into "an erasure
request was filed on D1 and completed on D2 by operator O": an accountability record that is
no longer personal data. Copying the email in for the operator's convenience would have
re-created, in the compliance log, the identifier the erasure destroyed.

**Background exports at rest.** The `privacy` service writes parts in the clear while a job runs,
seals them into AES-256-GCM encrypted ZIP volumes, and deletes the parts. Each volume has its own
key, wrapped under the key ring's current key (`privacy.keys`); deleting a volume erases the wrapped key first, so the file is
unreadable from that moment. The sweeper deletes volumes that have expired or used up their
downloads, and any blob no row refers to. `api` decrypts as it streams, so **`api` and `privacy`
must share one filesystem** (compose mounts the `privacy-blobs` volume read-only into `api`) until
an object-store backend exists. Erasing an account cancels its running exports and erases the keys
of its finished ones.

**Download tickets in logs.** The ticket is in the request path. `api` and `frontend` redact it
before any log, span or error report; a reverse proxy in front of them does not. Exclude
`/v1/privacy/downloads/` from its access log, or rely on the ticket being spent by then. A proxy
must also not buffer these responses to disk.

**Export redaction** is by explicit column exclusion, spelled out in the SQL next to the
table it applies to: `users.password_hash`, `refresh_tokens.token_hash`, and
`external_accounts.access_token`/`.refresh_token`. The *fact* of a linked account and its
metadata are the user's data and are exported; the bearer credentials are not, because an
export is a commonly-emailed artefact and those grant access to an entirely different
service.

**Erasure and the audit trail.** Every user-owned table declares `ON DELETE CASCADE`, so one
statement removes the profile, sessions, watchlist, progress, notifications, linked accounts
and sync state. `audit_log.actor_id` is `ON DELETE SET NULL` instead: deliberately. Records
of *what privileged actions occurred* survive in pseudonymised form while the identity
linking them to a person is destroyed. Retaining an unlinkable record of an administrative
action rests on legitimate interest (Art. 6(1)(f)), and once the actor reference is gone the
record is no longer personal data.

### Erasure as a job

With `privacy.async_erasure` on, the three erasure paths (`DELETE /v1/me`,
`DELETE /v1/admin/users/{id}`, `POST …/fulfil-erasure`) run their usual checks, then **freeze** the
account in one transaction: the guards are checked again, the account becomes `erasing` (refused
everywhere with `account_erasing`), every session and step-up is revoked, and an erasure job is
queued for the `privacy` service. The subject's Redis keys and download tickets are deleted right
after. The job then:

1. cancels the subject's exports and deletes their files;
2. erases each section in small batches, a level at a time (sync records before the linked
   account, the profile last);
3. removes data outside Postgres: linked-account tokens, Redis keys, export files;
4. verifies that the sections no cascade reaches hold nothing of the subject;
5. **finalises** in one transaction: the guards once more, the linked request resolved
   ("erasure carried out") and every other open request closed, the ledger row, the job's own
   reference to the subject cleared, the job marked succeeded, and the account deleted. All of it
   commits or none of it does.

A failed job leaves the account frozen, never active again: fix the cause (its steps name the
error) and retry it from the console or with `POST /v1/admin/privacy/jobs/{id}/retry`. An
erasure cannot be cancelled once frozen. Failures are audited as `privacy.erasure.failed`.

**Linked accounts.** AniList documents no endpoint that revokes an access token (tokens are valid
for a year and there are no refresh tokens), so the erasure deletes the stored token but cannot
end it at AniList. The subject is told to revoke the app in their AniList account settings.

**`audit_log.target`.** The erasure nulls `actor_id` and leaves `target` as it is, including a
target that is the subject's id. That id resolves to nothing once the account row is gone, and the
console's audit filter matches on `target`, which is how an operator follows an erasure's own
trail (`user.delete`, `privacy.erasure.started` to `privacy.erasure.finalized`). The subject's
export never shows a target that does not name the subject.

### Restriction and objection (Art. 18 and 21)

Completing a `restriction` or `objection` request in the console asks which processing it stops;
the resolution and the restrictions commit in one transaction. The purposes, and where each is
enforced, are `tankovault_domain::ProcessingPurpose`:

| Purpose | Stops | Enforced in |
|---|---|---|
| `recsys.profiling` | affinity, taste profile and shelf built from the reader's list; counting them in the popularity prior | API `GET /v1/me/recommendations` (served the popularity shelf instead), control-plane prior build |
| `notify.in_app` | new-chapter rows in the inbox (and so their live push) | notifier fan-out |
| `notify.push` | the live push of new-chapter rows; the row is kept | notifier fan-out |
| `notify.email` | notification email; no such channel exists yet, the restriction is recorded for one | — |
| `sync.anilist.push` | writing progress and status to AniList | sync reconciliation, targeted push |
| `sync.anilist.pull` | reading the AniList list into the watchlist, and keeping a copy of it | sync reconciliation |

A **restriction** keeps the data and stops using it; lifting it resumes where processing stopped.
An **objection** to `recsys.profiling` also deletes the derived recommendation data, which is
regenerated if the objection is ever lifted; the reader's feedback is kept. Account and security
mail, the audit trail and the erasure ledger are not restrictable here: they rest on the contract
or a legal obligation, and such a request is answered by an operator.

**Lifting** (`POST /v1/admin/privacy/restrictions/{id}/lift`) takes a reason, writes the subject a
`privacy_restriction_lift` notification with it, and schedules the lift
`privacy.restriction_lift_notice_days` later. The restriction stays in force until then; the
`privacy` service's reconcile pass applies it at the announced time. This is how Art. 18(3)'s
"informed before the restriction is lifted" is met: the notice is durable and precedes the change
by the notice period, not by the same transaction.

The record is the engine's `tabula.processing_restrictions`. The notifier and the sync service
keep a copy refreshed every 5 s from its change feed and fail closed once it is 60 s old: the
notifier holds the event until the copy is fresh again, without spending its four deliveries, and
the sync sweep skips the tick and logs `restrictions:`. A long
transaction anywhere on the cluster holds new changes back from the feed, so a restriction
recorded during one can leave both services refusing until it ends. The recommendation build
reads the restricted set once per pass. Until the [cut-over](#cutting-over-to-tabula-one-way)
import has run, all of them also count the rows in `privacy_restriction_carryover` as in force.

### Cutting over to tabula (one-way)

The release that moves the privacy engine to tabula 1.0 keeps nothing of the old engine:
migration `0085_tabula_cut` drops schema `dsr` and `privacy_erasure_ledger`, and the new engine
starts with schema `tabula`, new keys and an empty blob layout. There is no way back short of
restoring the database and the blob store from before step 1. Plan a maintenance window.

1. **Let outstanding erasures finish**, then **stop everything that processes subjects:**
   `privacy`, `notifier`, `sync`, `control-plane` and `api`. `0085` refuses to run while an
   account is `erasing`: dropping its job would leave it frozen with nothing to finish it. Find
   them with `SELECT count(*) FROM users WHERE status = 'erasing'`; a failed one needs
   a retry first (`POST /v1/admin/privacy/jobs/{id}/retry`). Exports in flight are abandoned; their subjects request a new one.
2. **Set the new configuration** ([`CONFIGURATION.md`](CONFIGURATION.md), section `privacy`, and
   §8 "Removed keys"): a key ring (`TANKOVAULT_PRIVACY__KEYS__DIR` pointing at a mounted Secret
   directory), a new `TANKOVAULT_PRIVACY__LEDGER_KEY`, `TANKOVAULT_PRIVACY__TICKET_KEY` on both
   `api` and `privacy`, and `TANKOVAULT_PRIVACY__HOST__BACKUP_RETENTION_DAYS`.
3. **Delete the old blobs:** the top-level `jobs/` and `ledger/` prefixes of the volume or bucket.
   The new engine writes under two-hex-digit prefixes (`3f/jobs/…`, `aa/ledger/…`), so nothing
   new is caught by this.
4. **Deploy and migrate:** start `migrate` (bootstrap), which applies tabula's migrations and
   `0085`. Before it drops `dsr`, `0085` copies every restriction still in force into
   `privacy_restriction_carryover`.
5. **Start the services.** Every processing site treats a row of `privacy_restriction_carryover`
   as a restriction in force, exactly as if tabula held it, so no restricted subject is processed
   while the rows wait for step 6.
6. **Import the restrictions** into tabula:

   ```bash
   cargo run -p xtask -- privacy import-restrictions
   ```

   Each row moves in its own transaction: recorded in tabula, its lift scheduled if one was
   announced, and deleted from the holding table. A run that fails part-way leaves the rest in
   force where they are; run it again. It prints counts only. Until it has run, a restriction
   carried over cannot be lifted in the console, and the table stays non-empty; check with
   `SELECT count(*) FROM privacy_restriction_carryover`, which must be 0.
7. **Quarantine the backups taken before step 4.** The old ledger is gone, so `reapply-erasures`
   cannot erase again the accounts such a backup would bring back. Delete them, or keep them
   where restoring one needs a deliberate decision.

### The erasure ledger, and restoring a backup

A restored backup brings back every account erased after it was taken. To erase them again, every
finalised erasure is recorded twice, under a keyed digest of the tenant and account id
(`privacy.ledger_key`), never the id:

- in `tabula.erasure_ledger`, in the transaction that finalizes the erasure; and
- as its own object in the `privacy` service's blob store, `ledger/default/<yyyy-mm>/<digest>.json`
  as the engine names it, stored as `aa/ledger/default/…` with `privacy.blob.fanout` on,
  **which is not in the database backup**. tabula's ledger keeper copies any entry missing from
  the blob store on every pass, so a failed write heals by itself.

Entries are kept `privacy.host.ledger_retention_days`, which must be at least
`privacy.host.backup_retention_days`. Back the blob store's `aa/ledger/` prefix up on its own schedule,
never restored together with an older database. On S3, protect it in the bucket instead (below).

**After restoring a database backup**, before switching traffic back on:

1. Restore the database dump as in [§9](#9-schema-migrations), and start the `privacy` service
   (with its blob store as it is now, not as it was at the backup).
2. Run, with `DATABASE_URL` pointing at the restored database and the service's ledger key:

   ```bash
   TANKOVAULT_PRIVACY__LEDGER_KEY=… cargo run -p xtask -- privacy reapply-erasures --blob-root /var/lib/tankovault/privacy
   ```

   With the S3 backend, set the service's `TANKOVAULT_PRIVACY__BLOB__*` variables instead of
   `--blob-root`; the command reads `privacy.blob` exactly as the service does.

   It freezes every account the ledger names and queues a normal erasure job for each, printing
   what it queued. It is safe to run twice: an account already frozen is skipped.
3. Wait for the jobs in the console's erasure list to complete; a refused one (the super user, the
   last administrator) is printed and needs a decision before running the command again.

### The privacy service's database role

The `privacy` service connects as `tankovault_privacy`, not the owner role. It holds only what
`tankovault_grant_privacy_role()` grants (redefined in migration `0085`): everything in schema `tabula`, `SELECT`
on the tables the export sections read, `DELETE` on those the erasure deletes, `UPDATE` where it
pseudonymises or closes a record, and `INSERT` on `notifications` and `audit_log`. `services/privacy/tests/role.rs` derives the expected set from the section registry
and fails on a missing or a surplus grant, and runs an export and an erasure as the role.

- **Fresh volume:** `deploy/postgres/initdb/10-privacy-role.sh` creates the role from
  `TANKOVAULT_PRIVACY_DB_PASSWORD`; `migrate` grants it.
- **Existing volume** (the init script only runs on an empty data directory): set the password in
  `deploy/local.env`, then before starting the new `privacy` image run

  ```bash
  docker compose -f deploy/docker-compose.yml exec postgres sh /docker-entrypoint-initdb.d/10-privacy-role.sh
  ```

  It creates the role, sets its password and grants it; running it again only resets the password.
- **Own Postgres:** create a login role named `tankovault_privacy`, then run `migrate` (or
  `SELECT tankovault_grant_privacy_role();` as the owner). Every `migrate` re-applies the grants,
  so a table a later release adds to a section is reachable after the next migration.

The API still connects as the owner role.

### Moving export storage to S3

`privacy.blob.backend = "filesystem"` needs `privacy` and `api` to share the `privacy-blobs`
volume, so both run on one host. `s3` puts parts, sealed volumes and the erasure ledger in a
bucket, and the two can run anywhere. `deploy/docker-compose.s3.yml` is the local form, with a
RustFS beside the stack; it is for development and tests, not a production object store.

The bucket:

- must exist before either service starts; neither creates it;
- needs an `AbortIncompleteMultipartUpload` lifecycle rule (one day). Uploads are aborted when a
  write fails or is cancelled, but an abort that itself fails leaves parts holding subject data;
- should protect `aa/ledger/`: it is what erases accounts again after a restore, and a deletion
  there is silent. **Prefer object lock in governance mode, or versioning, on a bucket holding
  only the ledger.** On a shared bucket, versioning keeps every deleted export volume and part
  as a noncurrent version, which outlives the erasure that deleted it; add a
  `NoncurrentVersionExpiration` rule of a day or less on every prefix but `aa/ledger/`, or keep the
  ledger in a bucket of its own (a second deployment-wide prefix is not enough: a lifecycle rule
  is the only scope versioning has).

  Neither keeps an entry *visible*: `reapply-erasures` reads current objects only, and a delete
  on a versioned or locked bucket still adds a delete marker that hides the entry from it. So
  either deny deletes on `aa/ledger/` (a bucket policy allowing `DeleteObject` there only to the
  privacy service's own key, which deletes only entries past retention, and no current-version
  expiration rule on `aa/ledger/`, since a lifecycle expiry adds the same marker and no bucket policy
  stops it), or, before running
  `reapply-erasures` after a restore, check `aa/ledger/` for delete markers newer than the backup and
  remove them to bring those entries back. Which of the two is the operator's choice.

Switching, on a running deployment:

1. Stop `privacy`. Finished exports in the volume are not moved: subjects with one open lose the
   download and must export again; the volume's contents are deleted with it in step 5.
2. Copy the ledger into the bucket, keeping the key layout, for example
   `aws s3 cp --recursive /var/lib/tankovault/privacy/aa/ledger s3://<bucket>/<prefix>/aa/ledger`.
3. Set `TANKOVAULT_PRIVACY__BLOB__*` on **both** `privacy` and `api`, and remove the volume
   mount from both.
4. Start `privacy`, then `api`. Check the `privacy` log for no `tabula erasure ledger pass
   failed`.
5. Once the ledger in the bucket is verified (`reapply-erasures` against a scratch database prints
   the entry count), delete the old volume: it still holds parts and volumes, which are personal
   data.

**Residual data outside the deployment.** Erasure does not reach third-party log and telemetry
systems: Sentry events (see [`telemetry.sentry`](#telemetrysentry) for what reaches it) and logs or
traces shipped to a collector can carry request paths and account ids. They age out under those
systems' own retention, which the operator sets there and should keep no longer than the audit
retention.

**Retention** (Art. 5(1)(e), storage limitation) is the `audit.retention_days` sweep. It
deletes in bounded batches so a first sweep over a long-neglected table cannot hold locks
long enough to stall the writers appending to it, and it is idempotent, so replicas need no
leader election: concurrent sweeps simply share the work.

---

## 6. Shutdown

`install_shutdown()` listens for `SIGINT` and (on Unix) `SIGTERM` (what a container runtime
sends first) and cancels one `CancellationToken` shared by the HTTP server and every
background loop. A second signal reaches the default handler and terminates immediately,
which is the conventional escape hatch when a drain hangs.

Loops stop *between* units of work, not mid-write. This matters concretely: the
notifier acks a message only after fan-out, so being killed between the two would drop a
notification; a worker task severed mid-scan stays claimed until its visibility timeout
expires, stalling the run.

Use `shutdown::every(interval, token, name, task)` for any new periodic loop
instead of hand-rolling `tokio::time::interval`: it skips its first tick, so a rolling restart does not
stampede every replica's sweep at once.

---

## 6b. Stopping a scan, and finding out why one is slow

**Reading a run that is not moving.** The console's live panel names, per run, the *stage* its
oldest held task is in (`fetching chapters`, `writing to the catalogue`, …), what that stage is
working against, and how long it has been in it. The case worth knowing is the one that has no
stage: a run in `running` with **nothing claimed** is not working, it is waiting for a worker
slot, and the panel says so with how long it has waited. A worker runs one task per provider, so
a provider's second run legitimately queues behind its first: through `scan_runs.state` alone
that is indistinguishable from a run that has hung.

**"Why so long?"** on a run card opens its breakdown: where the time went by stage, the tasks that
cost the most, and one sentence naming the cause. The reading that comes first is the one that is
easy to misdiagnose: a run whose time went on *waiting for permission to send* is being crawled
exactly as politely as that provider is configured for, and no change to the code will speed it
up. Raise `politeness.rps` or lower `crawl_delay_ms` for that provider, or accept the duration.
The same figures are in Prometheus; see "Why a scan is slow" in
[`OBSERVABILITY.md`](./OBSERVABILITY.md).

**Stopping runs.** `POST /v1/admin/scans/{run_id}/cancel` stops one run; `POST
/v1/admin/scans/cancel` drains everything queued or running, optionally narrowed by `provider`
and `mode` (the console's "Stop queue" button narrows by whatever provider filter the panel has).
Both need `scans.run` and a confirmed identity, and both are audited.

Two things to expect. Cancelling **cannot unpublish the broker's queued messages**, so it takes
effect at the next task boundary: a task already in flight runs to its end, and a worker handed a
message afterwards finds the claim refused and drops it. And the abandoned tasks are recorded as
`skipped` without counting as done: a cancelled run keeps the progress it had
instead of rendering as a completed one.

Cancellation stays reachable when `scanning.manual` is off. That is deliberate: switching
triggering off is usually a response to a queue that is already the problem, and taking the stop
button away at that moment would be the worst possible time to lose it.

---

## 7. Scan-queue priority and fairness

Scan tasks are dispatched on a NATS work-queue stream, one subject per provider **and scan
mode** (`scan.tasks.<slug>.<mode>`). Workers bind one durable consumer per subject (a
*lane*, `tankovault-workers-<mode>-<slug>`) and pick between lanes on two rules:

1. **Fast scans before full scans.** Every fast lane is offered a turn before any full lane
   is looked at, except that after eight consecutive fast tasks the full tier is offered first
   once, so a busy fast tier cannot starve full scans.
2. **Round-robin between providers**, within a mode, taking a single task from a lane before
   moving to the next.

The reason for both is head-of-line blocking. A full catalogue scan fans out into one
`series` task per catalogue entry (six figures for a large provider) and publishes them
back to back. A single consumer on a wildcard serves the stream in publish order, so
everything else waits for that entire backlog to drain: hours or days in which neither
another provider's scan nor a fast scan that would surface a new chapter runs at all. The
two rules make the same backlog cost another provider *one task* of delay, and cost a fast
scan nothing beyond the task currently in flight.

Priority is **near**-strict, and the qualifier is load-bearing. Strict priority would be safe
only if the fast tier were bounded by construction, and it is not: a fast run fans out a
`series` task per feed entry (which is what makes its progress readable in the console instead
of `0/1` for the whole run). A
provider with a large latest feed would hold a non-empty fast lane for the entire run, and under
strict priority *every other provider's* full scan would wait behind it. So the queue carries a
debt counter: after `FULL_TIER_EVERY` (8) consecutive fast tasks, the full tier is offered a turn
first. One turn in nine: the fast tier still wins nearly every time, which is the point of
having tiers, but "nearly always" is a bound and "always" was not. `tier_order` in
`services/worker/src/queue.rs` is where the policy lives.

**What to watch.** `scan_tasks_served_total{provider,scan}` counts tasks handed out per lane.
Over a window in which several providers have work, the per-provider counters should climb
together; one provider climbing alone means either the others' lanes are empty or their lanes
failed to open (`could not open provider task lane` in the worker log). A `scan="fast"`
counter that stays flat while fast runs are being planned points at the lane, not the
scheduler.

Both of those diagnostics exist as alerts: `TankoVaultFastScanLanesStarved` and
`TankoVaultScanLaneUnfair` in [`OBSERVABILITY.md`](./OBSERVABILITY.md). One caveat that matters
when reading the counter either way: it counts tasks **handed out**, and a JetStream redelivery
increments it again (`MAX_TASK_DELIVERIES` is 3), so a lane that is failing and retrying looks
busy, not broken. Nothing currently distinguishes the two.

**Adding a provider.** Its lanes open on the next refresh (`worker.provider_refresh_secs`,
default 60), not instantly. Until then its tasks sit queued, which is why a freshly created
provider can take up to a minute to start scanning. Provider slugs are restricted to
letters, digits, `-` and `_` because the slug *is* a subject token and part of the consumer
name; the create endpoint rejects anything else with `400`.

**Removing a provider.** Lanes are never dropped while a worker runs, and per-provider
consumers are not deleted with the provider row. That is deliberate: tasks already queued
under the old slug can only be reached by a consumer with that exact filter, so the lane
stays until it has drained them. An idle lane costs one round trip per poll cycle.

**Upgrading from the single-consumer queue.** Two things happen on the first worker start, both
automatic:

- The legacy `tankovault-workers` wildcard consumer is deleted. A work-queue stream refuses
  two consumers whose filters overlap, and `scan.tasks.*` overlaps the untiered subject every full-scan
  lane binds, so those lanes cannot be created beside it. No work is lost: work-queue retention drops a message when it
  is *acked*, not when a consumer is deleted.
- The tasks stream's subject binding widens from `scan.tasks.*` to `scan.tasks.>`, so the
  two-token tiered subjects are captured. This uses `create_or_update_stream`:
  `get_or_create_stream` returns an existing stream untouched, which would silently leave
  every tiered task published to a subject no stream holds.

Tasks published before the upgrade sit on the untiered `scan.tasks.<slug>` subject; each
full-scan lane binds that subject alongside its own, so they are executed as backfill,
not stranded. During a rolling deploy, an old replica that has not yet restarted loses its
consumer and stops consuming; it recovers when it is replaced.

---

## 7b. When the queue and the database disagree

JetStream is the truth for **dispatch**; `scan_tasks` is the truth for **progress**. Nothing
transactional spans the two (a task row is committed and then its message is published), so
they can come apart with no failure visible on either side:

- a publish that never landed, or landed on a stream that was later purged or recreated;
- a worker that acked a message and then died before settling the row;
- any period in which the pool stopped consuming, leaving messages to exhaust their deliveries.

The symptom is always the same and always looks like a hung scan: the run reads `RUNNING` with
an unmoving counter and nothing claimed, the console says *"waiting for a worker"*, and (until
`scheduler.run_stale_after_secs` (default an hour)) the planner refuses to start another run for
that provider and mode. Nothing retries it, because from the database's side there is no failure
to see.

**The reconciler repairs this automatically**, on the scheduler leader, every
`scheduler.reconcile_interval_secs` (default 300; `0` disables). One pass does three things:

1. For each provider lane with open tasks older than five minutes, it asks the broker how many
   messages that lane's consumer actually holds (pending and claimed-and-unacked) and
   republishes the difference, oldest first and at most 500 per lane per pass; a larger deficit
   is worked off over the following passes. Republishing a task whose message did still exist is harmless: the second
   delivery finds the task claimed or settled and is declined without touching the run counters.
2. It finalises runs whose tasks have all settled but whose terminal progress event was lost,
   and emits that event so the console and the aggregator see the same ending.
3. It fails runs that were opened but never planned a task at all, so they stop suppressing the
   provider.

Two properties are deliberate and worth knowing before changing the interval. The comparison is
**evidence-based, not timed**: only the deficit against a real broker count is republished,
because age alone would re-dispatch the tens of thousands of tasks a catalogue scan legitimately
leaves queued behind one provider's slot. And a lane with **no consumer at all** is skipped,
not treated as empty, so a deployment whose workers have never started is not read as a
deployment that has lost every message.

**What to watch.** `scan_dispatch_repairs_total{provider,scan}` counts republished tasks. A
healthy deployment repairs nothing, so any sustained rate is dispatch losing work: the cause,
not the symptom the console shows. The pass logs at `WARN` whenever it changes anything, naming
the lane, its open-task count and the broker's backlog.

The reconciler is **not** gated on the `scanning.scheduler` feature flag. That flag stops new
scans being planned; it is what an operator reaches for during an incident, which is exactly when
the runs already in flight most need to be able to finish. A repair creates no new work.

### A provider that keeps failing is asked less often

The sweep is otherwise unconditional (every active provider, every tick), which is right while
providers work and wrong the moment one stops, because nothing else in the pipeline slows down. A
platform whose nine installs went down together was still being asked for its feed 288 times a
day each, at origins answering an infrastructure error page to every request. Those requests
cannot succeed; they bury the rest of the failure feed under one repeated row; and where the host
is *refusing*, not broken, they are the reason it keeps refusing.

So the sweep now consults the provider's own recent history first, per scan mode:

- **Two** consecutive failed runs are tolerated at the normal cadence. One failure is noise, and
  backing off on it would slow the scanner exactly when it needs to find out whether the failure
  repeats.
- Past that, each further consecutive failure doubles the wait, starting from that mode's sweep
  interval and stopping at `scheduler.failure_backoff_max_secs` (default six hours; `0` disables
  the policy entirely). At the defaults a provider that is simply down settles at four attempts a
  day, not 288.
- The wait is measured **from the last failure**, so serving it out is what releases the
  provider. One successful run ends the streak outright.

The streak is derived from `scan_runs`: the runs are the record, and a second copy of it would
be one more thing to keep true. Runs still in flight do not count, or a queued run would clear
the backoff on every sweep.

**"Scan now" is never held back.** An operator asking for a run is asking the question the
backoff exists to stop *us* asking, and they want the current answer; the manual path plans
unconditionally, and its success ends the streak like any other.

**What to watch.** `scan_runs_planned_total{provider,scan,result="cooling_down"}` counts the
skips. A provider producing a steady stream of them is not being scanned at all, and the reason
is its own failure streak: the triage feed says what the failures were. The skip itself logs at
`DEBUG`, deliberately: once a provider is down it happens every tick, and the failure is already
recorded elsewhere.

---

## 8. Legal documents

Terms of Service, Data Policy, Imprint and anything else this deployment is obliged to publish
are **operator content**, configured under `[legal]` (docs/CONFIGURATION.md §4) and served
unauthenticated at `GET /v1/legal` and `GET /v1/legal/{slug}`. The SPA's footer builds its Legal
column from that index, so configuring a document publishes its link and removing one retracts
it: there is no second place to edit.

### Where the files live

Anywhere the API can read them, mounted read-only and named one per locale with a `_FILE`
variable (`TANKOVAULT_LEGAL__DOCUMENTS__TERMS__BODY__EN_FILE=/etc/tankovault/legal/terms.en.md`).
The reference stack mounts `deploy/legal/` at `/etc/tankovault/legal`. Those checked-in files are
**samples that say so in their first line**: they are not legal advice and not fit for a
deployment. Replace them before anyone else uses the instance.

A deployment still on the earlier shape (`TANKOVAULT_LEGAL__DIR` and `…__SOURCES__<LOCALE>`) is
refused at boot, naming the key: replace each `SOURCES__<LOCALE>=<path>` with
`BODY__<LOCALE>_FILE=<absolute path>` and delete `DIR`.

### Editing does not need a restart

A document's text is configuration, so the API watches its file like any other configuration
file. An edit re-reads the configuration and rebuilds the API's runtime (docs/CONFIGURATION.md
§7.3); in-flight requests drain first. Readers see the new text once their five-minute
`Cache-Control` window passes, and a client that revalidates with its `ETag` gets a `304` until
then. Changing the `[legal]` section itself (which documents exist, their slugs, locales or
`updated` line) reloads the same way.

### Failure modes

| What happened | What readers see |
|---|---|
| A document has neither `body` nor `url`, or both | The API **refuses the configuration**, naming every bad key at once. At boot it does not start; on a reload the previous runtime keeps serving. Better than a footer link that permanently 404s. |
| A named file is missing, unreadable, blank or over 1 MiB | The same refusal, naming the variable. The cap exists so a `_FILE` pointed at a log file cannot become a response body. |
| An external `url` uses plain `http` | Served, with one warning line at every (re)load. |
| No `[legal]` section at all | An empty index; the footer publishes no Legal column, and the register form omits its "you accept …" line instead of linking nowhere. |

---

## 9. Schema migrations

### How they are applied

Migration is a **discrete deploy step, not something a service does at startup.** No
`main.rs` calls `migrate()`; the reference stack runs a one-shot `bootstrap migrate` container
with `restart: "no"`, and every service gates on it with
`condition: service_completed_successfully`. In a cluster that step is the same image as a
`Job` or `initContainer`: `deploy/README.md` §Installing into a cluster. `xtask migrate` is
the same code path from a checkout, for a developer's own database.

Keep it that way. A startup migration in a service with `replicas: 2` is a race, and the
usual "helpful" refactor is to add one. (`sqlx::migrate::Migrator::run` does take a Postgres
advisory lock, so concurrent invocations serialise safely, but serialising a race is not the
same as not having one: every replica then blocks on the winner's DDL before it can bind.)

```bash
docker compose -f deploy/docker-compose.yml run --rm migrate
```

### Rollback: there isn't one, below 0021

Migrations `0001`–`0020` are sqlx **simple** (up-only) migrations. There is no `.down.sql` for
any of them and none is coming: `0018` dropped `users.role` and the `user_role` type outright,
so the pre-0018 schema cannot be reconstructed by DDL at all, and a down script for a schema
nobody can reach is busywork that would still not be a rollback path.

**From `0021` onward every migration ships as a reversible `.up.sql` / `.down.sql` pair.**
`0021_username_not_an_email` is the pattern: `sqlx migrate add -r <name>` generates both, and
the down script must be genuinely safe to run: if reversing it would destroy data, the change
belongs in an expand/contract sequence (below), not behind a down script that lies.

```bash
sqlx migrate revert --source migrations   # reverts exactly one migration
```

Because the floor is 0020, **the rollback procedure for anything at or below it is a
point-in-time restore.** Before any deploy that carries a new `migrations/*.sql`:

1. `pg_dump -Fc` the database, and **verify the dump restores into a scratch instance.** An
   unverified backup is not a backup.
2. Record the high-water mark: `SELECT max(version) FROM _sqlx_migrations;`
3. Deploy.
4. On failure, restore the dump. **Do not hand-edit `_sqlx_migrations`**: the ledger stores a
   checksum per migration, and a row removed by hand makes sqlx re-run DDL against a schema
   that already has it.

### Writing a new migration

Four conventions, each with a reason:

**1. Destructive changes go through expand/contract, across two releases.** Release *N* stops
writing the column and ships. Release *N+1* drops it. A single-release drop is a one-way door:
if the deploy fails after the DDL, the previous application version cannot start, and per the
above there is nothing to roll back to. `0018` and `0019` are exactly this shape and are the
reason the rule is written down.

**2. Everything is `IF NOT EXISTS`.** `CREATE TABLE IF NOT EXISTS`, `CREATE INDEX IF NOT
EXISTS`, and (because Postgres has no `ADD CONSTRAINT IF NOT EXISTS` and no `CREATE TYPE IF
NOT EXISTS`) a `DO $$ ... $$` guard for those two. sqlx's ledger means a migration never runs
twice on its own, so this only matters for a manual replay or a damaged ledger; it costs one
line and turns a confusing failure into a no-op.

**3. `CONCURRENTLY` is not available in this migrator, at all.** This is not a style
preference. sqlx's `-- no-transaction` directive suppresses the *explicit* transaction, but
sqlx sends the whole file as one simple-query string and Postgres wraps any multi-statement
simple query in an **implicit** transaction, so `CREATE INDEX CONCURRENTLY` still fails with
*"cannot run inside a transaction block"*. The only workaround is one statement per migration
file. The full reasoning, and the decision not to do that, is recorded at the top of
[`migrations/0020_performance_indexes.sql`](../migrations/0020_performance_indexes.sql).

The consequence an operator has to act on: **a plain `CREATE INDEX` holds an `ACCESS
EXCLUSIVE` lock for the whole build.** That is milliseconds on a small table and a write
outage of unbounded length on a large one. `0017` added an index to an already-populated
`audit_log` this way, which is a write outage on every privileged action for the duration.

So, when a migration indexes a table that is already large, **run the concurrent build by hand
before deploying**; every statement is `IF NOT EXISTS`, so the migration then finds the index
present and does nothing:

```sql
CREATE INDEX CONCURRENTLY IF NOT EXISTS <name> ON <table> (<cols>);
```

An interrupted `CONCURRENTLY` build leaves an `INVALID` index the planner ignores:

```sql
SELECT indexrelid::regclass FROM pg_index WHERE NOT indisvalid;
REINDEX INDEX CONCURRENTLY <name>;
```

**4. Say why in the file.** Every migration in this tree carries a header explaining what the
change is for and what breaks without it. That is what makes a schema reviewable years later,
and it is the single most useful thing in `migrations/`.
