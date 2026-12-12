<!--
Generated from .github/templates/README.md.hbs. Edit that file, not this one. The `readme` job in
.github/workflows/auto-fix.yaml renders it on every pull request and commits the result back to
the branch. The `readme` job in .github/workflows/ci.yml renders it with `check: 'true'` and fails
on a stale file, which covers a push to `main` and a pull request from a fork.

The payload comes from TimSchoenle/actions' `readme-variables`, which reads `Cargo.toml` and
indexes `docs/`. `stack.*` comes from .github/scripts/readme-stack.sh, which reads the toolchain
channel and the compose file's PostgreSQL and Redis majors; run it to see those values.
-->
# TankoVault

Multi-service Rust aggregator and tracker for manga, manhwa and manhua. Stores links and metadata, not chapter images.

[![Release](https://img.shields.io/github/v/release/TimSchoenle/TankoVault?sort=semver)](https://github.com/TimSchoenle/TankoVault/releases)
[![Chart](https://img.shields.io/badge/dynamic/yaml?url=https%3A%2F%2Ftimschoenle.github.io%2Fhelm-charts%2Findex.yaml&query=%24.entries.tankovault%5B0%5D.version&label=chart)](https://github.com/TimSchoenle/helm-charts/tree/main/charts/tankovault)
[![CI](https://img.shields.io/github/actions/workflow/status/TimSchoenle/TankoVault/ci.yml?branch=main)](https://github.com/TimSchoenle/TankoVault/actions/workflows/ci.yml)
[![Coverage](https://codecov.io/gh/TimSchoenle/TankoVault/graph/badge.svg)](https://codecov.io/gh/TimSchoenle/TankoVault)
[![License](https://img.shields.io/static/v1?label=license&message=PolyForm-Noncommercial-1.0.0&color=blue)](LICENSE)
[![Rust](https://img.shields.io/static/v1?label=rust&message=1.100%2B&color=orange)](https://www.rust-lang.org)

## What this is

A hobby project, built for its author's own use. There is no publicly hosted instance, and no
support promise attaches to any of the images below.

TankoVault indexes series metadata across independent provider sites and reconciles it into one
**canonical series** with many **provider sources**. Watchlists, read progress, per-title
notifications and AniList back-sync sit on that model. All of it is one Cargo workspace: sixteen
crates under `crates/` and nine published binaries, of which eight are long-running services and
one is the one-shot installer a deployment runs before a rollout.

**It stores links and metadata, and nothing else.** No chapter image is downloaded, cached or
served. An operator remains responsible for whether crawling a given source is lawful in their
jurisdiction and under that site's terms.

## Quick start

```bash
docker compose -f deploy/docker-compose.yml up --build
```

That applies the migrations, seeds a demo administrator (`admin` / `changeme12345`) and a
placeholder provider, then starts every service. Open <http://localhost:3000>.

Port 3000 is the only one published on the host. The `frontend` service serves the SPA and
reverse-proxies `/v1/*` to the `api` service, so a browser needs that one origin, and the
privileged internal contracts stay on the compose network. Docker writes its own firewall rules
when it publishes a port, so exposing one of those would put it on every interface the host has.

## Table of contents

- [Features](#features)
- [Installation](#installation)
- [Usage](#usage)
- [Configuration](#configuration)
- [Operations](#operations)
- [Compatibility](#compatibility)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)

## Features

- One work is one series. Title, alternative titles, description, tags, cover URL, status and
  author are merged across every provider carrying it, behind a search vector. The candidate
  scoring and the merge bands are pure functions in `crates/matcher`.
- Two scan cadences. A full scan rebuilds a provider's archive; a fast scan reads only its
  latest feed, and that is the one that runs on a schedule.
- **Adding a provider is usually configuration, not code.** A config-driven adapter covers
  the common CMS shape, and anything else drops in behind the same `SourceAdapter` trait.
- Chapter links are stored as paths relative to the provider's base URL and resolved at read
  time, so a site changing domain is a one-field edit, not a migration.
- Providers behind Cloudflare or DDoS-Guard fingerprint the TLS ClientHello and the HTTP/2
  SETTINGS frame, so the crawl path uses `wreq` with browser emulation while internal
  service-to-service HTTP stays on `reqwest`. A cheap classifier spots an interstitial in
  milliseconds and hands the URL to a pluggable solver tier.
- Recommendations are a scoring model over plain data in `crates/recsys`, with no I/O of its own.
- Passkeys, TOTP and passwords, over argon2id hashing, a JWT access token and a rotating refresh
  token. AniList tokens are encrypted at rest.
- An operator console for live scan progress, provider health and adapter configuration.

## Installation

`deploy/docker-compose.yml` on a single host is the shape this repository builds and tests.

### Container images

Ten images per release, each a `linux/amd64` and `linux/arm64` manifest list, on two registries:

```bash
docker pull ghcr.io/timschoenle/tankovault/api:v16.0.0
docker pull docker.io/timschoenle/tankovault-api:v16.0.0
```

Substitute `api` for `bootstrap`, `challenge-solver`, `control-plane`, `frontend`, `notifier`,
`privacy`, `render`, `sync` or `worker`. Each digest carries a cosign keyless signature, an
attested SBOM and its own configuration contract as an OCI artifact. Pin by digest in production.

All of them come out of one `deploy/docker/Dockerfile`. Nine run on `scratch` as `1001:1001`,
with no shell and no package manager; `render` drives a real Chromium and runs on `debian-slim`
instead.

### Helm

```bash
helm repo add timschoenle https://timschoenle.github.io/helm-charts
helm install tankovault timschoenle/tankovault
```

The chart is in [TimSchoenle/helm-charts](https://github.com/TimSchoenle/helm-charts/tree/main/charts/tankovault)
and versions on its own cadence; a release here opens a pull request there that moves its
`appVersion`. It reads each image's published configuration contract, which is how the chart's
CI catches a key this workspace renamed.

### Desktop application

Every release attaches a portable Windows and a portable Linux archive of the frontend built for
the desktop platform. It talks to an `api` instance you already run.

### From source

```bash
git clone https://github.com/TimSchoenle/TankoVault.git
cd TankoVault
cargo build
```

`rust-toolchain.toml` names the channel, so `rustup` installs it on the first `cargo` invocation.
Node.js is needed for the frontend's Tailwind step, and [`just`](https://github.com/casey/just)
for the recipes that regenerate the configuration contracts.

## Usage

The host workspace excludes `web/frontend`, which targets `wasm32-unknown-unknown`, and `fuzz`,
which needs nightly. Each carries its own toolchain file and lockfile.

```bash
just verify                    # fmt, clippy under -D warnings, and the test suite
cargo test --workspace --doc   # `--all-targets` excludes doc tests, and these are contracts
```

Dev and ops tasks are `xtask` subcommands. `migrate`, `reset`, `seed` and `sqlx-prepare` read
`DATABASE_URL`; the others touch no database.

```bash
cargo run -p xtask -- ci               # every offline gate CI runs, in CI's order
cargo run -p xtask -- migrate          # apply pending migrations
cargo run -p xtask -- seed             # demo administrator and the built-in provider presets
cargo run -p xtask -- openapi          # regenerate openapi.json and the typed client
cargo run -p xtask -- sqlx-prepare     # refresh the committed sqlx offline query cache
cargo run -p xtask -- notices          # regenerate THIRD-PARTY-NOTICES from both lockfiles
cargo run -p xtask -- repo-lint        # the invariants no compiler sees
cargo run -p xtask -- config-contract  # check the nine contracts and the Dockerfile LABEL regions
```

`config-contract` checks and `just regenerate` writes. Splitting them is deliberate: a gate that
carried its own copy of the rendering it judges would be a second opinion, not a check.

```bash
just regenerate                # rewrite docs/contracts/*.json and the Dockerfile LABEL regions
just render api contract       # print one rendering of one service, writing nothing
```

The SPA is built with the `dx` CLI from its own directory:

```bash
cd web/frontend
npm install          # first time only, for the Tailwind tooling
npm run css:watch    # terminal 1
dx serve             # terminal 2
```

Property tests live beside the code they cover and run in the ordinary `cargo test`.
Coverage-guided fuzzing needs nightly and lives in [`fuzz/`](fuzz/README.md), which no gate runs.

## Configuration

Every service loads the same five layers through `terrace-config`, each overriding the one above
it:

1. **Defaults**: the `Default` impl of each typed block.
2. **TOML** at `$TANKOVAULT_CONFIG`: a file, or every `*.toml` inside it when it names a
   directory.
3. **Environment**: `TANKOVAULT_`-prefixed variables, `__` for nesting.
4. **Secrets directory** at `$TANKOVAULT_SECRETS_DIR`: one file per key, named after it.
5. **File indirection**: `TANKOVAULT_<KEY>_FILE=/path` names a file holding the value.

Prefer the two file layers for anything secret. They keep the value out of `/proc/<pid>/environ`
and out of every child process, and a rotated file is picked up by rebuilding the configuration, not by restarting the process.

At boot each service reports which layer supplied each key, in precedence order, and warns when
two layers supply the same one. That warning is the shape of "the rotated secret is not being
read": the mount is there and a stale `TANKOVAULT_*` variable is sitting on top of it. Keys and
layers only. No value is ever logged.

These have no working default, and the stack refuses to boot instead of starting insecure:

- `TANKOVAULT_AUTH__TOKEN_SIGNING_KEY` is the Ed25519 key that signs the API access tokens;
  generate it with `cargo run -p xtask -- keygen`.
- `TANKOVAULT_AUTH__DPOP_NONCE_KEY` derives the `DPoP` nonces; it has to match across replicas.
- `TANKOVAULT_AUTH__PASSWORD_PEPPER` is mixed into every argon2id hash. It is optional, but once
  set it has to stay stable and has to match across the `api` service and the seeding step.
- `TANKOVAULT_ANILIST__CLIENT_ID`, `__CLIENT_SECRET` and `__REDIRECT_URI` are the AniList OAuth
  application.
- `TANKOVAULT_ANILIST__TOKEN_ENCRYPTION_KEY` is a base64 32-byte key for those tokens at rest.
- `TANKOVAULT_PRIVACY__KEYS__DIR` is the mounted key ring personal-data exports are sealed under
  (base64 32-byte keys and a `current` file). `api` and `privacy` need the same ring.
- `TANKOVAULT_PRIVACY__LEDGER_KEY` (`privacy`) and `TANKOVAULT_PRIVACY__TICKET_KEY` (`api`) are
  base64 keys of at least 32 bytes each, never the password pepper.

[docs/CONFIGURATION.md](docs/CONFIGURATION.md) is the full reference: every key, its default,
which services read it, and the failure modes worth knowing. Several of those are silent.

The nine documents under [docs/contracts/](docs/contracts/) are the machine-readable half of the
same surface. Each is generated from the config root one image's binary deserialises, and is
published on that image's digest.

## Operations

### Probes

| Endpoint | Meaning |
| --- | --- |
| `GET /health` | Liveness. Consults no dependency, so a failing Postgres cannot start a restart loop. |
| `GET /ready` | Readiness, with per-dependency detail. Each check gets two seconds before it counts as failed. |
| `GET /metrics` | The Prometheus scrape, on a listener of its own where one is configured. |

`/health` and `/ready` are the whole credential-free surface. The scrape joins them only while it
has no listener of its own, so giving it one keeps it off the port an orchestrator probes.

### The internal tier

Services authenticate each other with per-caller tokens or with mutual TLS, selected by
`TANKOVAULT_INTERNAL__IDENTITY`. Each callee lists the callers it accepts, so one service's
credential opens the routes that service is meant to reach and no others. Under mutual TLS a
kubelet probe presents no client certificate, so `/health` and `/ready` move to the plaintext
probe listener and every probe has to be pointed at it.

### Storage and messaging

PostgreSQL is the system of record, and `pgvector` has been a hard dependency of it since
migration 0027. NATS JetStream carries tasks and domain events. Redis backs caching, rate-limit
state, and the control-plane's leader election, which is what makes a second replica of it safe.

Migration is a discrete one-shot step in the `bootstrap` image instead of something a service
does at startup. Resetting a schema exists only in `xtask`, from a checkout, behind an explicit
confirmation variable, so nothing published carries a destructive command.

## Compatibility

| | Supported |
| --- | --- |
| Rust | 1.100 minimum, edition 2024; built with 1.100.1 |
| PostgreSQL | 18, with `pgvector` |
| Redis | 8 |
| NATS | JetStream |
| Platforms | `linux/amd64`, `linux/arm64` |

The minimum is checked by its own CI job, not asserted. It and the pinned channel are
separate claims that happen to agree today.

## Documentation

| Document | Purpose |
| --- | --- |
| [Architecture](docs/ARCHITECTURE.md) | The architecture and build specification other documents cite by section: the services, the data model, the crawl and solve pipeline, and the library choices behind them. |
| [Challenge handling](docs/CHALLENGE_HANDLING.md) | All seven workstreams of the bot-management tier, from detection to a shared session store, with the status of each. |
| [Chapter storage](docs/CHAPTER_STORAGE.md) | Where the chapters table's 1.2 GB goes, and the change in migration 0055_chapter_storage that roughly halves it so a running scan stops evicting the Postgres working set. |
| [Configuration reference](docs/CONFIGURATION.md) | Every TANKOVAULT_* key the deployment reads: what it does, its default, and which services consume it. |
| [Design system](docs/DESIGN_SYSTEM.md) | The design system the SPA is built to: tokens, component inventory, per-screen breakdowns and interaction rules. |
| [Engineering guide](docs/ENGINEERING_GUIDE.md) | The rules this codebase is written to, and what would notice if each one stopped being followed. |
| [Matching overhaul](docs/MATCHING_OVERHAUL.md) | The rework of automatic series merging and source attachment, which both merged different works and missed identical ones. WP0 to WP8 are implemented except WP3c and WP8c. |
| [Observability](docs/OBSERVABILITY.md) | What this deployment measures, what is collected, which alerts exist, and what to do when each one fires. |
| [Operations and hardening](docs/OPERATIONS.md) | The runtime every backend service shares, crates/service: what it provides and how an operator configures it. |
| [Data-subject requests](docs/PRIVACY.md) | How TankoVault answers GDPR requests: an export of everything held about an account (Art. 15 and 20), its erasure (Art. 17), and restriction of processing and objection (Art. 18 and 21). The work… |
| [Providers](docs/PROVIDERS.md) | How a provider site is onboarded, as configuration for a layout family TankoVault already parses or as a custom SourceAdapter, and how each is pinned by fixture tests. |
| [Reading progress and external sync](docs/READING_PROGRESS_AND_SYNC.md) | How read progress is stored for whole chapters and part releases, and how it syncs with AniList under a per-user conflict policy. |
| [Recommendations](docs/RECOMMENDATIONS.md) | The recommendation model: item features and embeddings, the reader's taste profile, retrieval and ranking, and the tuning registry behind them. |
| [Releasing](docs/RELEASING.md) | How a release is cut from conventional commits, then signed and published as multi-architecture images. |
| [Watchlist backup and restore](docs/WATCHLIST_BACKUP.md) | The watchlist backup file: its format, how an import finds each series again, and the limits on a restore. |
| [Query latency, September 2026: progress report](docs/perf/2026-09-latency-report.md) | Which slow queries were fixed locally in September 2026, and which decisions still wait on a production measurement. |
| [Query latency, September 2026: local measurements](docs/perf/2026-09-local-measurements.md) | Which catalogue statements are expensive by shape, and what a cold cache costs, measured on a local catalogue. |
| [Discover browse latency](docs/perf/BROWSE_REDESIGN.md) | The measured redesign of the Discover browse queries, shipped as migration 0060_series_browse. |
| [Stored unread state](docs/perf/UNREAD_DENORMALISATION.md) | Per-entry unread state stored instead of computed on every request, shipped as migration 0058_watchlist_unread. |
| [docs/contracts/](docs/contracts/) | The nine published configuration contracts, one per image |
| [deploy/README.md](deploy/README.md) | The Dockerfile's stages, the compose stack, and the one-shot install steps |
| [web/frontend/README.md](web/frontend/README.md) | The SPA: design system, generated API client, i18n rules |
| [openapi.json](openapi.json) | The REST API specification, generated from the handlers |

## Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers the commit
convention, the gates and the inbound licence terms; read it before opening one. Several files
here are generated and say so in their first lines, and CI reverts an edit made to the output
instead of to its source.

## Security

Do not open a public issue for a vulnerability. [SECURITY.md](SECURITY.md) has the reporting
instructions and the supported versions.

## License

[PolyForm-Noncommercial-1.0.0](LICENSE). Source available, not open source. Use, modify and redistribute it for
any noncommercial purpose; commercial use needs a separate licence from the copyright holder.
Charities, schools, public research bodies and government institutions count as noncommercial
however they are funded.

Where the line falls, in plain terms. Running your own instance for yourself, your household or
your friends is fine, including when donations cover the hosting bill, and so is modifying it and
publishing your fork under the same terms. Charging for access, running ads against it, or
offering it to customers as a hosted service needs a licence from the copyright holder. Open an
issue and ask if you are unsure.

The published images carry the same terms and ship them at `/LICENSE`. A registry page does not
say so, but pulling one to run a paid service is unlicensed.

The dependencies are licensed separately, overwhelmingly MIT and Apache-2.0, and most of them
require their licence text to accompany a binary distribution, which an image and a WASM bundle
both are. [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES) is that text for both dependency graphs,
generated from the lockfiles by `cargo run -p xtask -- notices`. Every image ships it at
`/THIRD-PARTY-NOTICES`, and a running instance serves it at `/third-party-notices`. The app's
`/licenses` screen renders the same notices grouped by licence (each distinct text once, naming
the dependencies that ship it) so the person whose browser ran the code can read the terms it
came under without scrolling half a megabyte of plain text.
