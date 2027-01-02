# Changelog

Notable changes, newest first. Format loosely follows [Keep a Changelog]; this project has not
cut a release yet, so everything is under *Unreleased* and every crate is at `0.1.0`.

Releases are automated with [release-please](https://github.com/googleapis/release-please):
conventional commits drive a release pull request, and merging it tags the repository and
publishes the nine service images. See [`docs/RELEASING.md`](docs/RELEASING.md).

Publishing is no longer gated. It was blocked by `OP-6` until 2026-08-01 — `wreq-util` was
GPL-3.0 and distributing the images is *conveying* — and after that by the absence of a
`LICENSE` (`OPS-10.4`). Both are resolved: the project is licensed under
[PolyForm Noncommercial 1.0.0](LICENSE), and merging a release pull request now pushes.

## [17.1.1](https://github.com/TimSchoenle/TankoVault/compare/v17.1.0...v17.1.1) (2027-01-02)


### Dependencies

* **deps:** lock file maintenance ([#944](https://github.com/TimSchoenle/TankoVault/issues/944)) ([fb64ed6](https://github.com/TimSchoenle/TankoVault/commit/fb64ed6a8bb484f4bbc6fff43e4e92be8ee5c21b))
* **deps:** update rust crate lettre to v0.11.27 ([#951](https://github.com/TimSchoenle/TankoVault/issues/951)) ([e51c972](https://github.com/TimSchoenle/TankoVault/commit/e51c9723f99223e9f834a7866e6466e5a4f18ab3))

## [17.1.0](https://github.com/TimSchoenle/TankoVault/compare/v17.0.2...v17.1.0) (2027-01-02)


### Features

* **adapters:** add qi manga as a provider ([#959](https://github.com/TimSchoenle/TankoVault/issues/959)) ([c0f9bad](https://github.com/TimSchoenle/TankoVault/commit/c0f9badc3896720d23a352cc1ca97aa287d60c7c))


### Dependencies

* **deps:** update fontsource monorepo to v6 ([#946](https://github.com/TimSchoenle/TankoVault/issues/946)) ([ae2dea1](https://github.com/TimSchoenle/TankoVault/commit/ae2dea1972740992244a0a39dd9c99a091e34f86))
* **deps:** update internal dependencies ([#935](https://github.com/TimSchoenle/TankoVault/issues/935)) ([4f68469](https://github.com/TimSchoenle/TankoVault/commit/4f68469648492b373babacd1bf872c03d87a3923))
* **deps:** update rust crate async-trait to v0.1.95 ([#948](https://github.com/TimSchoenle/TankoVault/issues/948)) ([b206010](https://github.com/TimSchoenle/TankoVault/commit/b2060104c143a923412dd44bcf55744b5f9f9836))
* **deps:** update rust crate data-encoding to v2.12.0 ([#958](https://github.com/TimSchoenle/TankoVault/issues/958)) ([08bf7de](https://github.com/TimSchoenle/TankoVault/commit/08bf7de4f1787dbe53423b47725a091e12c7b2be))
* **deps:** update rust crate figment to 0.11 ([#954](https://github.com/TimSchoenle/TankoVault/issues/954)) ([b5a4deb](https://github.com/TimSchoenle/TankoVault/commit/b5a4deba4be7abc28f33f44bacd76f0fd7322a14))
* **deps:** update rust crate flate2 to v1.2.0 ([#955](https://github.com/TimSchoenle/TankoVault/issues/955)) ([ecf62c6](https://github.com/TimSchoenle/TankoVault/commit/ecf62c62fce721620642088933931315eae7810b))
* **deps:** update rust crate jsonwebtoken to v12 ([#800](https://github.com/TimSchoenle/TankoVault/issues/800)) ([859a58e](https://github.com/TimSchoenle/TankoVault/commit/859a58e97818b599b853fb91b02df18705283615))
* **deps:** update rust crate reqwest to v0.13.6 ([#962](https://github.com/TimSchoenle/TankoVault/issues/962)) ([dc8c1dc](https://github.com/TimSchoenle/TankoVault/commit/dc8c1dc81de093d53558b7b1f5dd0bfaf3855e37))
* **deps:** update rust crate syn to v3.0.11 ([#952](https://github.com/TimSchoenle/TankoVault/issues/952)) ([43e02d7](https://github.com/TimSchoenle/TankoVault/commit/43e02d73067ff0d68d54028c3aa8cced133420f4))
* **deps:** update rust crate thiserror to v2.0.25 ([#956](https://github.com/TimSchoenle/TankoVault/issues/956)) ([2e417d8](https://github.com/TimSchoenle/TankoVault/commit/2e417d8bd09226ca94e67945527c1c9c78ec1f45))
* **deps:** update rust crate tokio to v1.55.1 ([#953](https://github.com/TimSchoenle/TankoVault/issues/953)) ([cc6b90b](https://github.com/TimSchoenle/TankoVault/commit/cc6b90b5f83058ccc46b248dca888d07920a3af1))

## [17.0.2](https://github.com/TimSchoenle/TankoVault/compare/v17.0.1...v17.0.2) (2026-12-28)


### Dependencies

* **deps:** lock file maintenance ([#746](https://github.com/TimSchoenle/TankoVault/issues/746)) ([b748699](https://github.com/TimSchoenle/TankoVault/commit/b7486995230aced8a30607498f0190c08c81993c))
* **deps:** update debian:13-slim docker digest to faa19aa ([#922](https://github.com/TimSchoenle/TankoVault/issues/922)) ([b8f77ca](https://github.com/TimSchoenle/TankoVault/commit/b8f77caf38dda3cf19de4068fb85c215b06c2a6e))
* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.100.1-alpine docker digest to efb07d6 ([#914](https://github.com/TimSchoenle/TankoVault/issues/914)) ([5e91b13](https://github.com/TimSchoenle/TankoVault/commit/5e91b13c6b3f1b8a949ca9ea817dc38e30bb149e))
* **deps:** update rust crate axum-extra to v0.12.7 ([#936](https://github.com/TimSchoenle/TankoVault/issues/936)) ([b117442](https://github.com/TimSchoenle/TankoVault/commit/b117442a62fd16a40d1d24c3cb4c759e76b52db2))
* **deps:** update rust crate notify-rust to v4.19.1 ([#926](https://github.com/TimSchoenle/TankoVault/issues/926)) ([0eefea7](https://github.com/TimSchoenle/TankoVault/commit/0eefea70eee9ebcb9c6dc5342a014e713e2933b0))
* **deps:** update rust crate rustls to v0.23.48 ([#823](https://github.com/TimSchoenle/TankoVault/issues/823)) ([104e1aa](https://github.com/TimSchoenle/TankoVault/commit/104e1aa47e00a31e46323041dd2fae95ff06f959))
* **deps:** update rust crate testcontainers-modules to 0.16.0 ([#892](https://github.com/TimSchoenle/TankoVault/issues/892)) ([8573da9](https://github.com/TimSchoenle/TankoVault/commit/8573da9b0e07ffa27c7b32a904fd791a4fa48ba5))
* **deps:** update rust crate thiserror to v2.0.22 ([#940](https://github.com/TimSchoenle/TankoVault/issues/940)) ([d7b145c](https://github.com/TimSchoenle/TankoVault/commit/d7b145ccd53b2f1e802844f2ddfa4c7264c14a9f))
* **deps:** update rust crate thiserror to v2.0.24 ([#941](https://github.com/TimSchoenle/TankoVault/issues/941)) ([a1a565f](https://github.com/TimSchoenle/TankoVault/commit/a1a565f8b1c22af56d38724f86cf866e326668e0))
* **deps:** update rust crate tokio to v1.55.0 ([#931](https://github.com/TimSchoenle/TankoVault/issues/931)) ([e910b5d](https://github.com/TimSchoenle/TankoVault/commit/e910b5df0512fedcee1055d0cc0bdf9df538f7de))
* **deps:** update rust crate uuid to v1.30.0 ([#939](https://github.com/TimSchoenle/TankoVault/issues/939)) ([2f19f9b](https://github.com/TimSchoenle/TankoVault/commit/2f19f9b044d4cf4bf57c763ba699f99e56bf9a6a))
* **deps:** update rust crate zip to v9.10.0 ([#909](https://github.com/TimSchoenle/TankoVault/issues/909)) ([4ade736](https://github.com/TimSchoenle/TankoVault/commit/4ade736dd0c24ea3f98521ae03339a0f273ede79))
* **deps:** update rust crate zip to v9.10.1 ([#937](https://github.com/TimSchoenle/TankoVault/issues/937)) ([b444afa](https://github.com/TimSchoenle/TankoVault/commit/b444afa371b38776b57f2dc5d2383bc82e39f590))
* **deps:** update rustfs/rustfs docker tag to v1.1.0 ([#913](https://github.com/TimSchoenle/TankoVault/issues/913)) ([fffa01f](https://github.com/TimSchoenle/TankoVault/commit/fffa01f54b86f8007d8ffdbf70107c63a0130bcf))

## [17.0.1](https://github.com/TimSchoenle/TankoVault/compare/v17.0.0...v17.0.1) (2026-12-20)


### Bug Fixes

* **bootstrap:** serialise migrators so concurrent runs cannot deadlock ([#885](https://github.com/TimSchoenle/TankoVault/issues/885)) ([d79f504](https://github.com/TimSchoenle/TankoVault/commit/d79f504d4e46329214f0d005b20d512932339b58))


### Dependencies

* **deps:** update dependency @fontsource-variable/bricolage-grotesque to v5.3.2 ([#889](https://github.com/TimSchoenle/TankoVault/issues/889)) ([0d794fe](https://github.com/TimSchoenle/TankoVault/commit/0d794febaee7dd3844b7ed76f615c13539ab9fdb))
* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.100.1-alpine docker digest to df0a8f5 ([#903](https://github.com/TimSchoenle/TankoVault/issues/903)) ([4061d82](https://github.com/TimSchoenle/TankoVault/commit/4061d82dc1f09d67bcf698b78bca3a2079cc4196))
* **deps:** update nats:2-alpine docker digest to fa092d2 ([#905](https://github.com/TimSchoenle/TankoVault/issues/905)) ([d32b030](https://github.com/TimSchoenle/TankoVault/commit/d32b03004eaf69646c930d96840bc38f1c985a6b))
* **deps:** update redis:8-alpine docker digest to 7c001f9 ([#893](https://github.com/TimSchoenle/TankoVault/issues/893)) ([706c28a](https://github.com/TimSchoenle/TankoVault/commit/706c28a010c3ace96e2d0c7620c14199da1db229))
* **deps:** update rust crate cookie to v0.18.4 ([#890](https://github.com/TimSchoenle/TankoVault/issues/890)) ([d24b64c](https://github.com/TimSchoenle/TankoVault/commit/d24b64cf4472549c9214e93269904f9ad6e6eee4))
* **deps:** update rust crate minisign-verify to v0.3.2 ([#895](https://github.com/TimSchoenle/TankoVault/issues/895)) ([f1e31d1](https://github.com/TimSchoenle/TankoVault/commit/f1e31d1746830037cba2b0b3051e93096c24b795))
* **deps:** update rust crate tokio to v1.54.2 ([#891](https://github.com/TimSchoenle/TankoVault/issues/891)) ([0ed9eb2](https://github.com/TimSchoenle/TankoVault/commit/0ed9eb291e35240965669e60648d69ccd28c8289))
* **deps:** update rust:1.100.1-trixie docker digest to 197e079 ([#900](https://github.com/TimSchoenle/TankoVault/issues/900)) ([8def9f2](https://github.com/TimSchoenle/TankoVault/commit/8def9f2039693d43167adfbd336e944c474cffc4))
* **deps:** update terrace-config and terrace-legal to v0.5.1 ([#908](https://github.com/TimSchoenle/TankoVault/issues/908)) ([8429f55](https://github.com/TimSchoenle/TankoVault/commit/8429f55b7c30d1fff8b62ed5953bb20523405fe2))
* **deps:** update tokio-tracing monorepo ([#902](https://github.com/TimSchoenle/TankoVault/issues/902)) ([836a739](https://github.com/TimSchoenle/TankoVault/commit/836a739af5e94dd64185ff217a9c9e5ba73bf0ca))

## [17.0.0](https://github.com/TimSchoenle/TankoVault/compare/v16.0.1...v17.0.0) (2026-12-13)


### ⚠ BREAKING CHANGES

* **matcher:** TANKOVAULT_MATCHING__MODEL defaults to v2. Set it to v1 to keep the rule cascade.

### Features

* **matcher:** default to the v2 scorer and widen the similar title rule ([#884](https://github.com/TimSchoenle/TankoVault/issues/884)) ([483a3e5](https://github.com/TimSchoenle/TankoVault/commit/483a3e5847d102e95e7680bb4b0fdd611bfe931e))


### Dependencies

* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.100.1-alpine docker digest to 8bca952 ([#879](https://github.com/TimSchoenle/TankoVault/issues/879)) ([831b09a](https://github.com/TimSchoenle/TankoVault/commit/831b09afec25a3568a91700a4f0359587b52d484))
* **deps:** update rust crate rand to v0.10.5 ([#881](https://github.com/TimSchoenle/TankoVault/issues/881)) ([61e48da](https://github.com/TimSchoenle/TankoVault/commit/61e48daf086115e94b3b1688b5c9cd768950a62f))
* **deps:** update webauthn to v0.6.3 ([#882](https://github.com/TimSchoenle/TankoVault/issues/882)) ([1173736](https://github.com/TimSchoenle/TankoVault/commit/117373609241ca4e6b3db8bf7c8b7b693a932d88))

## [16.0.1](https://github.com/TimSchoenle/TankoVault/compare/v16.0.0...v16.0.1) (2026-12-12)


### Bug Fixes

* **control-plane:** give v2 review reasons their own queue sentence ([#877](https://github.com/TimSchoenle/TankoVault/issues/877)) ([b86a860](https://github.com/TimSchoenle/TankoVault/commit/b86a860ca170c2850d7b29865cde13f1ef7bf4bf))
* **frontend:** open the step-up prompt for a declared 403 on the privacy routes ([#878](https://github.com/TimSchoenle/TankoVault/issues/878)) ([be998ad](https://github.com/TimSchoenle/TankoVault/commit/be998add31f626e63b901551e49b76fa25e30a50))
* **matcher:** keep uncontested title matches in review and cap mixed ids ([#875](https://github.com/TimSchoenle/TankoVault/issues/875)) ([017db42](https://github.com/TimSchoenle/TankoVault/commit/017db4264c359811b2a6df6a7a02ec6d3d87c100))

## [16.0.0](https://github.com/TimSchoenle/TankoVault/compare/v15.2.2...v16.0.0) (2026-12-12)


### ⚠ BREAKING CHANGES

* **privacy:** the export download and ticket routes under /v1/me/privacy are replaced by tabula-axum's routes under /v1/privacy.
* **api:** ExportJobStatus no longer has the parts_ready value.
* **config:** every TANKOVAULT_PRIVACY__* key moved. KEK__* is replaced by KEYS__DIR (or KEYS__CURRENT/KEYS__KEYS__<ID>), BLOB_ROOT by BLOB__ROOT, BLOB__<S3 key> by BLOB__S3__<key>, the worker, sweeper and archive keys by their tabula sections, and the remaining host keys moved under HOST__. TANKOVAULT_PRIVACY__TICKET_KEY is new and required on api. docs/CONFIGURATION.md lists the old keys under "Removed keys".
* **privacy:** migration 0085 drops the dsr schema, every export and erasure job, every download ticket and the erasure ledger. Run `xtask privacy export-restrictions` before deploying and `xtask privacy import-restrictions` after; blob prefixes jobs/ and ledger/ are no longer read.
* **api:** the old auth keys are no longer read. Migrate: auth.access_ttl_minutes = N -> auth.session.access_ttl = "Nm"; auth.refresh_ttl_days = N -> auth.session.idle = "Nd"; auth.dpop_origin -> auth.dpop.origin; auth.dpop_nonce_secs = N -> auth.dpop.nonce_bucket = "Ns". A TOML [auth.session] table must name all seven keys; environment variables (TANKOVAULT_AUTH__SESSION__ACCESS_TTL) may set them one by one.
* **tessera:** EndReason loses the UserRevoked, AdminRevoked, PasswordChanged, PasswordReset, EmailChanged and Erasure variants and is no longer Copy; Store::end_session and Store::end_all take &EndReason.
* **api:** `tessera_core::Store::end_all` returns `Vec<Uuid>`, `SessionInfo` has a new field, and `Sessions::end_session`/`end_all` return `Ended` instead of a count.
* **api:** bearer tokens and proofless sign-ins are refused, and `auth.jwt_secret` and `auth.dpop` (TANKOVAULT_AUTH__JWT_SECRET, TANKOVAULT_AUTH__DPOP) are removed. Deploy only after the optional DPoP rollout has lasted one idle window (30 days).
* **api:** `GET /v1/me/capabilities` no longer exists. Read permissions from the access token's `perms` claim (`AccessTokenClaims` in openapi.json) and features from `GET /v1/features`.
* **api:** `auth.cookie_secure` (TANKOVAULT_AUTH__COOKIE_SECURE) is removed; a deployment served over plain HTTP on a host other than localhost no longer keeps its sessions.
* **auth:** KeyRing is replaced by TokenKeys for tokens and NonceKeys for nonces; mint is async; Nonces owns its key.
* **privacy:** api and privacy refuse to start without TANKOVAULT_PRIVACY__KEK__CURRENT and its key, and compose also requires TANKOVAULT_NATS_PASSWORD_PRIVACY.
* **legal:** serve legal documents through terrace-legal ([#430](https://github.com/TimSchoenle/TankoVault/issues/430))

### Features

* **adapters:** remove the manhuarm source ([#332](https://github.com/TimSchoenle/TankoVault/issues/332)) ([4a7d1d0](https://github.com/TimSchoenle/TankoVault/commit/4a7d1d01053c95fb7d141d2eb8a1142d476d9b07))
* **adapters:** retire 31 low-quality built-in providers ([#386](https://github.com/TimSchoenle/TankoVault/issues/386)) ([d85b316](https://github.com/TimSchoenle/TankoVault/commit/d85b316708a004ed96d15e8c5f33175bdb257ea7))
* **api:** add portable watchlist backup and restore ([#408](https://github.com/TimSchoenle/TankoVault/issues/408)) ([f76c4ea](https://github.com/TimSchoenle/TankoVault/commit/f76c4eae3b05bfd86c4720846920d068dbdf2ebb))
* **api:** admit access tokens through the revocation cache and DPoP ([#778](https://github.com/TimSchoenle/TankoVault/issues/778)) ([2dcf032](https://github.com/TimSchoenle/TankoVault/commit/2dcf032f680af98607ade0e234cc94fc06873eac))
* **api:** adopt tessera v0.1.0 and its config blocks ([#817](https://github.com/TimSchoenle/TankoVault/issues/817)) ([0b3aabe](https://github.com/TimSchoenle/TankoVault/commit/0b3aabe0b869df8b0d8b6deee2c575dbd3388c74))
* **api:** drop the parts_ready export status ([#866](https://github.com/TimSchoenle/TankoVault/issues/866)) ([b38126a](https://github.com/TimSchoenle/TankoVault/commit/b38126a1564317a864c49e6a8c4b1ff95490045e))
* **api:** enforce restriction of processing and objection (Art. 18 and 21) ([#758](https://github.com/TimSchoenle/TankoVault/issues/758)) ([0a41cba](https://github.com/TimSchoenle/TankoVault/commit/0a41cbab10563719213a81b69eb8399349e74496))
* **api:** issue and end sessions through tessera ([#774](https://github.com/TimSchoenle/TankoVault/issues/774)) ([e52500a](https://github.com/TimSchoenle/TankoVault/commit/e52500a80c0141eec77981fdcdb7e93bd8888976))
* **api:** order the review queue by impact, bulk dismiss, and record labels ([#852](https://github.com/TimSchoenle/TankoVault/issues/852)) ([eb9a82a](https://github.com/TimSchoenle/TankoVault/commit/eb9a82a67598b22036865c530f0e4f45ac5c4094))
* **api:** remove GET /v1/me/capabilities ([#777](https://github.com/TimSchoenle/TankoVault/issues/777)) ([f3e0789](https://github.com/TimSchoenle/TankoVault/commit/f3e07897143f0d6e7a0541c36ebda210bb72e290))
* **api:** require DPoP for every access token and drop the legacy path ([#782](https://github.com/TimSchoenle/TankoVault/issues/782)) ([9ff0d95](https://github.com/TimSchoenle/TankoVault/commit/9ff0d950d6eb0e8d44285615489579124d1e24dc))
* **api:** resume export downloads with single byte ranges ([#757](https://github.com/TimSchoenle/TankoVault/issues/757)) ([74ea6d1](https://github.com/TimSchoenle/TankoVault/commit/74ea6d18c0b569291decd1799d26734ec11fa90a))
* **auth:** add the tessera session crates (core, DPoP, Postgres store, HTTP gate) ([#771](https://github.com/TimSchoenle/TankoVault/issues/771)) ([4739199](https://github.com/TimSchoenle/TankoVault/commit/4739199de8554e1cbb2fa315b8662257555e58b3))
* **auth:** add the tessera-sqlite and tessera-redis backends ([#780](https://github.com/TimSchoenle/TankoVault/issues/780)) ([1c17069](https://github.com/TimSchoenle/TankoVault/commit/1c17069883a72d6791dcee5588913aa7fd21d097))
* **auth:** pluggable tessera change feed, in-memory backend and shared backend test kit ([#779](https://github.com/TimSchoenle/TankoVault/issues/779)) ([f7ee30b](https://github.com/TimSchoenle/TankoVault/commit/f7ee30b2e1e2c1b8950a51565609169e036ae686))
* **auth:** refresh instead of sign out for tokens in an outdated claims format ([#802](https://github.com/TimSchoenle/TankoVault/issues/802)) ([00db11e](https://github.com/TimSchoenle/TankoVault/commit/00db11e501d71c2236a600695df7188bcb027553))
* **config:** publish compiled-in defaults in every service contract ([#642](https://github.com/TimSchoenle/TankoVault/issues/642)) ([1d427b9](https://github.com/TimSchoenle/TankoVault/commit/1d427b9cd8dc16fbdbb478953d7fdfb1f6c61e10))
* **config:** read the privacy block as tabula's settings types ([#864](https://github.com/TimSchoenle/TankoVault/issues/864)) ([9999d95](https://github.com/TimSchoenle/TankoVault/commit/9999d95febbc192547cea9a0092d633881702a64))
* **console:** add a callout for inline errors, warnings and notes ([#693](https://github.com/TimSchoenle/TankoVault/issues/693)) ([4160786](https://github.com/TimSchoenle/TankoVault/commit/416078693655acd1cd55da5ea8d3e3c1c543790a))
* **db:** bump session epochs from host triggers and migrate tessera first ([#772](https://github.com/TimSchoenle/TankoVault/issues/772)) ([10c2993](https://github.com/TimSchoenle/TankoVault/commit/10c2993d6edec24ba6967298a43c283a8a75f32c))
* **dsr:** add an S3-compatible blob backend and one ledger object per erasure ([#756](https://github.com/TimSchoenle/TankoVault/issues/756)) ([72a1e26](https://github.com/TimSchoenle/TankoVault/commit/72a1e269a0e3e7f438d90e51a0f3c9c65d83fc6a))
* **dsr:** add data-subject-request engine crates ([#748](https://github.com/TimSchoenle/TankoVault/issues/748)) ([56df515](https://github.com/TimSchoenle/TankoVault/commit/56df5154008ef1f77d78150ed520dd1912dcc8c6))
* **frontend:** add app shell, cover card, tooltip, toast and alpha index to the kit ([#835](https://github.com/TimSchoenle/TankoVault/issues/835)) ([7491c68](https://github.com/TimSchoenle/TankoVault/commit/7491c68c1047559bc2bd9d43082c004df33a79c4))
* **frontend:** add menu, sheet, confirm, breadcrumbs and timeline to the kit ([#834](https://github.com/TimSchoenle/TankoVault/issues/834)) ([7c9e649](https://github.com/TimSchoenle/TankoVault/commit/7c9e649082943ecafb2f9a0fce0224623bc57c65))
* **frontend:** add meter, stat tile, page head, live, run ring and code block to the kit ([#833](https://github.com/TimSchoenle/TankoVault/issues/833)) ([81d3e9d](https://github.com/TimSchoenle/TankoVault/commit/81d3e9d5edee76e26b67efedbda102df5f4011aa))
* **frontend:** add switch, badge, avatar and pager to the kit with a /kit gallery ([#830](https://github.com/TimSchoenle/TankoVault/issues/830)) ([3d0e366](https://github.com/TimSchoenle/TankoVault/commit/3d0e366ea792baf529b056e878eb1b4c1b15a8bc))
* **frontend:** generate the inkstone token layer from one source and gate its contrast ([#829](https://github.com/TimSchoenle/TankoVault/issues/829)) ([818a0b7](https://github.com/TimSchoenle/TankoVault/commit/818a0b7731cca6f9e3897c13d91365f08e937c7b))
* **frontend:** hold the desktop DPoP key in Windows CNG ([#781](https://github.com/TimSchoenle/TankoVault/issues/781)) ([8104adc](https://github.com/TimSchoenle/TankoVault/commit/8104adc92ba5dd544ca15320a033109ab16d3104))
* **frontend:** read authorization from the token's claims ([#776](https://github.com/TimSchoenle/TankoVault/issues/776)) ([10a77cc](https://github.com/TimSchoenle/TankoVault/commit/10a77cce3fadccbfcd38d259f7cd726aa80e01ea))
* **frontend:** refresh the access token before a call and share it across tabs ([#770](https://github.com/TimSchoenle/TankoVault/issues/770)) ([5b10439](https://github.com/TimSchoenle/TankoVault/commit/5b10439596f0d239c47dfbe7cdef329706291ef7))
* **frontend:** sign requests with dpop proofs ([#773](https://github.com/TimSchoenle/TankoVault/issues/773)) ([3d763d0](https://github.com/TimSchoenle/TankoVault/commit/3d763d007c9f7a75284a03b1114f969326aa2705))
* **legal:** serve legal documents through terrace-legal ([#430](https://github.com/TimSchoenle/TankoVault/issues/430)) ([eb4338d](https://github.com/TimSchoenle/TankoVault/commit/eb4338d428c06a80f08bdc22e78e11628be0daf1))
* **matcher:** add normalization keys v2 and scorer v2 in shadow mode ([#851](https://github.com/TimSchoenle/TankoVault/issues/851)) ([72cecaa](https://github.com/TimSchoenle/TankoVault/commit/72cecaa2bc4996c42ac57e76de3898a73019b695))
* **matcher:** matching overhaul WP0–WP2 — replay harness, primary-title decisions, title rules ([#535](https://github.com/TimSchoenle/TankoVault/issues/535)) ([2ec30bf](https://github.com/TimSchoenle/TankoVault/commit/2ec30bf6ddf2fcdd16b0b073fe8e24897fda4cdb))
* **matcher:** matching overhaul WP3–WP8 — listing titles, verified enrichment, live timing, orphan cleanup, safe reverts ([#536](https://github.com/TimSchoenle/TankoVault/issues/536)) ([55d0933](https://github.com/TimSchoenle/TankoVault/commit/55d093398f86d7dbb13b521350380c38f93d41a8))
* **matcher:** resolve sweep merges by cluster and add deterministic repair splits ([#853](https://github.com/TimSchoenle/TankoVault/issues/853)) ([fcda73d](https://github.com/TimSchoenle/TankoVault/commit/fcda73dda4236fe9d8952c032339cf1dfd86dc1e))
* **matcher:** treat language as a hard block and honour path identity ([#849](https://github.com/TimSchoenle/TankoVault/issues/849)) ([ef95b6d](https://github.com/TimSchoenle/TankoVault/commit/ef95b6d701e933eedc408f47ef013120eb56a5db))
* **matcher:** use provider-published tracker ids as matching evidence ([#850](https://github.com/TimSchoenle/TankoVault/issues/850)) ([69d43c4](https://github.com/TimSchoenle/TankoVault/commit/69d43c4cdb4094d8794cc288f6b0044fd2705be1))
* **matching:** add the labelled eval gate and the first accuracy fixes ([#842](https://github.com/TimSchoenle/TankoVault/issues/842)) ([6cec294](https://github.com/TimSchoenle/TankoVault/commit/6cec2948a07bb1c6ecdff22365072a025e8a9e87))
* **matching:** record mapping provenance and make operator judgements durable ([#846](https://github.com/TimSchoenle/TankoVault/issues/846)) ([77a7a8e](https://github.com/TimSchoenle/TankoVault/commit/77a7a8ee46f25d85cf194a9373817e3fcd8e1162))
* **matching:** split contaminated series by source in capped, audited runs ([#848](https://github.com/TimSchoenle/TankoVault/issues/848)) ([132410d](https://github.com/TimSchoenle/TankoVault/commit/132410d9a4642b27cfb1d086c185b16c8de05284))
* **privacy:** deliver personal-data exports as encrypted zip volumes ([#753](https://github.com/TimSchoenle/TankoVault/issues/753)) ([77ed6b2](https://github.com/TimSchoenle/TankoVault/commit/77ed6b238ad317067b6646ac5f06d101651aa0cd))
* **privacy:** read restrictions from tabula's cache at the batch sites ([#865](https://github.com/TimSchoenle/TankoVault/issues/865)) ([823fc24](https://github.com/TimSchoenle/TankoVault/commit/823fc24f9f9f87e2337ab6d3d58f8c3a135de31d))
* **privacy:** run personal-data export on the DSR engine ([#749](https://github.com/TimSchoenle/TankoVault/issues/749)) ([e511d13](https://github.com/TimSchoenle/TankoVault/commit/e511d13a44376b1b83872ec7d6af43786d95408d))
* **privacy:** run the privacy engine on tabula 1.0 ([#863](https://github.com/TimSchoenle/TankoVault/issues/863)) ([a8cb8cc](https://github.com/TimSchoenle/TankoVault/commit/a8cb8ccecfa55553eee0b5c4225dcea70b6b9603))
* **privacy:** run the privacy service as a least-privilege database role ([#759](https://github.com/TimSchoenle/TankoVault/issues/759)) ([41e167a](https://github.com/TimSchoenle/TankoVault/commit/41e167a5207ac242039d0a6cb531b2096d33d471))
* **privacy:** serve exports through tabula-axum 1.2 ([#871](https://github.com/TimSchoenle/TankoVault/issues/871)) ([2b86dd6](https://github.com/TimSchoenle/TankoVault/commit/2b86dd69c43de9cb96fdcef8b9b0716ec70fceb0))
* **release:** read the Sentry organization and project from the release environment ([#621](https://github.com/TimSchoenle/TankoVault/issues/621)) ([de7ed4f](https://github.com/TimSchoenle/TankoVault/commit/de7ed4fc5c7cb52585ccd0f59672a49c3dff8103))
* run account erasure as a DSR job ([#755](https://github.com/TimSchoenle/TankoVault/issues/755)) ([3c18fd3](https://github.com/TimSchoenle/TankoVault/commit/3c18fd3d7655bf7c87f4a1a2e6e7369d14debeea))
* **tessera:** add one-call setup, MintRequest and a runnable axum example ([#807](https://github.com/TimSchoenle/TankoVault/issues/807)) ([ae4c187](https://github.com/TimSchoenle/TankoVault/commit/ae4c187eab370b2dcb328737f4cf3dea0a7ba3bf))
* **tessera:** let the host name its own session end reasons ([#809](https://github.com/TimSchoenle/TankoVault/issues/809)) ([e453a22](https://github.com/TimSchoenle/TankoVault/commit/e453a229176466757be81dc7a8351ad47549cbb2))
* **tessera:** ship background tasks, pruning on every backend and the token_type check ([#815](https://github.com/TimSchoenle/TankoVault/issues/815)) ([b1fbcbd](https://github.com/TimSchoenle/TankoVault/commit/b1fbcbd65b850936aef2158e1294102ba4ce5c16))
* update terrace to 0.10.0 and opt in to new nested feature ([#328](https://github.com/TimSchoenle/TankoVault/issues/328)) ([8623ed6](https://github.com/TimSchoenle/TankoVault/commit/8623ed6e00d508d550eee52fe275042cc93bd55f))
* update terrace to 0.11.0 ([#349](https://github.com/TimSchoenle/TankoVault/issues/349)) ([455d661](https://github.com/TimSchoenle/TankoVault/commit/455d6610d091264e7487c32389e0e866fe2cdf9b))


### Bug Fixes

* **adapters:** bound astro prop unwrapping depth ([#718](https://github.com/TimSchoenle/TankoVault/issues/718)) ([c8291d5](https://github.com/TimSchoenle/TankoVault/commit/c8291d51089d637ff564624f46cbeaed1d31ad01))
* **adapters:** drop prose novels from provider listings ([#335](https://github.com/TimSchoenle/TankoVault/issues/335)) ([113bd76](https://github.com/TimSchoenle/TankoVault/commit/113bd765eab34fc7f9a5493e3bdadc20b6b52ad1))
* **api:** accept only a same-host relative path for the adapter dry-run ([#707](https://github.com/TimSchoenle/TankoVault/issues/707)) ([62d150a](https://github.com/TimSchoenle/TankoVault/commit/62d150af96c5a30c6a85da172d2e1cd238df416a))
* **api:** answer a taken email at registration like a new one ([#709](https://github.com/TimSchoenle/TankoVault/issues/709)) ([7ea58cc](https://github.com/TimSchoenle/TankoVault/commit/7ea58ccb80d2163efa7cec6451006a0dbaa3a56b))
* **api:** cap permission grants at the caller's own set ([#697](https://github.com/TimSchoenle/TankoVault/issues/697)) ([c8ee0f2](https://github.com/TimSchoenle/TankoVault/commit/c8ee0f253c0a440c50c9d9ae1d14ff5fdf0a57b8))
* **api:** cap the audit log offset ([#708](https://github.com/TimSchoenle/TankoVault/issues/708)) ([f893862](https://github.com/TimSchoenle/TankoVault/commit/f8938627e7b1498c154aede4e47314bcdba0da07))
* **api:** end access tokens with the session that minted them ([#695](https://github.com/TimSchoenle/TankoVault/issues/695)) ([1e9616a](https://github.com/TimSchoenle/TankoVault/commit/1e9616a60346a2661b5bb1bd5f8318121560ed26))
* **api:** export subject data only for open privacy requests ([#706](https://github.com/TimSchoenle/TankoVault/issues/706)) ([1f9defb](https://github.com/TimSchoenle/TankoVault/commit/1f9defb209d7e8828cf77d57c9ffe4615aebe230))
* **api:** guard session revocation against the owner and outranking accounts ([#704](https://github.com/TimSchoenle/TankoVault/issues/704)) ([4d729fc](https://github.com/TimSchoenle/TankoVault/commit/4d729fcf761d002cb7f972b6fb6c1c618f8c9534))
* **api:** key the cached recommendation shelf on adult visibility ([#593](https://github.com/TimSchoenle/TankoVault/issues/593)) ([a81974b](https://github.com/TimSchoenle/TankoVault/commit/a81974bd88cdc092cc3a6cf8d5e4a48e90fdf552))
* **api:** let ticket-authenticated streams through the account wall ([#797](https://github.com/TimSchoenle/TankoVault/issues/797)) ([66d71f9](https://github.com/TimSchoenle/TankoVault/commit/66d71f984ae1fbe2c5b63b975cb3ef776ed43f36))
* **api:** lock credential checks after repeated failures per account ([#692](https://github.com/TimSchoenle/TankoVault/issues/692)) ([7934d5c](https://github.com/TimSchoenle/TankoVault/commit/7934d5c5d2abc03d8c063a1002f1032eeb2e961b))
* **api:** protect accounts, sessions and erasure records ([#754](https://github.com/TimSchoenle/TankoVault/issues/754)) ([f7202a7](https://github.com/TimSchoenle/TankoVault/commit/f7202a72a2d3da96764d0ff6911edce8b923f20d))
* **api:** refuse admin identity edits on accounts that outrank the caller ([#696](https://github.com/TimSchoenle/TankoVault/issues/696)) ([4e46d25](https://github.com/TimSchoenle/TankoVault/commit/4e46d2502d464e065e4dce9c5a7e6cb15be420e7))
* **api:** refuse erasure requests aimed at the owner or the last administrator ([#705](https://github.com/TimSchoenle/TankoVault/issues/705)) ([3b2624b](https://github.com/TimSchoenle/TankoVault/commit/3b2624b388916ecd427be0cd9b22569fd77d9f42))
* **api:** run the catalogue purge detached from the request ([#418](https://github.com/TimSchoenle/TankoVault/issues/418)) ([690acf4](https://github.com/TimSchoenle/TankoVault/commit/690acf4262e7f2923defb72229d4b45e369164e0))
* **api:** serve every source's chapters in one request ([#348](https://github.com/TimSchoenle/TankoVault/issues/348)) ([060c489](https://github.com/TimSchoenle/TankoVault/commit/060c489b42baa00d3057cec5c0542dc4d56a0793))
* **api:** stop email confirmation from issuing a session ([#691](https://github.com/TimSchoenle/TankoVault/issues/691)) ([0e08226](https://github.com/TimSchoenle/TankoVault/commit/0e082261a86587da96fb76201992153636b83a5a))
* **api:** stop publishing the domain scan run under the ScanRun schema ([#392](https://github.com/TimSchoenle/TankoVault/issues/392)) ([68d86ac](https://github.com/TimSchoenle/TankoVault/commit/68d86ac68eb04ed734a721462f2bd5247bdc830b))
* **auth:** claim dpop proofs in tessera's shared replay guard and add a redis guard ([#798](https://github.com/TimSchoenle/TankoVault/issues/798)) ([7929b6d](https://github.com/TimSchoenle/TankoVault/commit/7929b6d35285b140530cffd3c7cc1baeb6baa8d9))
* **auth:** degrade the revocation cache whenever the change feed stops ([#803](https://github.com/TimSchoenle/TankoVault/issues/803)) ([a9bbcc7](https://github.com/TimSchoenle/TankoVault/commit/a9bbcc7a86792448f9fbf1586daa150cb097d293))
* **auth:** draw the AES-GCM nonce whole from the CSPRNG ([#500](https://github.com/TimSchoenle/TankoVault/issues/500)) ([17f7f19](https://github.com/TimSchoenle/TankoVault/commit/17f7f19320bc3b88b98cd6834cc07b26c4b964ce))
* **bootstrap:** seed the admin before the api opens registration ([#720](https://github.com/TimSchoenle/TankoVault/issues/720)) ([247dbb1](https://github.com/TimSchoenle/TankoVault/commit/247dbb1519c4a393a4ff3ea3bfaf96bb9e308ad1))
* **bus:** bound the events stream and drop consumed events ([#449](https://github.com/TimSchoenle/TankoVault/issues/449)) ([f584acc](https://github.com/TimSchoenle/TankoVault/commit/f584acce3c7b5cfb892f44bb1fb516286c059fdf))
* close five defects found in the comment review ([#575](https://github.com/TimSchoenle/TankoVault/issues/575)) ([524f186](https://github.com/TimSchoenle/TankoVault/commit/524f186a3316394ee10ef41bcf8dc3ab930a9432))
* **config:** stop publishing defaulted sections' keys as required ([#613](https://github.com/TimSchoenle/TankoVault/issues/613)) ([d383e74](https://github.com/TimSchoenle/TankoVault/commit/d383e7423914176c5b04ee7e674bf2aaf6ae59ef))
* **console:** gate the instance lock retry re-export on windows ([#618](https://github.com/TimSchoenle/TankoVault/issues/618)) ([7ef548c](https://github.com/TimSchoenle/TankoVault/commit/7ef548c250f92bd96373e7a1a31d9076129eee14))
* **console:** reach every merge in the merges section ([#422](https://github.com/TimSchoenle/TankoVault/issues/422)) ([38b58d3](https://github.com/TimSchoenle/TankoVault/commit/38b58d31404c84a6e9d6908e2928ced9e0ade541))
* **console:** restart the desktop app after a windows update installs ([#617](https://github.com/TimSchoenle/TankoVault/issues/617)) ([101f53a](https://github.com/TimSchoenle/TankoVault/commit/101f53a5a42d23dfb5c61f38d91598860aa3dd48))
* correctly isolate config contracts on a per service level ([#351](https://github.com/TimSchoenle/TankoVault/issues/351)) ([22570cd](https://github.com/TimSchoenle/TankoVault/commit/22570cd3ece909b21b9f3f21a0e960945c7b774e))
* **db:** index every foreign key onto the catalogue ([#416](https://github.com/TimSchoenle/TankoVault/issues/416)) ([9402c0a](https://github.com/TimSchoenle/TankoVault/commit/9402c0a92d3c1454f32eae62c2ca4e0c77373c93))
* **db:** index the foreign keys parent deletes cascade through ([#417](https://github.com/TimSchoenle/TankoVault/issues/417)) ([0133653](https://github.com/TimSchoenle/TankoVault/commit/0133653533070e7afecba84697fbeaf9bb374c22))
* **db:** ingest a registered source into the series it is filed under ([#455](https://github.com/TimSchoenle/TankoVault/issues/455)) ([f686b3b](https://github.com/TimSchoenle/TankoVault/commit/f686b3b2be74b8ada30548f6944728cea0030b3c))
* **db:** lock series exclusively so migration 0060's backfill cannot deadlock ([#398](https://github.com/TimSchoenle/TankoVault/issues/398)) ([635560d](https://github.com/TimSchoenle/TankoVault/commit/635560da9b27c06c4f628ab6b659f0a4369faf02))
* **db:** match admin search wildcards literally ([#712](https://github.com/TimSchoenle/TankoVault/issues/712)) ([e3f1d35](https://github.com/TimSchoenle/TankoVault/commit/e3f1d350d30d0713fa0ababad733564dfb2a7582))
* **db:** refuse an expired email verification token on consume ([#710](https://github.com/TimSchoenle/TankoVault/issues/710)) ([a37ee2c](https://github.com/TimSchoenle/TankoVault/commit/a37ee2cb64bc80583cfa2f8d3c5fb8e44b8bc1b6))
* **db:** take migration 0060's table locks without a deadlock cycle ([#397](https://github.com/TimSchoenle/TankoVault/issues/397)) ([ea1451d](https://github.com/TimSchoenle/TankoVault/commit/ea1451da08369339f98f6a2b87a123f66d932db0))
* **deploy:** give each service its own nats user with subject permissions ([#723](https://github.com/TimSchoenle/TankoVault/issues/723)) ([b177a24](https://github.com/TimSchoenle/TankoVault/commit/b177a24197cf2d2431afb888c1e35b931d8d5e93))
* **deploy:** give trawl a redis of its own ([#701](https://github.com/TimSchoenle/TankoVault/issues/701)) ([a9a52b0](https://github.com/TimSchoenle/TankoVault/commit/a9a52b0c7aa5c439dffe7333b4ed364b889b5407))
* **deploy:** require the compose postgres password ([#721](https://github.com/TimSchoenle/TankoVault/issues/721)) ([1d54683](https://github.com/TimSchoenle/TankoVault/commit/1d54683ea535147092136fd5b8e2efe381b18569))
* **deps:** move the rust toolchain to 1.98.1 ([#395](https://github.com/TimSchoenle/TankoVault/issues/395)) ([83aad06](https://github.com/TimSchoenle/TankoVault/commit/83aad06482e0693e05e6c92e39b8f88fec3a8525))
* **deps:** update quinn-proto to 0.11.19 and quinn-udp to 0.5.16 ([#660](https://github.com/TimSchoenle/TankoVault/issues/660)) ([eb98a2d](https://github.com/TimSchoenle/TankoVault/commit/eb98a2d3345a3f4ab265d2aa7190a1e823808514))
* **deps:** update rust crate minisign-verify to 0.3 ([#453](https://github.com/TimSchoenle/TankoVault/issues/453)) ([458ba86](https://github.com/TimSchoenle/TankoVault/commit/458ba864d2bc5e5309607efff5f0ffd2acd4756b))
* **deps:** update rust crate progenitor-client to v0.15.0 ([#383](https://github.com/TimSchoenle/TankoVault/issues/383)) ([0046f51](https://github.com/TimSchoenle/TankoVault/commit/0046f511105640b019eff2bee626ad5e9b0d4dc5))
* **deps:** update rust crate terrace-legal-markdown to v0.3.1 ([#475](https://github.com/TimSchoenle/TankoVault/issues/475)) ([2ef4542](https://github.com/TimSchoenle/TankoVault/commit/2ef4542d810f6ef1fda3dfe0220d419fe02056c2))
* **deps:** update rust crate windows-registry to 0.100 ([#352](https://github.com/TimSchoenle/TankoVault/issues/352)) ([a0a8bbc](https://github.com/TimSchoenle/TankoVault/commit/a0a8bbcdfc9507e51bfbe4ba66d02dc418acbc1f))
* **deps:** update rust crate winsafe to 0.0.29 ([#338](https://github.com/TimSchoenle/TankoVault/issues/338)) ([dd67708](https://github.com/TimSchoenle/TankoVault/commit/dd67708e0076b5cf1294c0d2c558875f624bd20a))
* **deps:** update terrace-config and terrace-legal ([#487](https://github.com/TimSchoenle/TankoVault/issues/487)) ([2ccb989](https://github.com/TimSchoenle/TankoVault/commit/2ccb98905db2e3e2ceb391985c080396403519ff))
* **desktop:** reuse a verified staged installer instead of re-downloading it ([#730](https://github.com/TimSchoenle/TankoVault/issues/730)) ([8047769](https://github.com/TimSchoenle/TankoVault/commit/8047769b5043a84ea4ad982b8c7240d9b918f1be))
* **domain:** default to background export jobs over the in-memory export ([#767](https://github.com/TimSchoenle/TankoVault/issues/767)) ([66ce52a](https://github.com/TimSchoenle/TankoVault/commit/66ce52ac0056a3073c540a870cc70ae2ad6d9af3))
* **frontend:** bind owed sign-outs to their record and gate peer tokens on them ([#786](https://github.com/TimSchoenle/TankoVault/issues/786)) ([4a9259e](https://github.com/TimSchoenle/TankoVault/commit/4a9259ee3cb987564676d40580ad981969860747))
* **frontend:** make the inkstone kit legible in every theme and own its classes ([#828](https://github.com/TimSchoenle/TankoVault/issues/828)) ([0740dea](https://github.com/TimSchoenle/TankoVault/commit/0740dea8c3d7a37bac64602b054f7a75fc26c4b1))
* **frontend:** renew a stale access token and retry once in the client hook ([#874](https://github.com/TimSchoenle/TankoVault/issues/874)) ([950021a](https://github.com/TimSchoenle/TankoVault/commit/950021a1cd28cf9d132a5897847f02110fc952e1))
* **frontend:** replay step-up actions in the scope that owns the gate ([#764](https://github.com/TimSchoenle/TankoVault/issues/764)) ([2eac31b](https://github.com/TimSchoenle/TankoVault/commit/2eac31bfaec9c6d292070ef5709cfd68f3bf5d74))
* **frontend:** send strict-transport-security on every response ([#703](https://github.com/TimSchoenle/TankoVault/issues/703)) ([b6f60bf](https://github.com/TimSchoenle/TankoVault/commit/b6f60bf719da856d740fcaa0ce144adec528253e))
* **matcher:** cap v2 id conflicts and keep soft conflicts in review ([#859](https://github.com/TimSchoenle/TankoVault/issues/859)) ([2a7aa6a](https://github.com/TimSchoenle/TankoVault/commit/2a7aa6afd5625969eb91528c0b70ccf345d7c0e8))
* **matcher:** stop v2 withdrawing same-work pairs on noisy credits and reworded titles ([#857](https://github.com/TimSchoenle/TankoVault/issues/857)) ([7daeb09](https://github.com/TimSchoenle/TankoVault/commit/7daeb09a71c6b0f310259ebdf78a622c8c84889d))
* **matching:** journal sweep merges in the merge transaction ([#856](https://github.com/TimSchoenle/TankoVault/issues/856)) ([79840d3](https://github.com/TimSchoenle/TankoVault/commit/79840d314ae13d7c22beab544e54ae0f15f55074))
* **notifier:** flatten and cap the alert email subject ([#717](https://github.com/TimSchoenle/TankoVault/issues/717)) ([39803e4](https://github.com/TimSchoenle/TankoVault/commit/39803e415702dab4aac1258d5ef8f999eb1bdf50))
* **notifier:** refuse webhook redirects and fail startup if the client cannot build ([#716](https://github.com/TimSchoenle/TankoVault/issues/716)) ([188f461](https://github.com/TimSchoenle/TankoVault/commit/188f461a9189e458c28f8813fe55d4821541bee7))
* **render:** default chromium to its sandbox ([#698](https://github.com/TimSchoenle/TankoVault/issues/698)) ([17f7154](https://github.com/TimSchoenle/TankoVault/commit/17f71545ef9cebb83fd682ef5c9347937dd21d85))
* **render:** switch off webrtc and dns prefetch in the browser ([#700](https://github.com/TimSchoenle/TankoVault/issues/700)) ([288f199](https://github.com/TimSchoenle/TankoVault/commit/288f199e2c605c1c737409a0f15a3c921bf00816))
* security and performance audit, phases 0 and 1 ([#562](https://github.com/TimSchoenle/TankoVault/issues/562)) ([d87f22c](https://github.com/TimSchoenle/TankoVault/commit/d87f22cbe907353ff0b764165f7f63995ec031d3))
* **solver:** cap solver and render response bodies at the fetch body limit ([#715](https://github.com/TimSchoenle/TankoVault/issues/715)) ([0a9ced5](https://github.com/TimSchoenle/TankoVault/commit/0a9ced57463b87c2e73aec1c4ae8eec1142b5761))
* **solver:** discard trawl solves that landed on a refused address ([#699](https://github.com/TimSchoenle/TankoVault/issues/699)) ([51a5f4f](https://github.com/TimSchoenle/TankoVault/commit/51a5f4f54602153c29f633aa20e63de220124de6))
* **sync:** bind sealed tracker tokens to their user and provider ([#713](https://github.com/TimSchoenle/TankoVault/issues/713)) ([3c2f0fa](https://github.com/TimSchoenle/TankoVault/commit/3c2f0fadb2f22a5f77b3f6a1a3efb6887801ab43))
* **sync:** cap anilist response bodies and truncate quoted error bodies ([#714](https://github.com/TimSchoenle/TankoVault/issues/714)) ([d288c74](https://github.com/TimSchoenle/TankoVault/commit/d288c7497b86e513983d5b5edf07c3bd68086ae9))
* **sync:** keep every series linked to one remote entry in step ([#329](https://github.com/TimSchoenle/TankoVault/issues/329)) ([43856e3](https://github.com/TimSchoenle/TankoVault/commit/43856e3f318151c798029e4c70ac9d2a8745f7c9))
* **web:** replay step-up actions in the scope that owns the gate ([2eac31b](https://github.com/TimSchoenle/TankoVault/commit/2eac31bfaec9c6d292070ef5709cfd68f3bf5d74))
* **xtask:** key prune-chapters on the composite chapter key ([#391](https://github.com/TimSchoenle/TankoVault/issues/391)) ([053da06](https://github.com/TimSchoenle/TankoVault/commit/053da0652e80701f88db469b6bb012371e74fa4e))


### Performance Improvements

* bound privacy service memory during exports ([#766](https://github.com/TimSchoenle/TankoVault/issues/766)) ([a39db3c](https://github.com/TimSchoenle/TankoVault/commit/a39db3c64d1e0d8f8f1d4fee58b0e66751d6b580))
* bound query lifetime, stop Home refetch bursts, fix admin aggregates ([#390](https://github.com/TimSchoenle/TankoVault/issues/390)) ([c635dbb](https://github.com/TimSchoenle/TankoVault/commit/c635dbb38cf77f9308d9b2e09aa22321aa517343))


### Code Refactoring

* **api:** admit tokens through tessera-tower's authenticator ([#806](https://github.com/TimSchoenle/TankoVault/issues/806)) ([f5ecee1](https://github.com/TimSchoenle/TankoVault/commit/f5ecee17b25d0ea8b866e352a9745975f23b0204))
* **api:** end and list sessions only through tessera ([#804](https://github.com/TimSchoenle/TankoVault/issues/804)) ([c336ccc](https://github.com/TimSchoenle/TankoVault/commit/c336cccffc08026d840c5bd993bad32b603bf8b4))
* **api:** settle unvouched tokens through tessera's confirm ([#805](https://github.com/TimSchoenle/TankoVault/issues/805)) ([57ea636](https://github.com/TimSchoenle/TankoVault/commit/57ea636ff1c53b8dc593ec1a61be68e557632f94))
* **console:** standardize tables, chips, hints and filters on inkstone-ui ([#702](https://github.com/TimSchoenle/TankoVault/issues/702)) ([37e7a37](https://github.com/TimSchoenle/TankoVault/commit/37e7a37462ac97773cc4fbb7a27dc75a36063351))
* **contracts:** type internal service bodies and route paths ([#743](https://github.com/TimSchoenle/TankoVault/issues/743)) ([fd6fd6a](https://github.com/TimSchoenle/TankoVault/commit/fd6fd6a1853ae3ed60ff836e4b2a42920dc9e339))
* **frontend:** hold every component to 250 lines and split the long ones ([#571](https://github.com/TimSchoenle/TankoVault/issues/571)) ([2ad0d04](https://github.com/TimSchoenle/TankoVault/commit/2ad0d0416a3ffa8d87a8b184527ca8b04bf09a2e))
* **frontend:** move on-scale inline styles onto ik-* utilities ([#831](https://github.com/TimSchoenle/TankoVault/issues/831)) ([e88ef16](https://github.com/TimSchoenle/TankoVault/commit/e88ef166f6c5ecb1e2244110b6204af0cfbe91a5))
* **workspace:** split the oversized modules and functions by concern ([#570](https://github.com/TimSchoenle/TankoVault/issues/570)) ([39fe3ea](https://github.com/TimSchoenle/TankoVault/commit/39fe3eaeef026ae6f5d21ab82fdbba1fb35a21ce))


### Build System

* **deps:** clear the stale skip and two advisories that do not apply ([#643](https://github.com/TimSchoenle/TankoVault/issues/643)) ([8b37d7f](https://github.com/TimSchoenle/TankoVault/commit/8b37d7fb724ce891c33a6345c5f15b13ae3169df))
* **deps:** group webauthn crates in renovate ([#634](https://github.com/TimSchoenle/TankoVault/issues/634)) ([ee904a8](https://github.com/TimSchoenle/TankoVault/commit/ee904a804c03c401d991fe5b9c38f5ab5cd17cdf))
* **deps:** re-review the rsa and crypto-bigint advisory ignores ([#722](https://github.com/TimSchoenle/TankoVault/issues/722)) ([4ac3948](https://github.com/TimSchoenle/TankoVault/commit/4ac394812f9270dc58e1b11bdcffdc119949e8c3))
* **deps:** update terrace-config to v0.13.0 and terrace-legal to v0.3.0 ([#435](https://github.com/TimSchoenle/TankoVault/issues/435)) ([f374d84](https://github.com/TimSchoenle/TankoVault/commit/f374d84dc8504d850c802e1f9164fd5b9de369e5))
* **docker:** move wasm-chef to trixie for wasm-bindgen 0.2.130 ([#678](https://github.com/TimSchoenle/TankoVault/issues/678)) ([f5c7530](https://github.com/TimSchoenle/TankoVault/commit/f5c7530c7fb58281bd03c6626dd78ed348bdbc79))
* **renovate:** let rust-version follow the toolchain via rust-application ([#545](https://github.com/TimSchoenle/TankoVault/issues/545)) ([a8b5c53](https://github.com/TimSchoenle/TankoVault/commit/a8b5c53b636fb7583d62247c97c25440f9104f72))


### Dependencies

* **deps:** lock file maintenance ([#321](https://github.com/TimSchoenle/TankoVault/issues/321)) ([52a4a51](https://github.com/TimSchoenle/TankoVault/commit/52a4a51dad36a03fa49e47cc3025366f1aa63c5f))
* **deps:** lock file maintenance ([#472](https://github.com/TimSchoenle/TankoVault/issues/472)) ([cca15ce](https://github.com/TimSchoenle/TankoVault/commit/cca15ce022e5675a1e575aefa857acf7daf7f6a5))
* **deps:** pin dependencies ([#751](https://github.com/TimSchoenle/TankoVault/issues/751)) ([c2bf31e](https://github.com/TimSchoenle/TankoVault/commit/c2bf31e61b4cc6ced22bbb495c639a9c40f86496))
* **deps:** pin dependencies ([#787](https://github.com/TimSchoenle/TankoVault/issues/787)) ([990b711](https://github.com/TimSchoenle/TankoVault/commit/990b7112a10c2fca5854d5aa07bccac402ae8f16))
* **deps:** pin rust crate zip to =9.9.0 ([#760](https://github.com/TimSchoenle/TankoVault/issues/760)) ([ceb2287](https://github.com/TimSchoenle/TankoVault/commit/ceb2287e0c946533bd9eae0f8db7b51c2d99150a))
* **deps:** update debian:13-slim docker digest to 62bd423 ([#550](https://github.com/TimSchoenle/TankoVault/issues/550)) ([4618d72](https://github.com/TimSchoenle/TankoVault/commit/4618d729a0963b556af1069814a7b7be8512cd40))
* **deps:** update debian:13-slim docker digest to 8aa5a7b ([#737](https://github.com/TimSchoenle/TankoVault/issues/737)) ([0059ba5](https://github.com/TimSchoenle/TankoVault/commit/0059ba58ad31db70150a8b2618c25a7031eb9b1b))
* **deps:** update debian:13-slim docker digest to a72b443 ([#624](https://github.com/TimSchoenle/TankoVault/issues/624)) ([4eae3a1](https://github.com/TimSchoenle/TankoVault/commit/4eae3a1df73c67d7cdcb88a019a28ddcae331dcd))
* **deps:** update debian:13-slim docker digest to f6b08b0 ([#594](https://github.com/TimSchoenle/TankoVault/issues/594)) ([c49e3a7](https://github.com/TimSchoenle/TankoVault/commit/c49e3a7aad7601444839dc31a87083d42c692148))
* **deps:** update docker/dockerfile:1 docker digest to 572cebb ([#731](https://github.com/TimSchoenle/TankoVault/issues/731)) ([707bfea](https://github.com/TimSchoenle/TankoVault/commit/707bfea106e0835507f9456cde94c310fcfcd853))
* **deps:** update lukemathwalker/cargo-chef docker tag to latest-rust-1.100.1-alpine ([#775](https://github.com/TimSchoenle/TankoVault/issues/775)) ([f2c5a81](https://github.com/TimSchoenle/TankoVault/commit/f2c5a81c8ef0eef11ea4cb8a8376926c68543de0))
* **deps:** update lukemathwalker/cargo-chef docker tag to latest-rust-1.99.1-alpine ([#539](https://github.com/TimSchoenle/TankoVault/issues/539)) ([aec2bea](https://github.com/TimSchoenle/TankoVault/commit/aec2bea4b2d691aa26fcecdc55b6d7f3db459924))
* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.99.1-alpine docker digest to 000cac9 ([#614](https://github.com/TimSchoenle/TankoVault/issues/614)) ([15358ce](https://github.com/TimSchoenle/TankoVault/commit/15358cebc8140641057ac6de5e62f02c82552c8e))
* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.99.1-alpine docker digest to 2c27e67 ([#551](https://github.com/TimSchoenle/TankoVault/issues/551)) ([5019d8f](https://github.com/TimSchoenle/TankoVault/commit/5019d8f2258af107d0d5d4703d8af02e5a54641d))
* **deps:** update metrics ([#811](https://github.com/TimSchoenle/TankoVault/issues/811)) ([a256502](https://github.com/TimSchoenle/TankoVault/commit/a2565023f8a4c843963e3f52b812ad5d9bc91a67))
* **deps:** update nats:2-alpine docker digest to 2ae57df ([#528](https://github.com/TimSchoenle/TankoVault/issues/528)) ([2a4f96c](https://github.com/TimSchoenle/TankoVault/commit/2a4f96cd9d22b7adf6c5c7910c79ffdf3120a0a3))
* **deps:** update nats:2-alpine docker digest to 558394a ([#662](https://github.com/TimSchoenle/TankoVault/issues/662)) ([80f4225](https://github.com/TimSchoenle/TankoVault/commit/80f422589fbf97b17a971ee3b2c199c73367ec41))
* **deps:** update nats:2-alpine docker digest to 7ae34c2 ([#552](https://github.com/TimSchoenle/TankoVault/issues/552)) ([01c6705](https://github.com/TimSchoenle/TankoVault/commit/01c67050ba776d75dd4ad65b5d27ad1b1fd9a8f3))
* **deps:** update nats:2-alpine docker digest to 823e7f1 ([#595](https://github.com/TimSchoenle/TankoVault/issues/595)) ([c827ab0](https://github.com/TimSchoenle/TankoVault/commit/c827ab081f1d4ddfb15aeafcfef7cf0bdadc47fe))
* **deps:** update nats:2-alpine docker digest to afae2fd ([#626](https://github.com/TimSchoenle/TankoVault/issues/626)) ([cc54fe1](https://github.com/TimSchoenle/TankoVault/commit/cc54fe15ed589da3aa22ed8087094b477ef64645))
* **deps:** update redis:8-alpine docker digest to 0bf6577 ([#553](https://github.com/TimSchoenle/TankoVault/issues/553)) ([ea9a545](https://github.com/TimSchoenle/TankoVault/commit/ea9a5452a131edf745af28fc4546778cc11fe8b1))
* **deps:** update redis:8-alpine docker digest to 21090af ([#597](https://github.com/TimSchoenle/TankoVault/issues/597)) ([447dd03](https://github.com/TimSchoenle/TankoVault/commit/447dd03353f3737bcdff10c78a11c6acc0f444a6))
* **deps:** update redis:8-alpine docker digest to 5af8010 ([#738](https://github.com/TimSchoenle/TankoVault/issues/738)) ([4845a55](https://github.com/TimSchoenle/TankoVault/commit/4845a55cdade7b9c242beb951dba1b5c3bd44578))
* **deps:** update redis:8-alpine docker digest to 71885d8 ([#627](https://github.com/TimSchoenle/TankoVault/issues/627)) ([7f9f167](https://github.com/TimSchoenle/TankoVault/commit/7f9f167a490b9d53b95c99517fa66022288fea86))
* **deps:** update redis:8-alpine docker digest to 7958cfb ([#663](https://github.com/TimSchoenle/TankoVault/issues/663)) ([22c336e](https://github.com/TimSchoenle/TankoVault/commit/22c336e3cfc93a266f0da80afc0e92a3a53fee3d))
* **deps:** update rust crate anyhow to v1.0.105 ([#736](https://github.com/TimSchoenle/TankoVault/issues/736)) ([34bab70](https://github.com/TimSchoenle/TankoVault/commit/34bab705d59b92b3b0f256b38a3316979881b80c))
* **deps:** update rust crate arc-swap to v1.9.3 ([#543](https://github.com/TimSchoenle/TankoVault/issues/543)) ([e8ac45c](https://github.com/TimSchoenle/TankoVault/commit/e8ac45c874b1ed5cf8edb395983802e73f3098de))
* **deps:** update rust crate arc-swap to v1.9.4 ([#646](https://github.com/TimSchoenle/TankoVault/issues/646)) ([a81d8f9](https://github.com/TimSchoenle/TankoVault/commit/a81d8f9f40b38b4a29b0144626613f6876507617))
* **deps:** update rust crate arc-swap to v1.9.5 ([#667](https://github.com/TimSchoenle/TankoVault/issues/667)) ([f964eaa](https://github.com/TimSchoenle/TankoVault/commit/f964eaa95a89b04de8c4271066a1d40a6159fae0))
* **deps:** update rust crate async-nats to 0.52 ([#600](https://github.com/TimSchoenle/TankoVault/issues/600)) ([48cb722](https://github.com/TimSchoenle/TankoVault/commit/48cb7226edcd0b33f960a29dfe8dc4c8d0820ca2))
* **deps:** update rust crate async-nats to 0.53 ([#686](https://github.com/TimSchoenle/TankoVault/issues/686)) ([fa91dfd](https://github.com/TimSchoenle/TankoVault/commit/fa91dfdc85cb8736b65655b589da6740d17822ae))
* **deps:** update rust crate chrono to v0.4.46 ([#873](https://github.com/TimSchoenle/TankoVault/issues/873)) ([5446208](https://github.com/TimSchoenle/TankoVault/commit/5446208fe539acc40067a2ef5cb350a8bc1e9827))
* **deps:** update rust crate csp-shell to csp-shell-v0.2.1 ([#549](https://github.com/TimSchoenle/TankoVault/issues/549)) ([90113c5](https://github.com/TimSchoenle/TankoVault/commit/90113c52e1fc9c051d6888e5e421d9a244415b96))
* **deps:** update rust crate flate2 to v1.1.11 ([#636](https://github.com/TimSchoenle/TankoVault/issues/636)) ([8d92aaf](https://github.com/TimSchoenle/TankoVault/commit/8d92aaf121831a7f81c17ba962fa0a6a3f72450c))
* **deps:** update rust crate getrandom to 0.4 ([#790](https://github.com/TimSchoenle/TankoVault/issues/790)) ([85d72ae](https://github.com/TimSchoenle/TankoVault/commit/85d72aebf9f3382a146942ca315d99e1f7a08351))
* **deps:** update rust crate gloo-net to 0.8 ([#671](https://github.com/TimSchoenle/TankoVault/issues/671)) ([9814bba](https://github.com/TimSchoenle/TankoVault/commit/9814bba9ee0147c02bdff2b9e14197bfb7f6eb56))
* **deps:** update rust crate gloo-timers to v0.4.1 ([#668](https://github.com/TimSchoenle/TankoVault/issues/668)) ([d0710d8](https://github.com/TimSchoenle/TankoVault/commit/d0710d82014a7625331c83cd975c452e8da3235f))
* **deps:** update rust crate http to v1.6.0 ([#812](https://github.com/TimSchoenle/TankoVault/issues/812)) ([4850138](https://github.com/TimSchoenle/TankoVault/commit/48501386b642b7653a45d2592139b712809e11f8))
* **deps:** update rust crate lettre to v0.11.25 ([#818](https://github.com/TimSchoenle/TankoVault/issues/818)) ([a3b887e](https://github.com/TimSchoenle/TankoVault/commit/a3b887e6bd2840f5a153484e39f189705e37e9a5))
* **deps:** update rust crate notify-rust to v4.19.0 ([#650](https://github.com/TimSchoenle/TankoVault/issues/650)) ([c3c55e1](https://github.com/TimSchoenle/TankoVault/commit/c3c55e1044ed55bc3c61a95c71db74697be18080))
* **deps:** update rust crate open to v5.4.5 ([#554](https://github.com/TimSchoenle/TankoVault/issues/554)) ([7fe089b](https://github.com/TimSchoenle/TankoVault/commit/7fe089b59ee81668e742d1bbf1620d557aca762e))
* **deps:** update rust crate progenitor-client to v0.16.0 ([#651](https://github.com/TimSchoenle/TankoVault/issues/651)) ([d7887ca](https://github.com/TimSchoenle/TankoVault/commit/d7887ca8a37e31e0d810ba873927dd16296881e3))
* **deps:** update rust crate progenitor-client to v0.16.1 ([#675](https://github.com/TimSchoenle/TankoVault/issues/675)) ([1250be6](https://github.com/TimSchoenle/TankoVault/commit/1250be6c2f22284744ab43f2d4f692f4ee75c51d))
* **deps:** update rust crate progenitor-client to v0.17.0 ([#687](https://github.com/TimSchoenle/TankoVault/issues/687)) ([812356d](https://github.com/TimSchoenle/TankoVault/commit/812356d500d3d3c380863eea35e57ac08e03aaa8))
* **deps:** update rust crate progenitor-client to v0.17.1 ([#836](https://github.com/TimSchoenle/TankoVault/issues/836)) ([a7c7ac6](https://github.com/TimSchoenle/TankoVault/commit/a7c7ac6da1b03870d1a4b83fce43bd063e9a424c))
* **deps:** update rust crate progenitor-impl to 0.16.0 ([#672](https://github.com/TimSchoenle/TankoVault/issues/672)) ([0ddf808](https://github.com/TimSchoenle/TankoVault/commit/0ddf808da45c43a02ddb729db340145383347110))
* **deps:** update rust crate progenitor-impl to 0.17.0 ([#689](https://github.com/TimSchoenle/TankoVault/issues/689)) ([9893bf6](https://github.com/TimSchoenle/TankoVault/commit/9893bf6ea97c575f0d6be01e9dfafd115f8930c0))
* **deps:** update rust crate progenitor-impl to v0.17.1 ([#837](https://github.com/TimSchoenle/TankoVault/issues/837)) ([3c7eff6](https://github.com/TimSchoenle/TankoVault/commit/3c7eff6e01d8edf433a8b825c0c1108977b0d45b))
* **deps:** update rust crate proptest to v1.12.0 ([#521](https://github.com/TimSchoenle/TankoVault/issues/521)) ([3371b3d](https://github.com/TimSchoenle/TankoVault/commit/3371b3d8d3fd852fed06ea1ef3cec86616abb4c5))
* **deps:** update rust crate qrcode to 0.15 ([#690](https://github.com/TimSchoenle/TankoVault/issues/690)) ([74a772b](https://github.com/TimSchoenle/TankoVault/commit/74a772be94c3c44079713aeaed220782e656b55f))
* **deps:** update rust crate rand to v0.10.4 ([#669](https://github.com/TimSchoenle/TankoVault/issues/669)) ([0005c08](https://github.com/TimSchoenle/TankoVault/commit/0005c082290287b026a5e1c8d17cda4355906a10))
* **deps:** update rust crate rfd to 0.18 ([#673](https://github.com/TimSchoenle/TankoVault/issues/673)) ([f6732d0](https://github.com/TimSchoenle/TankoVault/commit/f6732d069c21499457d33be17a4ebae5f58dfe8e))
* **deps:** update rust crate rustls to v0.23.46 [security] ([#522](https://github.com/TimSchoenle/TankoVault/issues/522)) ([058ce1f](https://github.com/TimSchoenle/TankoVault/commit/058ce1f67e80a8cabee5e8fea975fea208b97b99))
* **deps:** update rust crate rustls to v0.23.47 ([#819](https://github.com/TimSchoenle/TankoVault/issues/819)) ([cef5aea](https://github.com/TimSchoenle/TankoVault/commit/cef5aeaf15364c3da99301243e1d4dd36d5edbcb))
* **deps:** update rust crate scraper to 0.29 ([#555](https://github.com/TimSchoenle/TankoVault/issues/555)) ([3c868a7](https://github.com/TimSchoenle/TankoVault/commit/3c868a7daf49dc6b15f3f0fc21837680387e9777))
* **deps:** update rust crate sentry to v0.49.5 ([#599](https://github.com/TimSchoenle/TankoVault/issues/599)) ([bddd894](https://github.com/TimSchoenle/TankoVault/commit/bddd894ed63a59a7446e161c5b7e6836b9cb5f20))
* **deps:** update rust crate serde to v1.0.230 ([#843](https://github.com/TimSchoenle/TankoVault/issues/843)) ([0059193](https://github.com/TimSchoenle/TankoVault/commit/00591938cdfaef8d1e8df163e3d0251dd73d3e18))
* **deps:** update rust crate serde_json to v1.0.152 ([#520](https://github.com/TimSchoenle/TankoVault/issues/520)) ([1346556](https://github.com/TimSchoenle/TankoVault/commit/13465561a378914ca2ab5994b73994604a7e2505))
* **deps:** update rust crate serde_json to v1.0.154 ([#523](https://github.com/TimSchoenle/TankoVault/issues/523)) ([bb97e1e](https://github.com/TimSchoenle/TankoVault/commit/bb97e1ec062d8f08dec05328d12b5566be37fb89))
* **deps:** update rust crate serde_json to v1.0.157 [security] ([#825](https://github.com/TimSchoenle/TankoVault/issues/825)) ([b708550](https://github.com/TimSchoenle/TankoVault/commit/b708550300b815492ee298cb2cbff55033ad9076))
* **deps:** update rust crate sha2 to v0.11.1 ([#529](https://github.com/TimSchoenle/TankoVault/issues/529)) ([07dccf4](https://github.com/TimSchoenle/TankoVault/commit/07dccf4d8c8b9687c64f8a236eef1de685971bdb))
* **deps:** update rust crate sha2 to v0.11.2 ([#742](https://github.com/TimSchoenle/TankoVault/issues/742)) ([b75f99d](https://github.com/TimSchoenle/TankoVault/commit/b75f99d3e6e585f04fe94b75f4e91df92f997797))
* **deps:** update rust crate sha2 to v0.11.3 ([#789](https://github.com/TimSchoenle/TankoVault/issues/789)) ([d73cb2f](https://github.com/TimSchoenle/TankoVault/commit/d73cb2f7cb9ac042fd3f84d091883e63aa1be913))
* **deps:** update rust crate syn to v3.0.10 ([#670](https://github.com/TimSchoenle/TankoVault/issues/670)) ([8b38412](https://github.com/TimSchoenle/TankoVault/commit/8b38412ae36abb5de6862bf2c9ba898b4aec6472))
* **deps:** update rust crate syn to v3.0.7 ([#519](https://github.com/TimSchoenle/TankoVault/issues/519)) ([7d5d9aa](https://github.com/TimSchoenle/TankoVault/commit/7d5d9aa0f61407a2e3e7f9db0121a5000b3e4c39))
* **deps:** update rust crate syn to v3.0.8 ([#524](https://github.com/TimSchoenle/TankoVault/issues/524)) ([d346b5f](https://github.com/TimSchoenle/TankoVault/commit/d346b5f678973a1946e4ea6c151e01def5f02fa9))
* **deps:** update rust crate syn to v3.0.9 ([#526](https://github.com/TimSchoenle/TankoVault/issues/526)) ([fa1c9d1](https://github.com/TimSchoenle/TankoVault/commit/fa1c9d1d39f26a28044833a06c794aacef61f980))
* **deps:** update rust crate terrace-config to v0.15.2 ([#540](https://github.com/TimSchoenle/TankoVault/issues/540)) ([2e46b1c](https://github.com/TimSchoenle/TankoVault/commit/2e46b1ccdc2180fb10d5ac5648967b157ac49ce6))
* **deps:** update rust crate terrace-config to v0.18.2 ([#685](https://github.com/TimSchoenle/TankoVault/issues/685)) ([161480f](https://github.com/TimSchoenle/TankoVault/commit/161480fb9b8310f62ce354932bc0bf3c30d804e4))
* **deps:** update rust crate tokio to v1.53.3 ([#531](https://github.com/TimSchoenle/TankoVault/issues/531)) ([a1896e5](https://github.com/TimSchoenle/TankoVault/commit/a1896e5b28ba87f9582c592414fafd13351bab3c))
* **deps:** update rust crate tokio to v1.54.1 ([#556](https://github.com/TimSchoenle/TankoVault/issues/556)) ([3dfa15f](https://github.com/TimSchoenle/TankoVault/commit/3dfa15f614faa8d6c9a8dbd930ceadf512fa964c))
* **deps:** update rust crate tokio-util to v0.7.20 ([#513](https://github.com/TimSchoenle/TankoVault/issues/513)) ([d08d2d8](https://github.com/TimSchoenle/TankoVault/commit/d08d2d83ccb508f9ded830a900d093d6ceeba175))
* **deps:** update rust crate url to v2.5.9 [security] ([#682](https://github.com/TimSchoenle/TankoVault/issues/682)) ([f3db7d9](https://github.com/TimSchoenle/TankoVault/commit/f3db7d950691d01306596b8ef4ca39b8ea92f300))
* **deps:** update rust crate uuid to v1.28.0 ([#518](https://github.com/TimSchoenle/TankoVault/issues/518)) ([7a8ea5b](https://github.com/TimSchoenle/TankoVault/commit/7a8ea5b5d74997c94bbf4867472cc357a008d70a))
* **deps:** update rust crate uuid to v1.29.0 ([#589](https://github.com/TimSchoenle/TankoVault/issues/589)) ([a8bdab9](https://github.com/TimSchoenle/TankoVault/commit/a8bdab9d3d1a0f694b4caf9b28e8507a35c724c7))
* **deps:** update rust crate uuid to v1.29.1 ([#637](https://github.com/TimSchoenle/TankoVault/issues/637)) ([be759bc](https://github.com/TimSchoenle/TankoVault/commit/be759bc754a01f3769c0513a371fb71d62b8f9b2))
* **deps:** update rust crate uuid to v1.29.2 ([#647](https://github.com/TimSchoenle/TankoVault/issues/647)) ([1a93957](https://github.com/TimSchoenle/TankoVault/commit/1a939571fbb971c9ea2f9f16cf993946d05151e8))
* **deps:** update rust crate windows to 0.101 ([#794](https://github.com/TimSchoenle/TankoVault/issues/794)) ([9b6b6a6](https://github.com/TimSchoenle/TankoVault/commit/9b6b6a6fa4e4a2f1db21555cf140cdcfe92cdf3f))
* **deps:** update rust crate windows-registry to 0.101 ([#795](https://github.com/TimSchoenle/TankoVault/issues/795)) ([b368982](https://github.com/TimSchoenle/TankoVault/commit/b368982fe27fcbafeff2121cb7eb073e72732383))
* **deps:** update rust docker tag to v1.100.1 ([#752](https://github.com/TimSchoenle/TankoVault/issues/752)) ([4c37af5](https://github.com/TimSchoenle/TankoVault/commit/4c37af5e78d429e25b4332a8a794fd2a44ae7e91))
* **deps:** update rust docker tag to v1.99 ([#547](https://github.com/TimSchoenle/TankoVault/issues/547)) ([8e5a96a](https://github.com/TimSchoenle/TankoVault/commit/8e5a96a7e0bfd83ace52ad1777110369311a9a14))
* **deps:** update rust to v1.100.1 ([#740](https://github.com/TimSchoenle/TankoVault/issues/740)) ([811a87f](https://github.com/TimSchoenle/TankoVault/commit/811a87f8f20841feeadcb41a904051e19a979305))
* **deps:** update rust to v1.99.1 ([#533](https://github.com/TimSchoenle/TankoVault/issues/533)) ([d79ef0e](https://github.com/TimSchoenle/TankoVault/commit/d79ef0efbf679ae96277d1a8aa0d7e72e25f6a5f))
* **deps:** update rust toolchain (minor) ([#674](https://github.com/TimSchoenle/TankoVault/issues/674)) ([8b8ae06](https://github.com/TimSchoenle/TankoVault/commit/8b8ae065dbdffe492d73c9bf1e34c3dd9fb1001d))
* **deps:** update rust:1.100.0-trixie docker digest to e840680 ([#732](https://github.com/TimSchoenle/TankoVault/issues/732)) ([9ea709c](https://github.com/TimSchoenle/TankoVault/commit/9ea709c2df3a8d425375c08b3d45cb41b91e123e))
* **deps:** update rust:1.100.1-trixie docker digest to 6dcfb31 ([#788](https://github.com/TimSchoenle/TankoVault/issues/788)) ([b8db0ea](https://github.com/TimSchoenle/TankoVault/commit/b8db0ea484b5d3b878d2a364abd669e383859ae0))
* **deps:** update rust:1.100.1-trixie docker digest to 81a87d0 ([#813](https://github.com/TimSchoenle/TankoVault/issues/813)) ([7a60569](https://github.com/TimSchoenle/TankoVault/commit/7a6056984c65c586403e9ae1b44cc0e932d679bb))
* **deps:** update rust:1.100.1-trixie docker digest to df62ac7 ([#826](https://github.com/TimSchoenle/TankoVault/issues/826)) ([0b229ab](https://github.com/TimSchoenle/TankoVault/commit/0b229abb993888228b2848d48304675838b81604))
* **deps:** update rust:1.99.1-bookworm docker digest to e6f2cff ([#546](https://github.com/TimSchoenle/TankoVault/issues/546)) ([29ce4aa](https://github.com/TimSchoenle/TankoVault/commit/29ce4aa346ffa4c3bd35c062148099df140785c2))
* **deps:** update tailwind toolchain ([6a92317](https://github.com/TimSchoenle/TankoVault/commit/6a923175500bfa8c99884889b419e802b8d9fe5c))
* **deps:** update tailwind toolchain ([#855](https://github.com/TimSchoenle/TankoVault/issues/855)) ([6a92317](https://github.com/TimSchoenle/TankoVault/commit/6a923175500bfa8c99884889b419e802b8d9fe5c))
* **deps:** update tailwind toolchain to v4.3.5 ([#638](https://github.com/TimSchoenle/TankoVault/issues/638)) ([e2c6f98](https://github.com/TimSchoenle/TankoVault/commit/e2c6f988c3ac8ee84e4ce36f6fa1de229237a9dc))
* **deps:** update terrace-config to v0.19.0 and terrace-legal to v0.4.0 ([#744](https://github.com/TimSchoenle/TankoVault/issues/744)) ([01fe845](https://github.com/TimSchoenle/TankoVault/commit/01fe8451f51d5ded8c2e0a9b56db8d11587d2f39))
* **deps:** update webauthn to v0.6.2 ([#648](https://github.com/TimSchoenle/TankoVault/issues/648)) ([186c837](https://github.com/TimSchoenle/TankoVault/commit/186c837fa3a753d124ee94759716a5124536f823))

## [15.2.2](https://github.com/TimSchoenle/TankoVault/compare/v15.2.1...v15.2.2) (2026-12-11)


### Bug Fixes

* **matcher:** cap v2 id conflicts and keep soft conflicts in review ([#859](https://github.com/TimSchoenle/TankoVault/issues/859)) ([2a7aa6a](https://github.com/TimSchoenle/TankoVault/commit/2a7aa6afd5625969eb91528c0b70ccf345d7c0e8))

## [15.2.1](https://github.com/TimSchoenle/TankoVault/compare/v15.2.0...v15.2.1) (2026-12-10)


### Bug Fixes

* **matcher:** stop v2 withdrawing same-work pairs on noisy credits and reworded titles ([#857](https://github.com/TimSchoenle/TankoVault/issues/857)) ([7daeb09](https://github.com/TimSchoenle/TankoVault/commit/7daeb09a71c6b0f310259ebdf78a622c8c84889d))

## [15.2.0](https://github.com/TimSchoenle/TankoVault/compare/v15.1.0...v15.2.0) (2026-12-10)


### Features

* **api:** order the review queue by impact, bulk dismiss, and record labels ([#852](https://github.com/TimSchoenle/TankoVault/issues/852)) ([eb9a82a](https://github.com/TimSchoenle/TankoVault/commit/eb9a82a67598b22036865c530f0e4f45ac5c4094))
* **matcher:** add normalization keys v2 and scorer v2 in shadow mode ([#851](https://github.com/TimSchoenle/TankoVault/issues/851)) ([72cecaa](https://github.com/TimSchoenle/TankoVault/commit/72cecaa2bc4996c42ac57e76de3898a73019b695))
* **matcher:** resolve sweep merges by cluster and add deterministic repair splits ([#853](https://github.com/TimSchoenle/TankoVault/issues/853)) ([fcda73d](https://github.com/TimSchoenle/TankoVault/commit/fcda73dda4236fe9d8952c032339cf1dfd86dc1e))
* **matcher:** treat language as a hard block and honour path identity ([#849](https://github.com/TimSchoenle/TankoVault/issues/849)) ([ef95b6d](https://github.com/TimSchoenle/TankoVault/commit/ef95b6d701e933eedc408f47ef013120eb56a5db))
* **matcher:** use provider-published tracker ids as matching evidence ([#850](https://github.com/TimSchoenle/TankoVault/issues/850)) ([69d43c4](https://github.com/TimSchoenle/TankoVault/commit/69d43c4cdb4094d8794cc288f6b0044fd2705be1))
* **matching:** add the labelled eval gate and the first accuracy fixes ([#842](https://github.com/TimSchoenle/TankoVault/issues/842)) ([6cec294](https://github.com/TimSchoenle/TankoVault/commit/6cec2948a07bb1c6ecdff22365072a025e8a9e87))
* **matching:** record mapping provenance and make operator judgements durable ([#846](https://github.com/TimSchoenle/TankoVault/issues/846)) ([77a7a8e](https://github.com/TimSchoenle/TankoVault/commit/77a7a8ee46f25d85cf194a9373817e3fcd8e1162))
* **matching:** split contaminated series by source in capped, audited runs ([#848](https://github.com/TimSchoenle/TankoVault/issues/848)) ([132410d](https://github.com/TimSchoenle/TankoVault/commit/132410d9a4642b27cfb1d086c185b16c8de05284))


### Bug Fixes

* **matching:** journal sweep merges in the merge transaction ([#856](https://github.com/TimSchoenle/TankoVault/issues/856)) ([79840d3](https://github.com/TimSchoenle/TankoVault/commit/79840d314ae13d7c22beab544e54ae0f15f55074))


### Dependencies

* **deps:** update rust crate serde to v1.0.230 ([#843](https://github.com/TimSchoenle/TankoVault/issues/843)) ([0059193](https://github.com/TimSchoenle/TankoVault/commit/00591938cdfaef8d1e8df163e3d0251dd73d3e18))
* **deps:** update rust:1.100.1-trixie docker digest to df62ac7 ([#826](https://github.com/TimSchoenle/TankoVault/issues/826)) ([0b229ab](https://github.com/TimSchoenle/TankoVault/commit/0b229abb993888228b2848d48304675838b81604))
* **deps:** update tailwind toolchain ([6a92317](https://github.com/TimSchoenle/TankoVault/commit/6a923175500bfa8c99884889b419e802b8d9fe5c))
* **deps:** update tailwind toolchain ([#855](https://github.com/TimSchoenle/TankoVault/issues/855)) ([6a92317](https://github.com/TimSchoenle/TankoVault/commit/6a923175500bfa8c99884889b419e802b8d9fe5c))

## [15.1.0](https://github.com/TimSchoenle/TankoVault/compare/v15.0.0...v15.1.0) (2026-12-09)


### Features

* **frontend:** add app shell, cover card, tooltip, toast and alpha index to the kit ([#835](https://github.com/TimSchoenle/TankoVault/issues/835)) ([7491c68](https://github.com/TimSchoenle/TankoVault/commit/7491c68c1047559bc2bd9d43082c004df33a79c4))
* **frontend:** add menu, sheet, confirm, breadcrumbs and timeline to the kit ([#834](https://github.com/TimSchoenle/TankoVault/issues/834)) ([7c9e649](https://github.com/TimSchoenle/TankoVault/commit/7c9e649082943ecafb2f9a0fce0224623bc57c65))
* **frontend:** add meter, stat tile, page head, live, run ring and code block to the kit ([#833](https://github.com/TimSchoenle/TankoVault/issues/833)) ([81d3e9d](https://github.com/TimSchoenle/TankoVault/commit/81d3e9d5edee76e26b67efedbda102df5f4011aa))
* **frontend:** add switch, badge, avatar and pager to the kit with a /kit gallery ([#830](https://github.com/TimSchoenle/TankoVault/issues/830)) ([3d0e366](https://github.com/TimSchoenle/TankoVault/commit/3d0e366ea792baf529b056e878eb1b4c1b15a8bc))
* **frontend:** generate the inkstone token layer from one source and gate its contrast ([#829](https://github.com/TimSchoenle/TankoVault/issues/829)) ([818a0b7](https://github.com/TimSchoenle/TankoVault/commit/818a0b7731cca6f9e3897c13d91365f08e937c7b))


### Bug Fixes

* **frontend:** make the inkstone kit legible in every theme and own its classes ([#828](https://github.com/TimSchoenle/TankoVault/issues/828)) ([0740dea](https://github.com/TimSchoenle/TankoVault/commit/0740dea8c3d7a37bac64602b054f7a75fc26c4b1))


### Code Refactoring

* **frontend:** move on-scale inline styles onto ik-* utilities ([#831](https://github.com/TimSchoenle/TankoVault/issues/831)) ([e88ef16](https://github.com/TimSchoenle/TankoVault/commit/e88ef166f6c5ecb1e2244110b6204af0cfbe91a5))


### Dependencies

* **deps:** update rust crate lettre to v0.11.25 ([#818](https://github.com/TimSchoenle/TankoVault/issues/818)) ([a3b887e](https://github.com/TimSchoenle/TankoVault/commit/a3b887e6bd2840f5a153484e39f189705e37e9a5))
* **deps:** update rust crate progenitor-client to v0.17.1 ([#836](https://github.com/TimSchoenle/TankoVault/issues/836)) ([a7c7ac6](https://github.com/TimSchoenle/TankoVault/commit/a7c7ac6da1b03870d1a4b83fce43bd063e9a424c))
* **deps:** update rust crate progenitor-impl to v0.17.1 ([#837](https://github.com/TimSchoenle/TankoVault/issues/837)) ([3c7eff6](https://github.com/TimSchoenle/TankoVault/commit/3c7eff6e01d8edf433a8b825c0c1108977b0d45b))
* **deps:** update rust crate rustls to v0.23.47 ([#819](https://github.com/TimSchoenle/TankoVault/issues/819)) ([cef5aea](https://github.com/TimSchoenle/TankoVault/commit/cef5aeaf15364c3da99301243e1d4dd36d5edbcb))
* **deps:** update rust crate serde_json to v1.0.157 [security] ([#825](https://github.com/TimSchoenle/TankoVault/issues/825)) ([b708550](https://github.com/TimSchoenle/TankoVault/commit/b708550300b815492ee298cb2cbff55033ad9076))

## [15.0.0](https://github.com/TimSchoenle/TankoVault/compare/v14.0.0...v15.0.0) (2026-12-05)


### ⚠ BREAKING CHANGES

* **api:** the old auth keys are no longer read. Migrate: auth.access_ttl_minutes = N -> auth.session.access_ttl = "Nm"; auth.refresh_ttl_days = N -> auth.session.idle = "Nd"; auth.dpop_origin -> auth.dpop.origin; auth.dpop_nonce_secs = N -> auth.dpop.nonce_bucket = "Ns". A TOML [auth.session] table must name all seven keys; environment variables (TANKOVAULT_AUTH__SESSION__ACCESS_TTL) may set them one by one.
* **tessera:** EndReason loses the UserRevoked, AdminRevoked, PasswordChanged, PasswordReset, EmailChanged and Erasure variants and is no longer Copy; Store::end_session and Store::end_all take &EndReason.
* **api:** `tessera_core::Store::end_all` returns `Vec<Uuid>`, `SessionInfo` has a new field, and `Sessions::end_session`/`end_all` return `Ended` instead of a count.

### Features

* **api:** adopt tessera v0.1.0 and its config blocks ([#817](https://github.com/TimSchoenle/TankoVault/issues/817)) ([0b3aabe](https://github.com/TimSchoenle/TankoVault/commit/0b3aabe0b869df8b0d8b6deee2c575dbd3388c74))
* **auth:** refresh instead of sign out for tokens in an outdated claims format ([#802](https://github.com/TimSchoenle/TankoVault/issues/802)) ([00db11e](https://github.com/TimSchoenle/TankoVault/commit/00db11e501d71c2236a600695df7188bcb027553))
* **tessera:** add one-call setup, MintRequest and a runnable axum example ([#807](https://github.com/TimSchoenle/TankoVault/issues/807)) ([ae4c187](https://github.com/TimSchoenle/TankoVault/commit/ae4c187eab370b2dcb328737f4cf3dea0a7ba3bf))
* **tessera:** let the host name its own session end reasons ([#809](https://github.com/TimSchoenle/TankoVault/issues/809)) ([e453a22](https://github.com/TimSchoenle/TankoVault/commit/e453a229176466757be81dc7a8351ad47549cbb2))
* **tessera:** ship background tasks, pruning on every backend and the token_type check ([#815](https://github.com/TimSchoenle/TankoVault/issues/815)) ([b1fbcbd](https://github.com/TimSchoenle/TankoVault/commit/b1fbcbd65b850936aef2158e1294102ba4ce5c16))


### Bug Fixes

* **auth:** degrade the revocation cache whenever the change feed stops ([#803](https://github.com/TimSchoenle/TankoVault/issues/803)) ([a9bbcc7](https://github.com/TimSchoenle/TankoVault/commit/a9bbcc7a86792448f9fbf1586daa150cb097d293))


### Code Refactoring

* **api:** admit tokens through tessera-tower's authenticator ([#806](https://github.com/TimSchoenle/TankoVault/issues/806)) ([f5ecee1](https://github.com/TimSchoenle/TankoVault/commit/f5ecee17b25d0ea8b866e352a9745975f23b0204))
* **api:** end and list sessions only through tessera ([#804](https://github.com/TimSchoenle/TankoVault/issues/804)) ([c336ccc](https://github.com/TimSchoenle/TankoVault/commit/c336cccffc08026d840c5bd993bad32b603bf8b4))
* **api:** settle unvouched tokens through tessera's confirm ([#805](https://github.com/TimSchoenle/TankoVault/issues/805)) ([57ea636](https://github.com/TimSchoenle/TankoVault/commit/57ea636ff1c53b8dc593ec1a61be68e557632f94))


### Dependencies

* **deps:** update lukemathwalker/cargo-chef docker tag to latest-rust-1.100.1-alpine ([#775](https://github.com/TimSchoenle/TankoVault/issues/775)) ([f2c5a81](https://github.com/TimSchoenle/TankoVault/commit/f2c5a81c8ef0eef11ea4cb8a8376926c68543de0))
* **deps:** update metrics ([#811](https://github.com/TimSchoenle/TankoVault/issues/811)) ([a256502](https://github.com/TimSchoenle/TankoVault/commit/a2565023f8a4c843963e3f52b812ad5d9bc91a67))
* **deps:** update rust crate http to v1.6.0 ([#812](https://github.com/TimSchoenle/TankoVault/issues/812)) ([4850138](https://github.com/TimSchoenle/TankoVault/commit/48501386b642b7653a45d2592139b712809e11f8))
* **deps:** update rust:1.100.1-trixie docker digest to 6dcfb31 ([#788](https://github.com/TimSchoenle/TankoVault/issues/788)) ([b8db0ea](https://github.com/TimSchoenle/TankoVault/commit/b8db0ea484b5d3b878d2a364abd669e383859ae0))
* **deps:** update rust:1.100.1-trixie docker digest to 81a87d0 ([#813](https://github.com/TimSchoenle/TankoVault/issues/813)) ([7a60569](https://github.com/TimSchoenle/TankoVault/commit/7a6056984c65c586403e9ae1b44cc0e932d679bb))

## [14.0.0](https://github.com/TimSchoenle/TankoVault/compare/v13.0.0...v14.0.0) (2026-12-04)


### ⚠ BREAKING CHANGES

* **api:** bearer tokens and proofless sign-ins are refused, and `auth.jwt_secret` and `auth.dpop` (TANKOVAULT_AUTH__JWT_SECRET, TANKOVAULT_AUTH__DPOP) are removed. Deploy only after the optional DPoP rollout has lasted one idle window (30 days).

### Features

* **api:** require DPoP for every access token and drop the legacy path ([#782](https://github.com/TimSchoenle/TankoVault/issues/782)) ([9ff0d95](https://github.com/TimSchoenle/TankoVault/commit/9ff0d950d6eb0e8d44285615489579124d1e24dc))


### Bug Fixes

* **api:** let ticket-authenticated streams through the account wall ([#797](https://github.com/TimSchoenle/TankoVault/issues/797)) ([66d71f9](https://github.com/TimSchoenle/TankoVault/commit/66d71f984ae1fbe2c5b63b975cb3ef776ed43f36))
* **auth:** claim dpop proofs in tessera's shared replay guard and add a redis guard ([#798](https://github.com/TimSchoenle/TankoVault/issues/798)) ([7929b6d](https://github.com/TimSchoenle/TankoVault/commit/7929b6d35285b140530cffd3c7cc1baeb6baa8d9))


### Dependencies

* **deps:** pin dependencies ([#787](https://github.com/TimSchoenle/TankoVault/issues/787)) ([990b711](https://github.com/TimSchoenle/TankoVault/commit/990b7112a10c2fca5854d5aa07bccac402ae8f16))
* **deps:** update rust crate getrandom to 0.4 ([#790](https://github.com/TimSchoenle/TankoVault/issues/790)) ([85d72ae](https://github.com/TimSchoenle/TankoVault/commit/85d72aebf9f3382a146942ca315d99e1f7a08351))
* **deps:** update rust crate sha2 to v0.11.3 ([#789](https://github.com/TimSchoenle/TankoVault/issues/789)) ([d73cb2f](https://github.com/TimSchoenle/TankoVault/commit/d73cb2f7cb9ac042fd3f84d091883e63aa1be913))
* **deps:** update rust crate windows to 0.101 ([#794](https://github.com/TimSchoenle/TankoVault/issues/794)) ([9b6b6a6](https://github.com/TimSchoenle/TankoVault/commit/9b6b6a6fa4e4a2f1db21555cf140cdcfe92cdf3f))
* **deps:** update rust crate windows-registry to 0.101 ([#795](https://github.com/TimSchoenle/TankoVault/issues/795)) ([b368982](https://github.com/TimSchoenle/TankoVault/commit/b368982fe27fcbafeff2121cb7eb073e72732383))

## [13.0.0](https://github.com/TimSchoenle/TankoVault/compare/v12.1.1...v13.0.0) (2026-12-03)


### ⚠ BREAKING CHANGES

* **api:** `GET /v1/me/capabilities` no longer exists. Read permissions from the access token's `perms` claim (`AccessTokenClaims` in openapi.json) and features from `GET /v1/features`.
* **api:** `auth.cookie_secure` (TANKOVAULT_AUTH__COOKIE_SECURE) is removed; a deployment served over plain HTTP on a host other than localhost no longer keeps its sessions.
* **auth:** KeyRing is replaced by TokenKeys for tokens and NonceKeys for nonces; mint is async; Nonces owns its key.

### Features

* **api:** admit access tokens through the revocation cache and DPoP ([#778](https://github.com/TimSchoenle/TankoVault/issues/778)) ([2dcf032](https://github.com/TimSchoenle/TankoVault/commit/2dcf032f680af98607ade0e234cc94fc06873eac))
* **api:** issue and end sessions through tessera ([#774](https://github.com/TimSchoenle/TankoVault/issues/774)) ([e52500a](https://github.com/TimSchoenle/TankoVault/commit/e52500a80c0141eec77981fdcdb7e93bd8888976))
* **api:** remove GET /v1/me/capabilities ([#777](https://github.com/TimSchoenle/TankoVault/issues/777)) ([f3e0789](https://github.com/TimSchoenle/TankoVault/commit/f3e07897143f0d6e7a0541c36ebda210bb72e290))
* **auth:** add the tessera session crates (core, DPoP, Postgres store, HTTP gate) ([#771](https://github.com/TimSchoenle/TankoVault/issues/771)) ([4739199](https://github.com/TimSchoenle/TankoVault/commit/4739199de8554e1cbb2fa315b8662257555e58b3))
* **auth:** add the tessera-sqlite and tessera-redis backends ([#780](https://github.com/TimSchoenle/TankoVault/issues/780)) ([1c17069](https://github.com/TimSchoenle/TankoVault/commit/1c17069883a72d6791dcee5588913aa7fd21d097))
* **auth:** pluggable tessera change feed, in-memory backend and shared backend test kit ([#779](https://github.com/TimSchoenle/TankoVault/issues/779)) ([f7ee30b](https://github.com/TimSchoenle/TankoVault/commit/f7ee30b2e1e2c1b8950a51565609169e036ae686))
* **db:** bump session epochs from host triggers and migrate tessera first ([#772](https://github.com/TimSchoenle/TankoVault/issues/772)) ([10c2993](https://github.com/TimSchoenle/TankoVault/commit/10c2993d6edec24ba6967298a43c283a8a75f32c))
* **frontend:** hold the desktop DPoP key in Windows CNG ([#781](https://github.com/TimSchoenle/TankoVault/issues/781)) ([8104adc](https://github.com/TimSchoenle/TankoVault/commit/8104adc92ba5dd544ca15320a033109ab16d3104))
* **frontend:** read authorization from the token's claims ([#776](https://github.com/TimSchoenle/TankoVault/issues/776)) ([10a77cc](https://github.com/TimSchoenle/TankoVault/commit/10a77cce3fadccbfcd38d259f7cd726aa80e01ea))
* **frontend:** refresh the access token before a call and share it across tabs ([#770](https://github.com/TimSchoenle/TankoVault/issues/770)) ([5b10439](https://github.com/TimSchoenle/TankoVault/commit/5b10439596f0d239c47dfbe7cdef329706291ef7))
* **frontend:** sign requests with dpop proofs ([#773](https://github.com/TimSchoenle/TankoVault/issues/773)) ([3d763d0](https://github.com/TimSchoenle/TankoVault/commit/3d763d007c9f7a75284a03b1114f969326aa2705))


### Bug Fixes

* **domain:** default to background export jobs over the in-memory export ([#767](https://github.com/TimSchoenle/TankoVault/issues/767)) ([66ce52a](https://github.com/TimSchoenle/TankoVault/commit/66ce52ac0056a3073c540a870cc70ae2ad6d9af3))
* **frontend:** bind owed sign-outs to their record and gate peer tokens on them ([#786](https://github.com/TimSchoenle/TankoVault/issues/786)) ([4a9259e](https://github.com/TimSchoenle/TankoVault/commit/4a9259ee3cb987564676d40580ad981969860747))

## [12.1.1](https://github.com/TimSchoenle/TankoVault/compare/v12.1.0...v12.1.1) (2026-12-02)


### Bug Fixes

* **frontend:** replay step-up actions in the scope that owns the gate ([#764](https://github.com/TimSchoenle/TankoVault/issues/764)) ([2eac31b](https://github.com/TimSchoenle/TankoVault/commit/2eac31bfaec9c6d292070ef5709cfd68f3bf5d74))
* **web:** replay step-up actions in the scope that owns the gate ([2eac31b](https://github.com/TimSchoenle/TankoVault/commit/2eac31bfaec9c6d292070ef5709cfd68f3bf5d74))


### Performance Improvements

* bound privacy service memory during exports ([#766](https://github.com/TimSchoenle/TankoVault/issues/766)) ([a39db3c](https://github.com/TimSchoenle/TankoVault/commit/a39db3c64d1e0d8f8f1d4fee58b0e66751d6b580))

## [12.1.0](https://github.com/TimSchoenle/TankoVault/compare/v12.0.0...v12.1.0) (2026-12-02)


### Features

* **api:** enforce restriction of processing and objection (Art. 18 and 21) ([#758](https://github.com/TimSchoenle/TankoVault/issues/758)) ([0a41cba](https://github.com/TimSchoenle/TankoVault/commit/0a41cbab10563719213a81b69eb8399349e74496))
* **api:** resume export downloads with single byte ranges ([#757](https://github.com/TimSchoenle/TankoVault/issues/757)) ([74ea6d1](https://github.com/TimSchoenle/TankoVault/commit/74ea6d18c0b569291decd1799d26734ec11fa90a))
* **dsr:** add an S3-compatible blob backend and one ledger object per erasure ([#756](https://github.com/TimSchoenle/TankoVault/issues/756)) ([72a1e26](https://github.com/TimSchoenle/TankoVault/commit/72a1e269a0e3e7f438d90e51a0f3c9c65d83fc6a))
* **privacy:** run the privacy service as a least-privilege database role ([#759](https://github.com/TimSchoenle/TankoVault/issues/759)) ([41e167a](https://github.com/TimSchoenle/TankoVault/commit/41e167a5207ac242039d0a6cb531b2096d33d471))


### Dependencies

* **deps:** pin rust crate zip to =9.9.0 ([#760](https://github.com/TimSchoenle/TankoVault/issues/760)) ([ceb2287](https://github.com/TimSchoenle/TankoVault/commit/ceb2287e0c946533bd9eae0f8db7b51c2d99150a))
* **deps:** update rust docker tag to v1.100.1 ([#752](https://github.com/TimSchoenle/TankoVault/issues/752)) ([4c37af5](https://github.com/TimSchoenle/TankoVault/commit/4c37af5e78d429e25b4332a8a794fd2a44ae7e91))

## [12.0.0](https://github.com/TimSchoenle/TankoVault/compare/v11.3.0...v12.0.0) (2026-12-01)


### ⚠ BREAKING CHANGES

* **privacy:** api and privacy refuse to start without TANKOVAULT_PRIVACY__KEK__CURRENT and its key, and compose also requires TANKOVAULT_NATS_PASSWORD_PRIVACY.

### Features

* **dsr:** add data-subject-request engine crates ([#748](https://github.com/TimSchoenle/TankoVault/issues/748)) ([56df515](https://github.com/TimSchoenle/TankoVault/commit/56df5154008ef1f77d78150ed520dd1912dcc8c6))
* **privacy:** deliver personal-data exports as encrypted zip volumes ([#753](https://github.com/TimSchoenle/TankoVault/issues/753)) ([77ed6b2](https://github.com/TimSchoenle/TankoVault/commit/77ed6b238ad317067b6646ac5f06d101651aa0cd))
* **privacy:** run personal-data export on the DSR engine ([#749](https://github.com/TimSchoenle/TankoVault/issues/749)) ([e511d13](https://github.com/TimSchoenle/TankoVault/commit/e511d13a44376b1b83872ec7d6af43786d95408d))
* run account erasure as a DSR job ([#755](https://github.com/TimSchoenle/TankoVault/issues/755)) ([3c18fd3](https://github.com/TimSchoenle/TankoVault/commit/3c18fd3d7655bf7c87f4a1a2e6e7369d14debeea))


### Bug Fixes

* **api:** protect accounts, sessions and erasure records ([#754](https://github.com/TimSchoenle/TankoVault/issues/754)) ([f7202a7](https://github.com/TimSchoenle/TankoVault/commit/f7202a72a2d3da96764d0ff6911edce8b923f20d))
* **desktop:** reuse a verified staged installer instead of re-downloading it ([#730](https://github.com/TimSchoenle/TankoVault/issues/730)) ([8047769](https://github.com/TimSchoenle/TankoVault/commit/8047769b5043a84ea4ad982b8c7240d9b918f1be))


### Code Refactoring

* **contracts:** type internal service bodies and route paths ([#743](https://github.com/TimSchoenle/TankoVault/issues/743)) ([fd6fd6a](https://github.com/TimSchoenle/TankoVault/commit/fd6fd6a1853ae3ed60ff836e4b2a42920dc9e339))


### Dependencies

* **deps:** pin dependencies ([#751](https://github.com/TimSchoenle/TankoVault/issues/751)) ([c2bf31e](https://github.com/TimSchoenle/TankoVault/commit/c2bf31e61b4cc6ced22bbb495c639a9c40f86496))
* **deps:** update debian:13-slim docker digest to 8aa5a7b ([#737](https://github.com/TimSchoenle/TankoVault/issues/737)) ([0059ba5](https://github.com/TimSchoenle/TankoVault/commit/0059ba58ad31db70150a8b2618c25a7031eb9b1b))
* **deps:** update docker/dockerfile:1 docker digest to 572cebb ([#731](https://github.com/TimSchoenle/TankoVault/issues/731)) ([707bfea](https://github.com/TimSchoenle/TankoVault/commit/707bfea106e0835507f9456cde94c310fcfcd853))
* **deps:** update redis:8-alpine docker digest to 5af8010 ([#738](https://github.com/TimSchoenle/TankoVault/issues/738)) ([4845a55](https://github.com/TimSchoenle/TankoVault/commit/4845a55cdade7b9c242beb951dba1b5c3bd44578))
* **deps:** update rust crate anyhow to v1.0.105 ([#736](https://github.com/TimSchoenle/TankoVault/issues/736)) ([34bab70](https://github.com/TimSchoenle/TankoVault/commit/34bab705d59b92b3b0f256b38a3316979881b80c))
* **deps:** update rust crate progenitor-impl to 0.17.0 ([#689](https://github.com/TimSchoenle/TankoVault/issues/689)) ([9893bf6](https://github.com/TimSchoenle/TankoVault/commit/9893bf6ea97c575f0d6be01e9dfafd115f8930c0))
* **deps:** update rust crate sha2 to v0.11.2 ([#742](https://github.com/TimSchoenle/TankoVault/issues/742)) ([b75f99d](https://github.com/TimSchoenle/TankoVault/commit/b75f99d3e6e585f04fe94b75f4e91df92f997797))
* **deps:** update rust to v1.100.1 ([#740](https://github.com/TimSchoenle/TankoVault/issues/740)) ([811a87f](https://github.com/TimSchoenle/TankoVault/commit/811a87f8f20841feeadcb41a904051e19a979305))
* **deps:** update rust:1.100.0-trixie docker digest to e840680 ([#732](https://github.com/TimSchoenle/TankoVault/issues/732)) ([9ea709c](https://github.com/TimSchoenle/TankoVault/commit/9ea709c2df3a8d425375c08b3d45cb41b91e123e))
* **deps:** update terrace-config to v0.19.0 and terrace-legal to v0.4.0 ([#744](https://github.com/TimSchoenle/TankoVault/issues/744)) ([01fe845](https://github.com/TimSchoenle/TankoVault/commit/01fe8451f51d5ded8c2e0a9b56db8d11587d2f39))

## [11.3.0](https://github.com/TimSchoenle/TankoVault/compare/v11.2.2...v11.3.0) (2026-11-24)


### Features

* **console:** add a callout for inline errors, warnings and notes ([#693](https://github.com/TimSchoenle/TankoVault/issues/693)) ([4160786](https://github.com/TimSchoenle/TankoVault/commit/416078693655acd1cd55da5ea8d3e3c1c543790a))


### Bug Fixes

* **adapters:** bound astro prop unwrapping depth ([#718](https://github.com/TimSchoenle/TankoVault/issues/718)) ([c8291d5](https://github.com/TimSchoenle/TankoVault/commit/c8291d51089d637ff564624f46cbeaed1d31ad01))
* **api:** accept only a same-host relative path for the adapter dry-run ([#707](https://github.com/TimSchoenle/TankoVault/issues/707)) ([62d150a](https://github.com/TimSchoenle/TankoVault/commit/62d150af96c5a30c6a85da172d2e1cd238df416a))
* **api:** answer a taken email at registration like a new one ([#709](https://github.com/TimSchoenle/TankoVault/issues/709)) ([7ea58cc](https://github.com/TimSchoenle/TankoVault/commit/7ea58ccb80d2163efa7cec6451006a0dbaa3a56b))
* **api:** cap permission grants at the caller's own set ([#697](https://github.com/TimSchoenle/TankoVault/issues/697)) ([c8ee0f2](https://github.com/TimSchoenle/TankoVault/commit/c8ee0f253c0a440c50c9d9ae1d14ff5fdf0a57b8))
* **api:** cap the audit log offset ([#708](https://github.com/TimSchoenle/TankoVault/issues/708)) ([f893862](https://github.com/TimSchoenle/TankoVault/commit/f8938627e7b1498c154aede4e47314bcdba0da07))
* **api:** end access tokens with the session that minted them ([#695](https://github.com/TimSchoenle/TankoVault/issues/695)) ([1e9616a](https://github.com/TimSchoenle/TankoVault/commit/1e9616a60346a2661b5bb1bd5f8318121560ed26))
* **api:** export subject data only for open privacy requests ([#706](https://github.com/TimSchoenle/TankoVault/issues/706)) ([1f9defb](https://github.com/TimSchoenle/TankoVault/commit/1f9defb209d7e8828cf77d57c9ffe4615aebe230))
* **api:** guard session revocation against the owner and outranking accounts ([#704](https://github.com/TimSchoenle/TankoVault/issues/704)) ([4d729fc](https://github.com/TimSchoenle/TankoVault/commit/4d729fcf761d002cb7f972b6fb6c1c618f8c9534))
* **api:** lock credential checks after repeated failures per account ([#692](https://github.com/TimSchoenle/TankoVault/issues/692)) ([7934d5c](https://github.com/TimSchoenle/TankoVault/commit/7934d5c5d2abc03d8c063a1002f1032eeb2e961b))
* **api:** refuse admin identity edits on accounts that outrank the caller ([#696](https://github.com/TimSchoenle/TankoVault/issues/696)) ([4e46d25](https://github.com/TimSchoenle/TankoVault/commit/4e46d2502d464e065e4dce9c5a7e6cb15be420e7))
* **api:** refuse erasure requests aimed at the owner or the last administrator ([#705](https://github.com/TimSchoenle/TankoVault/issues/705)) ([3b2624b](https://github.com/TimSchoenle/TankoVault/commit/3b2624b388916ecd427be0cd9b22569fd77d9f42))
* **api:** stop email confirmation from issuing a session ([#691](https://github.com/TimSchoenle/TankoVault/issues/691)) ([0e08226](https://github.com/TimSchoenle/TankoVault/commit/0e082261a86587da96fb76201992153636b83a5a))
* **bootstrap:** seed the admin before the api opens registration ([#720](https://github.com/TimSchoenle/TankoVault/issues/720)) ([247dbb1](https://github.com/TimSchoenle/TankoVault/commit/247dbb1519c4a393a4ff3ea3bfaf96bb9e308ad1))
* **db:** match admin search wildcards literally ([#712](https://github.com/TimSchoenle/TankoVault/issues/712)) ([e3f1d35](https://github.com/TimSchoenle/TankoVault/commit/e3f1d350d30d0713fa0ababad733564dfb2a7582))
* **db:** refuse an expired email verification token on consume ([#710](https://github.com/TimSchoenle/TankoVault/issues/710)) ([a37ee2c](https://github.com/TimSchoenle/TankoVault/commit/a37ee2cb64bc80583cfa2f8d3c5fb8e44b8bc1b6))
* **deploy:** give each service its own nats user with subject permissions ([#723](https://github.com/TimSchoenle/TankoVault/issues/723)) ([b177a24](https://github.com/TimSchoenle/TankoVault/commit/b177a24197cf2d2431afb888c1e35b931d8d5e93))
* **deploy:** give trawl a redis of its own ([#701](https://github.com/TimSchoenle/TankoVault/issues/701)) ([a9a52b0](https://github.com/TimSchoenle/TankoVault/commit/a9a52b0c7aa5c439dffe7333b4ed364b889b5407))
* **deploy:** require the compose postgres password ([#721](https://github.com/TimSchoenle/TankoVault/issues/721)) ([1d54683](https://github.com/TimSchoenle/TankoVault/commit/1d54683ea535147092136fd5b8e2efe381b18569))
* **frontend:** send strict-transport-security on every response ([#703](https://github.com/TimSchoenle/TankoVault/issues/703)) ([b6f60bf](https://github.com/TimSchoenle/TankoVault/commit/b6f60bf719da856d740fcaa0ce144adec528253e))
* **notifier:** flatten and cap the alert email subject ([#717](https://github.com/TimSchoenle/TankoVault/issues/717)) ([39803e4](https://github.com/TimSchoenle/TankoVault/commit/39803e415702dab4aac1258d5ef8f999eb1bdf50))
* **notifier:** refuse webhook redirects and fail startup if the client cannot build ([#716](https://github.com/TimSchoenle/TankoVault/issues/716)) ([188f461](https://github.com/TimSchoenle/TankoVault/commit/188f461a9189e458c28f8813fe55d4821541bee7))
* **render:** default chromium to its sandbox ([#698](https://github.com/TimSchoenle/TankoVault/issues/698)) ([17f7154](https://github.com/TimSchoenle/TankoVault/commit/17f71545ef9cebb83fd682ef5c9347937dd21d85))
* **render:** switch off webrtc and dns prefetch in the browser ([#700](https://github.com/TimSchoenle/TankoVault/issues/700)) ([288f199](https://github.com/TimSchoenle/TankoVault/commit/288f199e2c605c1c737409a0f15a3c921bf00816))
* **solver:** cap solver and render response bodies at the fetch body limit ([#715](https://github.com/TimSchoenle/TankoVault/issues/715)) ([0a9ced5](https://github.com/TimSchoenle/TankoVault/commit/0a9ced57463b87c2e73aec1c4ae8eec1142b5761))
* **solver:** discard trawl solves that landed on a refused address ([#699](https://github.com/TimSchoenle/TankoVault/issues/699)) ([51a5f4f](https://github.com/TimSchoenle/TankoVault/commit/51a5f4f54602153c29f633aa20e63de220124de6))
* **sync:** bind sealed tracker tokens to their user and provider ([#713](https://github.com/TimSchoenle/TankoVault/issues/713)) ([3c2f0fa](https://github.com/TimSchoenle/TankoVault/commit/3c2f0fadb2f22a5f77b3f6a1a3efb6887801ab43))
* **sync:** cap anilist response bodies and truncate quoted error bodies ([#714](https://github.com/TimSchoenle/TankoVault/issues/714)) ([d288c74](https://github.com/TimSchoenle/TankoVault/commit/d288c7497b86e513983d5b5edf07c3bd68086ae9))


### Code Refactoring

* **console:** standardize tables, chips, hints and filters on inkstone-ui ([#702](https://github.com/TimSchoenle/TankoVault/issues/702)) ([37e7a37](https://github.com/TimSchoenle/TankoVault/commit/37e7a37462ac97773cc4fbb7a27dc75a36063351))


### Build System

* **deps:** re-review the rsa and crypto-bigint advisory ignores ([#722](https://github.com/TimSchoenle/TankoVault/issues/722)) ([4ac3948](https://github.com/TimSchoenle/TankoVault/commit/4ac394812f9270dc58e1b11bdcffdc119949e8c3))


### Dependencies

* **deps:** update rust crate async-nats to 0.53 ([#686](https://github.com/TimSchoenle/TankoVault/issues/686)) ([fa91dfd](https://github.com/TimSchoenle/TankoVault/commit/fa91dfdc85cb8736b65655b589da6740d17822ae))
* **deps:** update rust crate progenitor-client to v0.17.0 ([#687](https://github.com/TimSchoenle/TankoVault/issues/687)) ([812356d](https://github.com/TimSchoenle/TankoVault/commit/812356d500d3d3c380863eea35e57ac08e03aaa8))
* **deps:** update rust crate qrcode to 0.15 ([#690](https://github.com/TimSchoenle/TankoVault/issues/690)) ([74a772b](https://github.com/TimSchoenle/TankoVault/commit/74a772be94c3c44079713aeaed220782e656b55f))
* **deps:** update rust crate terrace-config to v0.18.2 ([#685](https://github.com/TimSchoenle/TankoVault/issues/685)) ([161480f](https://github.com/TimSchoenle/TankoVault/commit/161480fb9b8310f62ce354932bc0bf3c30d804e4))
* **deps:** update rust crate url to v2.5.9 [security] ([#682](https://github.com/TimSchoenle/TankoVault/issues/682)) ([f3db7d9](https://github.com/TimSchoenle/TankoVault/commit/f3db7d950691d01306596b8ef4ca39b8ea92f300))

## [11.2.2](https://github.com/TimSchoenle/TankoVault/compare/v11.2.1...v11.2.2) (2026-11-19)


### Build System

* **docker:** move wasm-chef to trixie for wasm-bindgen 0.2.130 ([#678](https://github.com/TimSchoenle/TankoVault/issues/678)) ([f5c7530](https://github.com/TimSchoenle/TankoVault/commit/f5c7530c7fb58281bd03c6626dd78ed348bdbc79))

## [11.2.1](https://github.com/TimSchoenle/TankoVault/compare/v11.2.0...v11.2.1) (2026-11-19)


### Bug Fixes

* **deps:** update quinn-proto to 0.11.19 and quinn-udp to 0.5.16 ([#660](https://github.com/TimSchoenle/TankoVault/issues/660)) ([eb98a2d](https://github.com/TimSchoenle/TankoVault/commit/eb98a2d3345a3f4ab265d2aa7190a1e823808514))


### Dependencies

* **deps:** lock file maintenance ([#472](https://github.com/TimSchoenle/TankoVault/issues/472)) ([cca15ce](https://github.com/TimSchoenle/TankoVault/commit/cca15ce022e5675a1e575aefa857acf7daf7f6a5))
* **deps:** update nats:2-alpine docker digest to 558394a ([#662](https://github.com/TimSchoenle/TankoVault/issues/662)) ([80f4225](https://github.com/TimSchoenle/TankoVault/commit/80f422589fbf97b17a971ee3b2c199c73367ec41))
* **deps:** update redis:8-alpine docker digest to 7958cfb ([#663](https://github.com/TimSchoenle/TankoVault/issues/663)) ([22c336e](https://github.com/TimSchoenle/TankoVault/commit/22c336e3cfc93a266f0da80afc0e92a3a53fee3d))
* **deps:** update rust crate arc-swap to v1.9.4 ([#646](https://github.com/TimSchoenle/TankoVault/issues/646)) ([a81d8f9](https://github.com/TimSchoenle/TankoVault/commit/a81d8f9f40b38b4a29b0144626613f6876507617))
* **deps:** update rust crate arc-swap to v1.9.5 ([#667](https://github.com/TimSchoenle/TankoVault/issues/667)) ([f964eaa](https://github.com/TimSchoenle/TankoVault/commit/f964eaa95a89b04de8c4271066a1d40a6159fae0))
* **deps:** update rust crate gloo-net to 0.8 ([#671](https://github.com/TimSchoenle/TankoVault/issues/671)) ([9814bba](https://github.com/TimSchoenle/TankoVault/commit/9814bba9ee0147c02bdff2b9e14197bfb7f6eb56))
* **deps:** update rust crate gloo-timers to v0.4.1 ([#668](https://github.com/TimSchoenle/TankoVault/issues/668)) ([d0710d8](https://github.com/TimSchoenle/TankoVault/commit/d0710d82014a7625331c83cd975c452e8da3235f))
* **deps:** update rust crate notify-rust to v4.19.0 ([#650](https://github.com/TimSchoenle/TankoVault/issues/650)) ([c3c55e1](https://github.com/TimSchoenle/TankoVault/commit/c3c55e1044ed55bc3c61a95c71db74697be18080))
* **deps:** update rust crate progenitor-client to v0.16.0 ([#651](https://github.com/TimSchoenle/TankoVault/issues/651)) ([d7887ca](https://github.com/TimSchoenle/TankoVault/commit/d7887ca8a37e31e0d810ba873927dd16296881e3))
* **deps:** update rust crate progenitor-client to v0.16.1 ([#675](https://github.com/TimSchoenle/TankoVault/issues/675)) ([1250be6](https://github.com/TimSchoenle/TankoVault/commit/1250be6c2f22284744ab43f2d4f692f4ee75c51d))
* **deps:** update rust crate progenitor-impl to 0.16.0 ([#672](https://github.com/TimSchoenle/TankoVault/issues/672)) ([0ddf808](https://github.com/TimSchoenle/TankoVault/commit/0ddf808da45c43a02ddb729db340145383347110))
* **deps:** update rust crate rand to v0.10.4 ([#669](https://github.com/TimSchoenle/TankoVault/issues/669)) ([0005c08](https://github.com/TimSchoenle/TankoVault/commit/0005c082290287b026a5e1c8d17cda4355906a10))
* **deps:** update rust crate rfd to 0.18 ([#673](https://github.com/TimSchoenle/TankoVault/issues/673)) ([f6732d0](https://github.com/TimSchoenle/TankoVault/commit/f6732d069c21499457d33be17a4ebae5f58dfe8e))
* **deps:** update rust crate syn to v3.0.10 ([#670](https://github.com/TimSchoenle/TankoVault/issues/670)) ([8b38412](https://github.com/TimSchoenle/TankoVault/commit/8b38412ae36abb5de6862bf2c9ba898b4aec6472))
* **deps:** update rust crate uuid to v1.29.2 ([#647](https://github.com/TimSchoenle/TankoVault/issues/647)) ([1a93957](https://github.com/TimSchoenle/TankoVault/commit/1a939571fbb971c9ea2f9f16cf993946d05151e8))
* **deps:** update rust toolchain (minor) ([#674](https://github.com/TimSchoenle/TankoVault/issues/674)) ([8b8ae06](https://github.com/TimSchoenle/TankoVault/commit/8b8ae065dbdffe492d73c9bf1e34c3dd9fb1001d))
* **deps:** update webauthn to v0.6.2 ([#648](https://github.com/TimSchoenle/TankoVault/issues/648)) ([186c837](https://github.com/TimSchoenle/TankoVault/commit/186c837fa3a753d124ee94759716a5124536f823))

## [11.2.0](https://github.com/TimSchoenle/TankoVault/compare/v11.1.4...v11.2.0) (2026-11-11)


### Features

* **config:** publish compiled-in defaults in every service contract ([#642](https://github.com/TimSchoenle/TankoVault/issues/642)) ([1d427b9](https://github.com/TimSchoenle/TankoVault/commit/1d427b9cd8dc16fbdbb478953d7fdfb1f6c61e10))
* **release:** read the Sentry organization and project from the release environment ([#621](https://github.com/TimSchoenle/TankoVault/issues/621)) ([de7ed4f](https://github.com/TimSchoenle/TankoVault/commit/de7ed4fc5c7cb52585ccd0f59672a49c3dff8103))


### Build System

* **deps:** clear the stale skip and two advisories that do not apply ([#643](https://github.com/TimSchoenle/TankoVault/issues/643)) ([8b37d7f](https://github.com/TimSchoenle/TankoVault/commit/8b37d7fb724ce891c33a6345c5f15b13ae3169df))
* **deps:** group webauthn crates in renovate ([#634](https://github.com/TimSchoenle/TankoVault/issues/634)) ([ee904a8](https://github.com/TimSchoenle/TankoVault/commit/ee904a804c03c401d991fe5b9c38f5ab5cd17cdf))


### Dependencies

* **deps:** update debian:13-slim docker digest to a72b443 ([#624](https://github.com/TimSchoenle/TankoVault/issues/624)) ([4eae3a1](https://github.com/TimSchoenle/TankoVault/commit/4eae3a1df73c67d7cdcb88a019a28ddcae331dcd))
* **deps:** update nats:2-alpine docker digest to afae2fd ([#626](https://github.com/TimSchoenle/TankoVault/issues/626)) ([cc54fe1](https://github.com/TimSchoenle/TankoVault/commit/cc54fe15ed589da3aa22ed8087094b477ef64645))
* **deps:** update redis:8-alpine docker digest to 71885d8 ([#627](https://github.com/TimSchoenle/TankoVault/issues/627)) ([7f9f167](https://github.com/TimSchoenle/TankoVault/commit/7f9f167a490b9d53b95c99517fa66022288fea86))
* **deps:** update rust crate async-nats to 0.52 ([#600](https://github.com/TimSchoenle/TankoVault/issues/600)) ([48cb722](https://github.com/TimSchoenle/TankoVault/commit/48cb7226edcd0b33f960a29dfe8dc4c8d0820ca2))
* **deps:** update rust crate flate2 to v1.1.11 ([#636](https://github.com/TimSchoenle/TankoVault/issues/636)) ([8d92aaf](https://github.com/TimSchoenle/TankoVault/commit/8d92aaf121831a7f81c17ba962fa0a6a3f72450c))
* **deps:** update rust crate uuid to v1.29.1 ([#637](https://github.com/TimSchoenle/TankoVault/issues/637)) ([be759bc](https://github.com/TimSchoenle/TankoVault/commit/be759bc754a01f3769c0513a371fb71d62b8f9b2))
* **deps:** update rust:1.99.1-bookworm docker digest to e6f2cff ([#546](https://github.com/TimSchoenle/TankoVault/issues/546)) ([29ce4aa](https://github.com/TimSchoenle/TankoVault/commit/29ce4aa346ffa4c3bd35c062148099df140785c2))
* **deps:** update tailwind toolchain to v4.3.5 ([#638](https://github.com/TimSchoenle/TankoVault/issues/638)) ([e2c6f98](https://github.com/TimSchoenle/TankoVault/commit/e2c6f988c3ac8ee84e4ce36f6fa1de229237a9dc))

## [11.1.4](https://github.com/TimSchoenle/TankoVault/compare/v11.1.3...v11.1.4) (2026-11-06)


### Bug Fixes

* **console:** gate the instance lock retry re-export on windows ([#618](https://github.com/TimSchoenle/TankoVault/issues/618)) ([7ef548c](https://github.com/TimSchoenle/TankoVault/commit/7ef548c250f92bd96373e7a1a31d9076129eee14))
* **console:** restart the desktop app after a windows update installs ([#617](https://github.com/TimSchoenle/TankoVault/issues/617)) ([101f53a](https://github.com/TimSchoenle/TankoVault/commit/101f53a5a42d23dfb5c61f38d91598860aa3dd48))


### Dependencies

* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.99.1-alpine docker digest to 000cac9 ([#614](https://github.com/TimSchoenle/TankoVault/issues/614)) ([15358ce](https://github.com/TimSchoenle/TankoVault/commit/15358cebc8140641057ac6de5e62f02c82552c8e))

## [11.1.3](https://github.com/TimSchoenle/TankoVault/compare/v11.1.2...v11.1.3) (2026-11-02)


### Bug Fixes

* **config:** stop publishing defaulted sections' keys as required ([#613](https://github.com/TimSchoenle/TankoVault/issues/613)) ([d383e74](https://github.com/TimSchoenle/TankoVault/commit/d383e7423914176c5b04ee7e674bf2aaf6ae59ef))


### Dependencies

* **deps:** update debian:13-slim docker digest to f6b08b0 ([#594](https://github.com/TimSchoenle/TankoVault/issues/594)) ([c49e3a7](https://github.com/TimSchoenle/TankoVault/commit/c49e3a7aad7601444839dc31a87083d42c692148))
* **deps:** update nats:2-alpine docker digest to 823e7f1 ([#595](https://github.com/TimSchoenle/TankoVault/issues/595)) ([c827ab0](https://github.com/TimSchoenle/TankoVault/commit/c827ab081f1d4ddfb15aeafcfef7cf0bdadc47fe))
* **deps:** update redis:8-alpine docker digest to 21090af ([#597](https://github.com/TimSchoenle/TankoVault/issues/597)) ([447dd03](https://github.com/TimSchoenle/TankoVault/commit/447dd03353f3737bcdff10c78a11c6acc0f444a6))
* **deps:** update rust crate sentry to v0.49.5 ([#599](https://github.com/TimSchoenle/TankoVault/issues/599)) ([bddd894](https://github.com/TimSchoenle/TankoVault/commit/bddd894ed63a59a7446e161c5b7e6836b9cb5f20))
* **deps:** update rust docker tag to v1.99 ([#547](https://github.com/TimSchoenle/TankoVault/issues/547)) ([8e5a96a](https://github.com/TimSchoenle/TankoVault/commit/8e5a96a7e0bfd83ace52ad1777110369311a9a14))

## [11.1.2](https://github.com/TimSchoenle/TankoVault/compare/v11.1.1...v11.1.2) (2026-10-29)


### Bug Fixes

* **api:** key the cached recommendation shelf on adult visibility ([#593](https://github.com/TimSchoenle/TankoVault/issues/593)) ([a81974b](https://github.com/TimSchoenle/TankoVault/commit/a81974bd88cdc092cc3a6cf8d5e4a48e90fdf552))
* close five defects found in the comment review ([#575](https://github.com/TimSchoenle/TankoVault/issues/575)) ([524f186](https://github.com/TimSchoenle/TankoVault/commit/524f186a3316394ee10ef41bcf8dc3ab930a9432))


### Code Refactoring

* **frontend:** hold every component to 250 lines and split the long ones ([#571](https://github.com/TimSchoenle/TankoVault/issues/571)) ([2ad0d04](https://github.com/TimSchoenle/TankoVault/commit/2ad0d0416a3ffa8d87a8b184527ca8b04bf09a2e))
* **workspace:** split the oversized modules and functions by concern ([#570](https://github.com/TimSchoenle/TankoVault/issues/570)) ([39fe3ea](https://github.com/TimSchoenle/TankoVault/commit/39fe3eaeef026ae6f5d21ab82fdbba1fb35a21ce))


### Dependencies

* **deps:** update rust crate arc-swap to v1.9.3 ([#543](https://github.com/TimSchoenle/TankoVault/issues/543)) ([e8ac45c](https://github.com/TimSchoenle/TankoVault/commit/e8ac45c874b1ed5cf8edb395983802e73f3098de))
* **deps:** update rust crate csp-shell to csp-shell-v0.2.1 ([#549](https://github.com/TimSchoenle/TankoVault/issues/549)) ([90113c5](https://github.com/TimSchoenle/TankoVault/commit/90113c52e1fc9c051d6888e5e421d9a244415b96))
* **deps:** update rust crate scraper to 0.29 ([#555](https://github.com/TimSchoenle/TankoVault/issues/555)) ([3c868a7](https://github.com/TimSchoenle/TankoVault/commit/3c868a7daf49dc6b15f3f0fc21837680387e9777))
* **deps:** update rust crate terrace-config to v0.15.2 ([#540](https://github.com/TimSchoenle/TankoVault/issues/540)) ([2e46b1c](https://github.com/TimSchoenle/TankoVault/commit/2e46b1ccdc2180fb10d5ac5648967b157ac49ce6))
* **deps:** update rust crate tokio to v1.54.1 ([#556](https://github.com/TimSchoenle/TankoVault/issues/556)) ([3dfa15f](https://github.com/TimSchoenle/TankoVault/commit/3dfa15f614faa8d6c9a8dbd930ceadf512fa964c))
* **deps:** update rust crate uuid to v1.29.0 ([#589](https://github.com/TimSchoenle/TankoVault/issues/589)) ([a8bdab9](https://github.com/TimSchoenle/TankoVault/commit/a8bdab9d3d1a0f694b4caf9b28e8507a35c724c7))

## [11.1.1](https://github.com/TimSchoenle/TankoVault/compare/v11.1.0...v11.1.1) (2026-10-27)


### Bug Fixes

* security and performance audit, phases 0 and 1 ([#562](https://github.com/TimSchoenle/TankoVault/issues/562)) ([d87f22c](https://github.com/TimSchoenle/TankoVault/commit/d87f22cbe907353ff0b764165f7f63995ec031d3))


### Build System

* **renovate:** let rust-version follow the toolchain via rust-application ([#545](https://github.com/TimSchoenle/TankoVault/issues/545)) ([a8b5c53](https://github.com/TimSchoenle/TankoVault/commit/a8b5c53b636fb7583d62247c97c25440f9104f72))


### Dependencies

* **deps:** update debian:13-slim docker digest to 62bd423 ([#550](https://github.com/TimSchoenle/TankoVault/issues/550)) ([4618d72](https://github.com/TimSchoenle/TankoVault/commit/4618d729a0963b556af1069814a7b7be8512cd40))
* **deps:** update lukemathwalker/cargo-chef docker tag to latest-rust-1.99.1-alpine ([#539](https://github.com/TimSchoenle/TankoVault/issues/539)) ([aec2bea](https://github.com/TimSchoenle/TankoVault/commit/aec2bea4b2d691aa26fcecdc55b6d7f3db459924))
* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.99.1-alpine docker digest to 2c27e67 ([#551](https://github.com/TimSchoenle/TankoVault/issues/551)) ([5019d8f](https://github.com/TimSchoenle/TankoVault/commit/5019d8f2258af107d0d5d4703d8af02e5a54641d))
* **deps:** update nats:2-alpine docker digest to 7ae34c2 ([#552](https://github.com/TimSchoenle/TankoVault/issues/552)) ([01c6705](https://github.com/TimSchoenle/TankoVault/commit/01c67050ba776d75dd4ad65b5d27ad1b1fd9a8f3))
* **deps:** update redis:8-alpine docker digest to 0bf6577 ([#553](https://github.com/TimSchoenle/TankoVault/issues/553)) ([ea9a545](https://github.com/TimSchoenle/TankoVault/commit/ea9a5452a131edf745af28fc4546778cc11fe8b1))
* **deps:** update rust crate open to v5.4.5 ([#554](https://github.com/TimSchoenle/TankoVault/issues/554)) ([7fe089b](https://github.com/TimSchoenle/TankoVault/commit/7fe089b59ee81668e742d1bbf1620d557aca762e))

## [11.1.0](https://github.com/TimSchoenle/TankoVault/compare/v11.0.5...v11.1.0) (2026-10-19)


### Features

* **matcher:** matching overhaul WP0–WP2 — replay harness, primary-title decisions, title rules ([#535](https://github.com/TimSchoenle/TankoVault/issues/535)) ([2ec30bf](https://github.com/TimSchoenle/TankoVault/commit/2ec30bf6ddf2fcdd16b0b073fe8e24897fda4cdb))
* **matcher:** matching overhaul WP3–WP8 — listing titles, verified enrichment, live timing, orphan cleanup, safe reverts ([#536](https://github.com/TimSchoenle/TankoVault/issues/536)) ([55d0933](https://github.com/TimSchoenle/TankoVault/commit/55d093398f86d7dbb13b521350380c38f93d41a8))


### Dependencies

* **deps:** update nats:2-alpine docker digest to 2ae57df ([#528](https://github.com/TimSchoenle/TankoVault/issues/528)) ([2a4f96c](https://github.com/TimSchoenle/TankoVault/commit/2a4f96cd9d22b7adf6c5c7910c79ffdf3120a0a3))
* **deps:** update rust crate sha2 to v0.11.1 ([#529](https://github.com/TimSchoenle/TankoVault/issues/529)) ([07dccf4](https://github.com/TimSchoenle/TankoVault/commit/07dccf4d8c8b9687c64f8a236eef1de685971bdb))
* **deps:** update rust crate syn to v3.0.9 ([#526](https://github.com/TimSchoenle/TankoVault/issues/526)) ([fa1c9d1](https://github.com/TimSchoenle/TankoVault/commit/fa1c9d1d39f26a28044833a06c794aacef61f980))
* **deps:** update rust crate tokio to v1.53.3 ([#531](https://github.com/TimSchoenle/TankoVault/issues/531)) ([a1896e5](https://github.com/TimSchoenle/TankoVault/commit/a1896e5b28ba87f9582c592414fafd13351bab3c))
* **deps:** update rust to v1.99.1 ([#533](https://github.com/TimSchoenle/TankoVault/issues/533)) ([d79ef0e](https://github.com/TimSchoenle/TankoVault/commit/d79ef0efbf679ae96277d1a8aa0d7e72e25f6a5f))

## [11.0.5](https://github.com/TimSchoenle/TankoVault/compare/v11.0.4...v11.0.5) (2026-10-15)


### Bug Fixes

* **auth:** draw the AES-GCM nonce whole from the CSPRNG ([#500](https://github.com/TimSchoenle/TankoVault/issues/500)) ([17f7f19](https://github.com/TimSchoenle/TankoVault/commit/17f7f19320bc3b88b98cd6834cc07b26c4b964ce))
* **deps:** update terrace-config and terrace-legal ([#487](https://github.com/TimSchoenle/TankoVault/issues/487)) ([2ccb989](https://github.com/TimSchoenle/TankoVault/commit/2ccb98905db2e3e2ceb391985c080396403519ff))


### Dependencies

* **deps:** update rust crate proptest to v1.12.0 ([#521](https://github.com/TimSchoenle/TankoVault/issues/521)) ([3371b3d](https://github.com/TimSchoenle/TankoVault/commit/3371b3d8d3fd852fed06ea1ef3cec86616abb4c5))
* **deps:** update rust crate rustls to v0.23.46 [security] ([#522](https://github.com/TimSchoenle/TankoVault/issues/522)) ([058ce1f](https://github.com/TimSchoenle/TankoVault/commit/058ce1f67e80a8cabee5e8fea975fea208b97b99))
* **deps:** update rust crate serde_json to v1.0.152 ([#520](https://github.com/TimSchoenle/TankoVault/issues/520)) ([1346556](https://github.com/TimSchoenle/TankoVault/commit/13465561a378914ca2ab5994b73994604a7e2505))
* **deps:** update rust crate serde_json to v1.0.154 ([#523](https://github.com/TimSchoenle/TankoVault/issues/523)) ([bb97e1e](https://github.com/TimSchoenle/TankoVault/commit/bb97e1ec062d8f08dec05328d12b5566be37fb89))
* **deps:** update rust crate syn to v3.0.7 ([#519](https://github.com/TimSchoenle/TankoVault/issues/519)) ([7d5d9aa](https://github.com/TimSchoenle/TankoVault/commit/7d5d9aa0f61407a2e3e7f9db0121a5000b3e4c39))
* **deps:** update rust crate syn to v3.0.8 ([#524](https://github.com/TimSchoenle/TankoVault/issues/524)) ([d346b5f](https://github.com/TimSchoenle/TankoVault/commit/d346b5f678973a1946e4ea6c151e01def5f02fa9))
* **deps:** update rust crate tokio-util to v0.7.20 ([#513](https://github.com/TimSchoenle/TankoVault/issues/513)) ([d08d2d8](https://github.com/TimSchoenle/TankoVault/commit/d08d2d83ccb508f9ded830a900d093d6ceeba175))
* **deps:** update rust crate uuid to v1.28.0 ([#518](https://github.com/TimSchoenle/TankoVault/issues/518)) ([7a8ea5b](https://github.com/TimSchoenle/TankoVault/commit/7a8ea5b5d74997c94bbf4867472cc357a008d70a))

## [11.0.4](https://github.com/TimSchoenle/TankoVault/compare/v11.0.3...v11.0.4) (2026-10-07)


### Bug Fixes

* **deps:** update rust crate terrace-legal-markdown to v0.3.1 ([#475](https://github.com/TimSchoenle/TankoVault/issues/475)) ([2ef4542](https://github.com/TimSchoenle/TankoVault/commit/2ef4542d810f6ef1fda3dfe0220d419fe02056c2))


### Miscellaneous

* **deps:** update anchore/sbom-action action to v0.24.3 ([#473](https://github.com/TimSchoenle/TankoVault/issues/473)) ([b7b51f2](https://github.com/TimSchoenle/TankoVault/commit/b7b51f2737c3a70c2772630829643d125ab64fe7))
* **deps:** update docker/dockerfile:1 docker digest to 4edf897 ([#463](https://github.com/TimSchoenle/TankoVault/issues/463)) ([b6635da](https://github.com/TimSchoenle/TankoVault/commit/b6635da29a47b6bddd4275f2cb21967f66d5fb4d))
* **deps:** update oasdiff/oasdiff-action action to v0.1.18 ([#471](https://github.com/TimSchoenle/TankoVault/issues/471)) ([909dab0](https://github.com/TimSchoenle/TankoVault/commit/909dab02166f1bbe50bb54095da0812901d8a365))
* **deps:** update rust crate flate2 to v1.1.10 ([#322](https://github.com/TimSchoenle/TankoVault/issues/322)) ([076e069](https://github.com/TimSchoenle/TankoVault/commit/076e06996f6e465122cc577f62d9b11e6a5bdeba))
* **deps:** update rust crate notify-rust to v4.18.1 ([#456](https://github.com/TimSchoenle/TankoVault/issues/456)) ([995b161](https://github.com/TimSchoenle/TankoVault/commit/995b161044d1271327baa07c835ee4d9bf3cd57e))
* **deps:** update rust crate tokio to v1.53.2 ([#478](https://github.com/TimSchoenle/TankoVault/issues/478)) ([e604565](https://github.com/TimSchoenle/TankoVault/commit/e60456568b222dff9577362d4f67c4e0507f5123))
* **deps:** update rust crate tokio-rustls to v0.26.6 ([#458](https://github.com/TimSchoenle/TankoVault/issues/458)) ([98adbc0](https://github.com/TimSchoenle/TankoVault/commit/98adbc0c0cd0c94f83bbff25d753f00509536eb7))
* **deps:** update rust crate utoipa to v6 ([#444](https://github.com/TimSchoenle/TankoVault/issues/444)) ([310786a](https://github.com/TimSchoenle/TankoVault/commit/310786a192982dba1d76870eb0314e0d7ad092c3))
* **deps:** update rust crate uuid to v1.27.0 ([#477](https://github.com/TimSchoenle/TankoVault/issues/477)) ([fd832e4](https://github.com/TimSchoenle/TankoVault/commit/fd832e4fb0175d2a9a175886219e60cc3c806124))
* **deps:** update rust to v1.99.0 ([#464](https://github.com/TimSchoenle/TankoVault/issues/464)) ([7721ab7](https://github.com/TimSchoenle/TankoVault/commit/7721ab7cc519283e2f472e17456d3da1a3dbbbd3))
* **deps:** update taiki-e/install-action action to v2.87.22 ([#459](https://github.com/TimSchoenle/TankoVault/issues/459)) ([8f35d1b](https://github.com/TimSchoenle/TankoVault/commit/8f35d1b2886111ac49ece4623f51e468a73a9207))
* **deps:** update taiki-e/install-action action to v2.87.23 ([#479](https://github.com/TimSchoenle/TankoVault/issues/479)) ([8993c59](https://github.com/TimSchoenle/TankoVault/commit/8993c59f1974b3383d1ede1298582f968d9775a0))
* **deps:** update taiki-e/install-action action to v2.87.24 ([#486](https://github.com/TimSchoenle/TankoVault/issues/486)) ([ce9de7b](https://github.com/TimSchoenle/TankoVault/commit/ce9de7b7aa364af3476a97ec8bd0ceb6fc19034e))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.26 ([#465](https://github.com/TimSchoenle/TankoVault/issues/465)) ([a4870a1](https://github.com/TimSchoenle/TankoVault/commit/a4870a1af75e29bb1be317efaf9d81fb9af4fa27))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.27 ([#480](https://github.com/TimSchoenle/TankoVault/issues/480)) ([afa89ae](https://github.com/TimSchoenle/TankoVault/commit/afa89ae9647b519c8c2fc6a629a54432aaab668a))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.38 ([#466](https://github.com/TimSchoenle/TankoVault/issues/466)) ([cfd9429](https://github.com/TimSchoenle/TankoVault/commit/cfd9429c2d29f6ec6c86797ad255e9eecbabf4c7))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.39 ([#481](https://github.com/TimSchoenle/TankoVault/issues/481)) ([8e485ef](https://github.com/TimSchoenle/TankoVault/commit/8e485ef160032747e5b1f80755710bddc2dfc700))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.3 ([#460](https://github.com/TimSchoenle/TankoVault/issues/460)) ([b483ba8](https://github.com/TimSchoenle/TankoVault/commit/b483ba8b535f21983ee38d5bb3a0aec1e6f5e2de))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.4 ([#467](https://github.com/TimSchoenle/TankoVault/issues/467)) ([0dcc81d](https://github.com/TimSchoenle/TankoVault/commit/0dcc81d10d78559d563e20f6f078cfa2b0aced3d))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.5 ([#482](https://github.com/TimSchoenle/TankoVault/issues/482)) ([aefde5a](https://github.com/TimSchoenle/TankoVault/commit/aefde5ad289fa5bae70f9aec6f7124093679eafc))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.3 ([#461](https://github.com/TimSchoenle/TankoVault/issues/461)) ([ee71296](https://github.com/TimSchoenle/TankoVault/commit/ee71296a084b50a26d5185b76aa4bab6eca75a49))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.4 ([#468](https://github.com/TimSchoenle/TankoVault/issues/468)) ([065b52c](https://github.com/TimSchoenle/TankoVault/commit/065b52ce4a19b5604e937723785fd4c9f35dc9b9))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.5 ([#483](https://github.com/TimSchoenle/TankoVault/issues/483)) ([b48dbed](https://github.com/TimSchoenle/TankoVault/commit/b48dbed1dfb34f6e2abe35b4ff2006afe4290291))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.11 ([#469](https://github.com/TimSchoenle/TankoVault/issues/469)) ([b409cee](https://github.com/TimSchoenle/TankoVault/commit/b409cee94d4f239d82c5831e3441b8a5c4761497))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.12 ([#484](https://github.com/TimSchoenle/TankoVault/issues/484)) ([89c86fd](https://github.com/TimSchoenle/TankoVault/commit/89c86fd19795cc1c078d42b6d254b78b2144e84d))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.13 ([#462](https://github.com/TimSchoenle/TankoVault/issues/462)) ([c2624b5](https://github.com/TimSchoenle/TankoVault/commit/c2624b5397a20bbf59f5f50804101eb0a07d83d5))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.14 ([#470](https://github.com/TimSchoenle/TankoVault/issues/470)) ([6cff328](https://github.com/TimSchoenle/TankoVault/commit/6cff3289ed42866809a36e2a0ac6f7bb61204830))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.15 ([#485](https://github.com/TimSchoenle/TankoVault/issues/485)) ([3c66ef5](https://github.com/TimSchoenle/TankoVault/commit/3c66ef552f81072aa2695c1d983415e5d207641d))


### Dependencies

* **deps:** lock file maintenance ([#321](https://github.com/TimSchoenle/TankoVault/issues/321)) ([52a4a51](https://github.com/TimSchoenle/TankoVault/commit/52a4a51dad36a03fa49e47cc3025366f1aa63c5f))

## [11.0.3](https://github.com/TimSchoenle/TankoVault/compare/v11.0.2...v11.0.3) (2026-09-30)


### Bug Fixes

* **db:** ingest a registered source into the series it is filed under ([#455](https://github.com/TimSchoenle/TankoVault/issues/455)) ([f686b3b](https://github.com/TimSchoenle/TankoVault/commit/f686b3b2be74b8ada30548f6944728cea0030b3c))
* **deps:** update rust crate minisign-verify to 0.3 ([#453](https://github.com/TimSchoenle/TankoVault/issues/453)) ([458ba86](https://github.com/TimSchoenle/TankoVault/commit/458ba864d2bc5e5309607efff5f0ffd2acd4756b))


### Miscellaneous

* **deps:** update redis:8-alpine docker digest to 3811787 ([#452](https://github.com/TimSchoenle/TankoVault/issues/452)) ([1660590](https://github.com/TimSchoenle/TankoVault/commit/1660590ed1cf0c6a52e33e73eb3688a99f5d2ac0))
* **deps:** update taiki-e/install-action action to v2.87.20 ([#450](https://github.com/TimSchoenle/TankoVault/issues/450)) ([57b501f](https://github.com/TimSchoenle/TankoVault/commit/57b501f1e9d22418dc5c1d4c9fd9c436bae51cfb))
* **deps:** update taiki-e/install-action action to v2.87.21 ([#454](https://github.com/TimSchoenle/TankoVault/issues/454)) ([02da1a0](https://github.com/TimSchoenle/TankoVault/commit/02da1a071c63ddfd4078458b0b62b58e30b54070))

## [11.0.2](https://github.com/TimSchoenle/TankoVault/compare/v11.0.1...v11.0.2) (2026-09-27)


### Bug Fixes

* **bus:** bound the events stream and drop consumed events ([#449](https://github.com/TimSchoenle/TankoVault/issues/449)) ([f584acc](https://github.com/TimSchoenle/TankoVault/commit/f584acce3c7b5cfb892f44bb1fb516286c059fdf))


### Documentation

* resync AGENTS.md, repair source links and tag code fences ([#446](https://github.com/TimSchoenle/TankoVault/issues/446)) ([3d5f624](https://github.com/TimSchoenle/TankoVault/commit/3d5f6246ffefa0889b8b4a9ac82feaeb0facddcf))


### Miscellaneous

* **deps:** update rust crate rand to v0.10.3 ([#439](https://github.com/TimSchoenle/TankoVault/issues/439)) ([b8284db](https://github.com/TimSchoenle/TankoVault/commit/b8284dbf265560e4affaa1007d1fd7298825a329))
* **deps:** update rust crate sentry to v0.49.3 ([#441](https://github.com/TimSchoenle/TankoVault/issues/441)) ([ccb1810](https://github.com/TimSchoenle/TankoVault/commit/ccb1810914c88aa3adbfdc5c20ccd99501a68ed7))
* **deps:** update rust crate thiserror to v2.0.21 ([#448](https://github.com/TimSchoenle/TankoVault/issues/448)) ([5549f66](https://github.com/TimSchoenle/TankoVault/commit/5549f66173830a45c856bd864529460c5f001732))
* **deps:** update rust:1.98.1-bookworm docker digest to 93ce27a ([#437](https://github.com/TimSchoenle/TankoVault/issues/437)) ([6daea06](https://github.com/TimSchoenle/TankoVault/commit/6daea06b46a0e29aed8db5a471684aa811aa3318))
* **deps:** update taiki-e/install-action action to v2.87.17 ([#440](https://github.com/TimSchoenle/TankoVault/issues/440)) ([8530438](https://github.com/TimSchoenle/TankoVault/commit/8530438090ea22e50f58a9e67a038a7cbf84619a))
* **deps:** update taiki-e/install-action action to v2.87.18 ([#442](https://github.com/TimSchoenle/TankoVault/issues/442)) ([3f7754b](https://github.com/TimSchoenle/TankoVault/commit/3f7754b5e1d714a3a4663463f3ff4897ab30ab4c))
* **deps:** update taiki-e/install-action action to v2.87.19 ([#445](https://github.com/TimSchoenle/TankoVault/issues/445)) ([834d456](https://github.com/TimSchoenle/TankoVault/commit/834d4568e5d98ad25613cabd0dffd575e6e05466))

## [11.0.1](https://github.com/TimSchoenle/TankoVault/compare/v11.0.0...v11.0.1) (2026-09-22)


### Build System

* **deps:** update terrace-config to v0.13.0 and terrace-legal to v0.3.0 ([#435](https://github.com/TimSchoenle/TankoVault/issues/435)) ([f374d84](https://github.com/TimSchoenle/TankoVault/commit/f374d84dc8504d850c802e1f9164fd5b9de369e5))


### Miscellaneous

* **deps:** update debian:13-slim docker digest to a99cfc5 ([#434](https://github.com/TimSchoenle/TankoVault/issues/434)) ([8ae26b5](https://github.com/TimSchoenle/TankoVault/commit/8ae26b5fa14fcb4652989f7d954f6a4c0d9e3f43))
* **deps:** update lukemathwalker/cargo-chef:latest-rust-1.98.1-alpine docker digest to 32e64f0 ([#436](https://github.com/TimSchoenle/TankoVault/issues/436)) ([0781a05](https://github.com/TimSchoenle/TankoVault/commit/0781a0515809a60db15d26229cf74b56dece3864))
* **deps:** update taiki-e/install-action action to v2.87.15 ([#431](https://github.com/TimSchoenle/TankoVault/issues/431)) ([8ed2eda](https://github.com/TimSchoenle/TankoVault/commit/8ed2eda42db626a2223745aa52077b4aa3ce4afc))
* **deps:** update taiki-e/install-action action to v2.87.16 ([#433](https://github.com/TimSchoenle/TankoVault/issues/433)) ([f1eca6b](https://github.com/TimSchoenle/TankoVault/commit/f1eca6b9c0832fde6940eaab46dcc1fcca39018d))

## [11.0.0](https://github.com/TimSchoenle/TankoVault/compare/v10.1.3...v11.0.0) (2026-09-21)


### ⚠ BREAKING CHANGES

* **legal:** serve legal documents through terrace-legal ([#430](https://github.com/TimSchoenle/TankoVault/issues/430))

### Features

* **legal:** serve legal documents through terrace-legal ([#430](https://github.com/TimSchoenle/TankoVault/issues/430)) ([eb4338d](https://github.com/TimSchoenle/TankoVault/commit/eb4338d428c06a80f08bdc22e78e11628be0daf1))


### CI

* **workflows:** reference in-repo actions with self-repository syntax ([#425](https://github.com/TimSchoenle/TankoVault/issues/425)) ([fa303f3](https://github.com/TimSchoenle/TankoVault/commit/fa303f36f07871c40196710b97ae2e9c1271384b))


### Miscellaneous

* **deps:** update nats:2-alpine docker digest to ac8f88a ([#428](https://github.com/TimSchoenle/TankoVault/issues/428)) ([ff34870](https://github.com/TimSchoenle/TankoVault/commit/ff34870740a2bc7c1ae022b6177c4e0c21977c03))
* **deps:** update redis:8-alpine docker digest to bd999b5 ([#429](https://github.com/TimSchoenle/TankoVault/issues/429)) ([cecf723](https://github.com/TimSchoenle/TankoVault/commit/cecf723f9f87fcbe77d6460de36b03a71e3a4e58))
* **deps:** update rust crate syn to v3.0.6 ([#424](https://github.com/TimSchoenle/TankoVault/issues/424)) ([630522a](https://github.com/TimSchoenle/TankoVault/commit/630522ac15712a284c6c759e6c9f5f0fc1bbbc00))
* **deps:** update taiki-e/install-action action to v2.87.14 ([#426](https://github.com/TimSchoenle/TankoVault/issues/426)) ([ec9de5c](https://github.com/TimSchoenle/TankoVault/commit/ec9de5c89f472ff4b145f29fa4d3e0965f9268eb))

## [10.1.3](https://github.com/TimSchoenle/TankoVault/compare/v10.1.2...v10.1.3) (2026-09-20)


### Bug Fixes

* **console:** reach every merge in the merges section ([#422](https://github.com/TimSchoenle/TankoVault/issues/422)) ([38b58d3](https://github.com/TimSchoenle/TankoVault/commit/38b58d31404c84a6e9d6908e2928ced9e0ade541))


### Miscellaneous

* **deps:** update docker/setup-buildx-action action to v4.4.1 ([#420](https://github.com/TimSchoenle/TankoVault/issues/420)) ([55fbc31](https://github.com/TimSchoenle/TankoVault/commit/55fbc31c41e60e15b42649c7875e52bef486829a))
* **deps:** update rust crate jsonwebtoken to v11.1.0 ([#421](https://github.com/TimSchoenle/TankoVault/issues/421)) ([a3ac67a](https://github.com/TimSchoenle/TankoVault/commit/a3ac67a5999129d05ef01a73a0c4421685d0106a))

## [10.1.2](https://github.com/TimSchoenle/TankoVault/compare/v10.1.1...v10.1.2) (2026-09-19)


### Bug Fixes

* **api:** run the catalogue purge detached from the request ([#418](https://github.com/TimSchoenle/TankoVault/issues/418)) ([690acf4](https://github.com/TimSchoenle/TankoVault/commit/690acf4262e7f2923defb72229d4b45e369164e0))

## [10.1.1](https://github.com/TimSchoenle/TankoVault/compare/v10.1.0...v10.1.1) (2026-09-19)


### Bug Fixes

* **db:** index every foreign key onto the catalogue ([#416](https://github.com/TimSchoenle/TankoVault/issues/416)) ([9402c0a](https://github.com/TimSchoenle/TankoVault/commit/9402c0a92d3c1454f32eae62c2ca4e0c77373c93))
* **db:** index the foreign keys parent deletes cascade through ([#417](https://github.com/TimSchoenle/TankoVault/issues/417)) ([0133653](https://github.com/TimSchoenle/TankoVault/commit/0133653533070e7afecba84697fbeaf9bb374c22))


### Miscellaneous

* **deps:** update all non-major action updates ([c19a90c](https://github.com/TimSchoenle/TankoVault/commit/c19a90c981acd3f442bc526eb9d8a21b55ff4ee5))
* **deps:** update all non-major action updates ([#414](https://github.com/TimSchoenle/TankoVault/issues/414)) ([c19a90c](https://github.com/TimSchoenle/TankoVault/commit/c19a90c981acd3f442bc526eb9d8a21b55ff4ee5))
* **deps:** update all non-major action updates (minor) ([#415](https://github.com/TimSchoenle/TankoVault/issues/415)) ([b1766d9](https://github.com/TimSchoenle/TankoVault/commit/b1766d916185ed92ac183744fe961c7c4d807dfc))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.25 ([#409](https://github.com/TimSchoenle/TankoVault/issues/409)) ([18808f9](https://github.com/TimSchoenle/TankoVault/commit/18808f9ebb2cbb79ed7649e5913efc2018b0526d))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.37 ([#410](https://github.com/TimSchoenle/TankoVault/issues/410)) ([1c2f292](https://github.com/TimSchoenle/TankoVault/commit/1c2f29224eb221650e20369b739c3f39a0e8c324))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.10 ([#412](https://github.com/TimSchoenle/TankoVault/issues/412)) ([68c14a5](https://github.com/TimSchoenle/TankoVault/commit/68c14a591c68d95a8f4696206fd25a298d2be740))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.12 ([#413](https://github.com/TimSchoenle/TankoVault/issues/413)) ([86d117f](https://github.com/TimSchoenle/TankoVault/commit/86d117fac50d859355d6b742bad3195cb21db991))

## [10.1.0](https://github.com/TimSchoenle/TankoVault/compare/v10.0.1...v10.1.0) (2026-09-17)


### Features

* **api:** add portable watchlist backup and restore ([#408](https://github.com/TimSchoenle/TankoVault/issues/408)) ([f76c4ea](https://github.com/TimSchoenle/TankoVault/commit/f76c4eae3b05bfd86c4720846920d068dbdf2ebb))


### Miscellaneous

* **deps:** update oasdiff/oasdiff-action action to v0.1.16 ([#407](https://github.com/TimSchoenle/TankoVault/issues/407)) ([821e251](https://github.com/TimSchoenle/TankoVault/commit/821e25119b1a6eca2d2a7ada84d49f9dfc2853f4))
* **deps:** update rust crate i18nrs to v0.1.10 ([#400](https://github.com/TimSchoenle/TankoVault/issues/400)) ([a419f8d](https://github.com/TimSchoenle/TankoVault/commit/a419f8d04824e3e81107ad0ba46a3b88db585da2))
* **deps:** update taiki-e/install-action action to v2.87.12 ([#401](https://github.com/TimSchoenle/TankoVault/issues/401)) ([2440e4b](https://github.com/TimSchoenle/TankoVault/commit/2440e4bab5b001c64e4a9465290b3641fa6ca423))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.24 ([#403](https://github.com/TimSchoenle/TankoVault/issues/403)) ([7eebd1d](https://github.com/TimSchoenle/TankoVault/commit/7eebd1ded593cd4c3ddbcc9f40f79d3cd7abdac7))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.2 ([#404](https://github.com/TimSchoenle/TankoVault/issues/404)) ([7070675](https://github.com/TimSchoenle/TankoVault/commit/70706754a4a191f03c9871326a948b30b46dcb34))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.2 ([#405](https://github.com/TimSchoenle/TankoVault/issues/405)) ([8f92d73](https://github.com/TimSchoenle/TankoVault/commit/8f92d737cd400dbea40100f7310bdd7d02be46b1))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.11 ([#406](https://github.com/TimSchoenle/TankoVault/issues/406)) ([67b2de0](https://github.com/TimSchoenle/TankoVault/commit/67b2de064f78320408de97c53ffc95f66ce8c732))

## [10.0.1](https://github.com/TimSchoenle/TankoVault/compare/v10.0.0...v10.0.1) (2026-09-15)


### Bug Fixes

* **db:** lock series exclusively so migration 0060's backfill cannot deadlock ([#398](https://github.com/TimSchoenle/TankoVault/issues/398)) ([635560d](https://github.com/TimSchoenle/TankoVault/commit/635560da9b27c06c4f628ab6b659f0a4369faf02))

## [10.0.0](https://github.com/TimSchoenle/TankoVault/compare/v9.0.0...v10.0.0) (2026-09-15)


### ⚠ BREAKING CHANGES

* **db:** halve chapter storage and bound the unchecked inputs ([#240](https://github.com/TimSchoenle/TankoVault/issues/240))
* **api-client:** read the nullable schema fields the API actually sends ([#198](https://github.com/TimSchoenle/TankoVault/issues/198))
* **providers:** keep built-in presets in step with the build, and let operators break away ([#194](https://github.com/TimSchoenle/TankoVault/issues/194))
* **adapters:** onboard fifteen sources, model paid early access, and fix the catalogue caps that truncated scans ([#186](https://github.com/TimSchoenle/TankoVault/issues/186))
* **config:** move branding and copyright into a [branding] config block ([#190](https://github.com/TimSchoenle/TankoVault/issues/190))
* **internal:** give every inter-service caller its own identity and type the sync contract ([#183](https://github.com/TimSchoenle/TankoVault/issues/183))
* **catalogue,recsys:** gate adult content behind a deployment flag and a per-reader opt-in ([#129](https://github.com/TimSchoenle/TankoVault/issues/129))
* **notifications:** readable rows, grouping, and preferences that gate delivery ([#117](https://github.com/TimSchoenle/TankoVault/issues/117))
* replace FlareSolverr with TRAWL as the solver back-end ([#55](https://github.com/TimSchoenle/TankoVault/issues/55))

### Features

* **adapters:** add 58 provider presets, verified end to end ([#300](https://github.com/TimSchoenle/TankoVault/issues/300)) ([ec916b0](https://github.com/TimSchoenle/TankoVault/commit/ec916b0887585e12e8fe797c1ba894887ea87310))
* **adapters:** drop the comick preset and its adapter ([#206](https://github.com/TimSchoenle/TankoVault/issues/206)) ([3040a2f](https://github.com/TimSchoenle/TankoVault/commit/3040a2f32b860ab0552ea651ff146ff87cadee62))
* **adapters:** onboard fifteen sources, model paid early access, and fix the catalogue caps that truncated scans ([#186](https://github.com/TimSchoenle/TankoVault/issues/186)) ([bdd5326](https://github.com/TimSchoenle/TankoVault/commit/bdd5326dd6eb802d8e795f7cf6cca1a4cbd39ca0))
* **adapters:** onboard thirty sources, and fix the family defaults that silently truncated scans ([#207](https://github.com/TimSchoenle/TankoVault/issues/207)) ([f4b5863](https://github.com/TimSchoenle/TankoVault/commit/f4b5863f76b5bbdbc8144d0cbb9dfff1010ece0e))
* **adapters:** remove the manhuarm source ([#332](https://github.com/TimSchoenle/TankoVault/issues/332)) ([4a7d1d0](https://github.com/TimSchoenle/TankoVault/commit/4a7d1d01053c95fb7d141d2eb8a1142d476d9b07))
* **adapters:** retire 31 low-quality built-in providers ([#386](https://github.com/TimSchoenle/TankoVault/issues/386)) ([d85b316](https://github.com/TimSchoenle/TankoVault/commit/d85b316708a004ed96d15e8c5f33175bdb257ea7))
* add 2fa ([#139](https://github.com/TimSchoenle/TankoVault/issues/139)) ([288ace0](https://github.com/TimSchoenle/TankoVault/commit/288ace009fef068d7188d263406d0c95a52cfceb))
* add anilist meta enrincher ([#3](https://github.com/TimSchoenle/TankoVault/issues/3)) ([39346df](https://github.com/TimSchoenle/TankoVault/commit/39346df2fdc24882c4636efd9c687d04e4092dff))
* add chapter adapter outlier detection ([9cc7560](https://github.com/TimSchoenle/TankoVault/commit/9cc7560395ab2f1f9cdd78c2832aec8603e868dc))
* add file-backed configuration layers ([31cd512](https://github.com/TimSchoenle/TankoVault/commit/31cd5127731720c7ffeb85f5ab9669a2ba16b5fd))
* add independent read history tracking feature ([#2](https://github.com/TimSchoenle/TankoVault/issues/2)) ([002f9a6](https://github.com/TimSchoenle/TankoVault/commit/002f9a642c4c670ee20cc8c0a403520a97ac2c4e))
* add passkey support ([7dbd7c7](https://github.com/TimSchoenle/TankoVault/commit/7dbd7c7f86f0e8a7ce0b7ac05f7e91e6221efe32))
* add prototype ([09a7c06](https://github.com/TimSchoenle/TankoVault/commit/09a7c0665cb196d8ee166d2b3ad1fcb9262c04c0))
* **api,frontend:** let readers choose which source a series opens on ([#127](https://github.com/TimSchoenle/TankoVault/issues/127)) ([d0e6dd5](https://github.com/TimSchoenle/TankoVault/commit/d0e6dd59de3ac855e63d7363056ea844051483cd))
* **api:** give the super user a stored grant for every capability at startup ([#155](https://github.com/TimSchoenle/TankoVault/issues/155)) ([b998d24](https://github.com/TimSchoenle/TankoVault/commit/b998d2402c73560593057632396f3aabc844fe52))
* **api:** lock the whole deployment behind an account with accounts.required ([#188](https://github.com/TimSchoenle/TankoVault/issues/188)) ([9e393f2](https://github.com/TimSchoenle/TankoVault/commit/9e393f2b5b6cc79049dceb08fa132365c0626605))
* **api:** reconcile the deployment's super user at startup ([#154](https://github.com/TimSchoenle/TankoVault/issues/154)) ([806ff30](https://github.com/TimSchoenle/TankoVault/commit/806ff30f4e18a42393b26f737b3e8db7ff9a3aeb))
* **api:** track a series when a chapter is marked read ([#289](https://github.com/TimSchoenle/TankoVault/issues/289)) ([1f4f5dc](https://github.com/TimSchoenle/TankoVault/commit/1f4f5dc77cf662973c55b49c619afbaa4251e46c))
* **auth:** make the step-up prompt a modal that resumes what it interrupted ([#176](https://github.com/TimSchoenle/TankoVault/issues/176)) ([9d78962](https://github.com/TimSchoenle/TankoVault/commit/9d789621ed77909655f74e4a6eda0b4d29bca77f))
* **catalogue,recsys:** gate adult content behind a deployment flag and a per-reader opt-in ([#129](https://github.com/TimSchoenle/TankoVault/issues/129)) ([2feeb24](https://github.com/TimSchoenle/TankoVault/commit/2feeb24db5d64d4da24caa0b9324889cd42aff45))
* **ci:** publish only the images a release changed ([#61](https://github.com/TimSchoenle/TankoVault/issues/61)) ([4f3d4df](https://github.com/TimSchoenle/TankoVault/commit/4f3d4dffb61d2e807bbfd9634e9f691731ae2b38))
* **client:** let the server name the update channel it supports ([#199](https://github.com/TimSchoenle/TankoVault/issues/199)) ([8a1a104](https://github.com/TimSchoenle/TankoVault/commit/8a1a1048ec01f8b477565ee7430ab994a1d35720))
* **config:** move branding and copyright into a [branding] config block ([#190](https://github.com/TimSchoenle/TankoVault/issues/190)) ([ac48306](https://github.com/TimSchoenle/TankoVault/commit/ac483061c65f0a80287914d270dbc4868a1ac1bc))
* **config:** take terrace-config v0.9.0, and split the writer from the gate ([#257](https://github.com/TimSchoenle/TankoVault/issues/257)) ([8876523](https://github.com/TimSchoenle/TankoVault/commit/8876523045852d93b7aab140d5df42dd898d3211))
* **config:** update terrace-config to 0.5.0 and generate the README ([#244](https://github.com/TimSchoenle/TankoVault/issues/244)) ([da04d40](https://github.com/TimSchoenle/TankoVault/commit/da04d4093f48d00c41eaa03116f1c071353627fd))
* **console:** catalogue maintenance — bulk delete, purge, and three console fixes ([#146](https://github.com/TimSchoenle/TankoVault/issues/146)) ([e01bd9d](https://github.com/TimSchoenle/TankoVault/commit/e01bd9db537130697b3364d62ac1436969e24066))
* **console:** make the scan queue's filters real and show what a run is doing ([#164](https://github.com/TimSchoenle/TankoVault/issues/164)) ([e303f1b](https://github.com/TimSchoenle/TankoVault/commit/e303f1b09a5d6bd38afcff99c180c7d77a48063e))
* **console:** operator console v2 — phases 1–3 ([#106](https://github.com/TimSchoenle/TankoVault/issues/106)) ([b433660](https://github.com/TimSchoenle/TankoVault/commit/b43366091155401d5f3f1a6daee869b19fcea412))
* **console:** run the whole-catalogue sweep to the end ([#269](https://github.com/TimSchoenle/TankoVault/issues/269)) ([ba8483b](https://github.com/TimSchoenle/TankoVault/commit/ba8483bc38eeb1865a243e6005f08dfa41ebbdf5))
* **console:** sweep the whole catalogue from the merge panel ([#260](https://github.com/TimSchoenle/TankoVault/issues/260)) ([471ffbc](https://github.com/TimSchoenle/TankoVault/commit/471ffbcfd1ad1c09e89996e77b54d5ebe7b20713))
* **console:** tune the automatic-merge policy from the merge panel ([#259](https://github.com/TimSchoenle/TankoVault/issues/259)) ([7bac0d2](https://github.com/TimSchoenle/TankoVault/commit/7bac0d22d832ff206cb94fa4fcf74b36311b1150))
* **deploy:** publish a configuration contract from every service image ([#251](https://github.com/TimSchoenle/TankoVault/issues/251)) ([fcb1ebe](https://github.com/TimSchoenle/TankoVault/commit/fcb1ebed0091e7a3e8da1e3454bfb0053c6f32e9))
* **desktop:** log to disk and write a crash report on panic ([#238](https://github.com/TimSchoenle/TankoVault/issues/238)) ([9953063](https://github.com/TimSchoenle/TankoVault/commit/9953063a17dc7f2eb6eee842d0717757d86cbb81))
* **domain,api:** give the installer's first account a super user grant ([#135](https://github.com/TimSchoenle/TankoVault/issues/135)) ([8416fd4](https://github.com/TimSchoenle/TankoVault/commit/8416fd418bd3d5dcffb303e5c2ea6b9b7663efdd))
* **Email:** add proper email features ([#5](https://github.com/TimSchoenle/TankoVault/issues/5)) ([c0c0dce](https://github.com/TimSchoenle/TankoVault/commit/c0c0dced3e3c1b6d40eb9ae7133919bdfa0211e1))
* **frontend:** accept a security key at the confirm-it-is-you prompt ([#148](https://github.com/TimSchoenle/TankoVault/issues/148)) ([8a94d8d](https://github.com/TimSchoenle/TankoVault/commit/8a94d8d0bb6f2f7da6e3e4f44a25a57051d715f5))
* **frontend:** admit cloudflare's edge-injected scripts behind two csp flags ([#149](https://github.com/TimSchoenle/TankoVault/issues/149)) ([f7e06c2](https://github.com/TimSchoenle/TankoVault/commit/f7e06c2af3083d40d4238ef7e8fae4f2403331e3))
* **frontend:** build and publish a native desktop client ([#113](https://github.com/TimSchoenle/TankoVault/issues/113)) ([a213bc0](https://github.com/TimSchoenle/TankoVault/commit/a213bc092c5c9c551246bc0b0e33c087d0c1dd8a))
* **frontend:** close the design audit's improvement backlog ([#290](https://github.com/TimSchoenle/TankoVault/issues/290)) ([1be25f3](https://github.com/TimSchoenle/TankoVault/commit/1be25f37d1ea85e950552d51b7e1de568b112ae7))
* **frontend:** fix the console's filters and rework search, discovery and the shelf ([#180](https://github.com/TimSchoenle/TankoVault/issues/180)) ([4c9eb55](https://github.com/TimSchoenle/TankoVault/commit/4c9eb5559932599da7a42701f5df1f8934b7bc90))
* **Frontend:** improve anilink syncing ([e4e5719](https://github.com/TimSchoenle/TankoVault/commit/e4e5719fa9a48c1c5e58a923fe23b83eb1a157c6))
* **frontend:** installer options, an in-app autostart switch, and a theme-aware scrollbar ([#136](https://github.com/TimSchoenle/TankoVault/issues/136)) ([76a09e1](https://github.com/TimSchoenle/TankoVault/commit/76a09e1df7b939cd0252d7799e2ba6e6ae8a7c52))
* **frontend:** keep the desktop client in the tray, and reopen it after an update ([#150](https://github.com/TimSchoenle/TankoVault/issues/150)) ([69e5ad9](https://github.com/TimSchoenle/TankoVault/commit/69e5ad9fc17a175f036254eedff4e6def3821ddd))
* **frontend:** keep the desktop refresh credential in the OS keyring ([#121](https://github.com/TimSchoenle/TankoVault/issues/121)) ([3c895ed](https://github.com/TimSchoenle/TankoVault/commit/3c895ed83d1f187b3d7acafa588c600e53414e09))
* **frontend:** page discover on a scroll sentinel and address the position ([#137](https://github.com/TimSchoenle/TankoVault/issues/137)) ([ccd7182](https://github.com/TimSchoenle/TankoVault/commit/ccd7182a53d325d9296a442cd5dacfdfe463d64b))
* **frontend:** render the third-party notices as a screen ([#285](https://github.com/TimSchoenle/TankoVault/issues/285)) ([42b4078](https://github.com/TimSchoenle/TankoVault/commit/42b4078501f3c1b795df38e94eb74e4feb71b7b6))
* **frontend:** show what a release changed when the desktop client updates ([#297](https://github.com/TimSchoenle/TankoVault/issues/297)) ([a944257](https://github.com/TimSchoenle/TankoVault/commit/a9442578c365ac9ab00d0feddfd2d268475d0ed9))
* **Frontend:** start implementing anilist sync feature ([b6e35a1](https://github.com/TimSchoenle/TankoVault/commit/b6e35a130e2bd1d50f452440ccdc07edfcb01be2))
* **frontend:** update the desktop client from the github releases ([#132](https://github.com/TimSchoenle/TankoVault/issues/132)) ([9d22618](https://github.com/TimSchoenle/TankoVault/commit/9d22618aedca620a804a0bf9083a797faf6935bf))
* improve crawler through wreq ([c879cd0](https://github.com/TimSchoenle/TankoVault/commit/c879cd04ba1c68140bb7253580c279f4261f1b91))
* **internal:** give every inter-service caller its own identity and type the sync contract ([#183](https://github.com/TimSchoenle/TankoVault/issues/183)) ([84f69f0](https://github.com/TimSchoenle/TankoVault/commit/84f69f08215173357f2e52a206597fe6643c8bb4))
* layout at scale, a bottom tab bar, and operator-published legal documents ([#68](https://github.com/TimSchoenle/TankoVault/issues/68)) ([43837ad](https://github.com/TimSchoenle/TankoVault/commit/43837ad749a3530d9b77b495b417cd885649ce3d))
* **matching,sync:** journal every automatic merge and sync decision, and make both revertible ([#120](https://github.com/TimSchoenle/TankoVault/issues/120)) ([789c828](https://github.com/TimSchoenle/TankoVault/commit/789c828a9400e7ceee8560c0b376323817d53ab4))
* **notifications:** readable rows, grouping, and preferences that gate delivery ([#117](https://github.com/TimSchoenle/TankoVault/issues/117)) ([c07ace7](https://github.com/TimSchoenle/TankoVault/commit/c07ace7842074eea5409041a126211c2d9753438))
* **observability:** a described metric catalogue, 23 new metrics, and a gate on both ([#66](https://github.com/TimSchoenle/TankoVault/issues/66)) ([7838410](https://github.com/TimSchoenle/TankoVault/commit/7838410bb62986d6102db312847b1fe6a0229b87))
* **providers:** keep built-in presets in step with the build, and let operators break away ([#194](https://github.com/TimSchoenle/TankoVault/issues/194)) ([b536e25](https://github.com/TimSchoenle/TankoVault/commit/b536e2501771baa0d35f2fd4c8b595c3c98da411))
* **recsys:** the suggestion-system design, pgvector, and a guard on merges ([#72](https://github.com/TimSchoenle/TankoVault/issues/72)) ([5d8eaf4](https://github.com/TimSchoenle/TankoVault/commit/5d8eaf400d4b8663e483b5d020937cd5d051b846))
* **recsys:** wire every published recommendation surface into the SPA ([#91](https://github.com/TimSchoenle/TankoVault/issues/91)) ([f2e6ab7](https://github.com/TimSchoenle/TankoVault/commit/f2e6ab7559409d80a3e7c31d22de247ba52ee0ee))
* replace FlareSolverr with TRAWL as the solver back-end ([#55](https://github.com/TimSchoenle/TankoVault/issues/55)) ([646cd03](https://github.com/TimSchoenle/TankoVault/commit/646cd03309639ec19f43ebd1a601cf9e1a6fa98f))
* reverse a merge from its own console section, act on a series from Tracking ([#291](https://github.com/TimSchoenle/TankoVault/issues/291)) ([3acd61b](https://github.com/TimSchoenle/TankoVault/commit/3acd61b0e4980f9470bc06ba57fa8e66a639291c))
* **scan:** report the stage a run is in and why it is taking that long ([#172](https://github.com/TimSchoenle/TankoVault/issues/172)) ([ecda051](https://github.com/TimSchoenle/TankoVault/commit/ecda0514eb5b5d5a651060caf69db0d6cab06595))
* **scan:** tell a provider's refusal from its answer, and stop re-asking a broken one ([#219](https://github.com/TimSchoenle/TankoVault/issues/219)) ([d57a68d](https://github.com/TimSchoenle/TankoVault/commit/d57a68d8a3742cbdd154bcc1186cb6eaad6acee3))
* **service:** add optional per-service Sentry error reporting and tracing ([#273](https://github.com/TimSchoenle/TankoVault/issues/273)) ([8a7a72d](https://github.com/TimSchoenle/TankoVault/commit/8a7a72d025eef57c4217b17f58fbb02ceb0bfd48))
* smart merge duplicated entries from the same adapter ([e68fef5](https://github.com/TimSchoenle/TankoVault/commit/e68fef5307948367b96d6519ff3953cc9e1b888f))
* update terrace to 0.10.0 and opt in to new nested feature ([#328](https://github.com/TimSchoenle/TankoVault/issues/328)) ([8623ed6](https://github.com/TimSchoenle/TankoVault/commit/8623ed6e00d508d550eee52fe275042cc93bd55f))
* update terrace to 0.11.0 ([#349](https://github.com/TimSchoenle/TankoVault/issues/349)) ([455d661](https://github.com/TimSchoenle/TankoVault/commit/455d6610d091264e7487c32389e0e866fe2cdf9b))


### Bug Fixes

* **Adapter:** kunmanga missing entries ([f3750e8](https://github.com/TimSchoenle/TankoVault/commit/f3750e84371f9fc5edd944d14fbc7550e4391623))
* **adapters:** drop prose novels from provider listings ([#335](https://github.com/TimSchoenle/TankoVault/issues/335)) ([113bd76](https://github.com/TimSchoenle/TankoVault/commit/113bd765eab34fc7f9a5493e3bdadc20b6b52ad1))
* **Adapters:** mandara full scan detection ([f75adfa](https://github.com/TimSchoenle/TankoVault/commit/f75adfa445264ad7b46242c7dc89f3f06aaafda1))
* **adapters:** read asura early access from is_premium and the window ([#239](https://github.com/TimSchoenle/TankoVault/issues/239)) ([826b4dd](https://github.com/TimSchoenle/TankoVault/commit/826b4ddc66880af9a320df6cb89918aba2a2928a))
* **adapters:** read kunmanga's latest feed from the updates slider ([#114](https://github.com/TimSchoenle/TankoVault/issues/114)) ([3efc407](https://github.com/TimSchoenle/TankoVault/commit/3efc407b51836fdd0b04b3e480c4ed7dc602d47d))
* **adapters:** read the coin badge as a chapter lock on rokaricomics ([#292](https://github.com/TimSchoenle/TankoVault/issues/292)) ([dd93805](https://github.com/TimSchoenle/TankoVault/commit/dd938056c3111fe6153edfff47b96f775e51b8a2))
* **adapters:** read the table-shaped mangathemesia info block ([#293](https://github.com/TimSchoenle/TankoVault/issues/293)) ([299c12b](https://github.com/TimSchoenle/TankoVault/commit/299c12bfc0f3389a9ee1a0b1603a48c962897a00))
* **adapters:** unbreak witchscans and the keyoapp family ([#237](https://github.com/TimSchoenle/TankoVault/issues/237)) ([6bced46](https://github.com/TimSchoenle/TankoVault/commit/6bced46058845ccd9e43ff858870c4808d754d06))
* **api-client:** read the nullable schema fields the API actually sends ([#198](https://github.com/TimSchoenle/TankoVault/issues/198)) ([2a9c00f](https://github.com/TimSchoenle/TankoVault/commit/2a9c00f3dbfb54360193e001d7abeee50abb8926))
* **api:** count a merged series once on Home and in Discover ([#295](https://github.com/TimSchoenle/TankoVault/issues/295)) ([f239ba4](https://github.com/TimSchoenle/TankoVault/commit/f239ba4a0045c7a9e3b4444d71728333a2d8f8a5))
* **api:** serve every source's chapters in one request ([#348](https://github.com/TimSchoenle/TankoVault/issues/348)) ([060c489](https://github.com/TimSchoenle/TankoVault/commit/060c489b42baa00d3057cec5c0542dc4d56a0793))
* **api:** stop publishing the domain scan run under the ScanRun schema ([#392](https://github.com/TimSchoenle/TankoVault/issues/392)) ([68d86ac](https://github.com/TimSchoenle/TankoVault/commit/68d86ac68eb04ed734a721462f2bd5247bdc830b))
* **Auth:** invalid season token invalidation ([b409dbb](https://github.com/TimSchoenle/TankoVault/commit/b409dbbf001ba7fdda1464d05e49fa4e207ece96))
* ci failures ([4aaecbb](https://github.com/TimSchoenle/TankoVault/commit/4aaecbb9ae6a346fda4da61053145c99ff5c779e))
* **ci:** attach the contract by name and poll for its referrer ([#254](https://github.com/TimSchoenle/TankoVault/issues/254)) ([d3a775e](https://github.com/TimSchoenle/TankoVault/commit/d3a775eac73f85bd11d4ebf33121078c5a4472c7))
* **ci:** make the desktop release actually ship ([#124](https://github.com/TimSchoenle/TankoVault/issues/124)) ([906a49f](https://github.com/TimSchoenle/TankoVault/commit/906a49f71d6e16d257ad2b27a4675945c6617cde))
* **ci:** name the registry in every Docker Hub image reference ([#255](https://github.com/TimSchoenle/TankoVault/issues/255)) ([9c17961](https://github.com/TimSchoenle/TankoVault/commit/9c1796167e18815051a8875a1cd9a237050cdd50))
* **ci:** retry the release's by-digest push past GHCR's throttled token ([#133](https://github.com/TimSchoenle/TankoVault/issues/133)) ([4fed264](https://github.com/TimSchoenle/TankoVault/commit/4fed264923e44c34e903ac5aea2bbc736db6f6f5))
* **ci:** retry the release's registry calls past GHCR throttling ([#128](https://github.com/TimSchoenle/TankoVault/issues/128)) ([7f27c14](https://github.com/TimSchoenle/TankoVault/commit/7f27c145c45f1d47f1251529e14e2369be0f1e28))
* **ci:** split release-please's tagging pass from its pull-request pass ([#140](https://github.com/TimSchoenle/TankoVault/issues/140)) ([785ce01](https://github.com/TimSchoenle/TankoVault/commit/785ce01d2c4df3f9d48ab42ffd8ca2757bf1d0d7))
* **ci:** sync the 1.2.1 generated artefacts and stop the release PR losing its own fixups ([#73](https://github.com/TimSchoenle/TankoVault/issues/73)) ([82322ab](https://github.com/TimSchoenle/TankoVault/commit/82322ab65538a7d9833162cc379d3737504a3dd7))
* config symlink handling and test ([085f8d7](https://github.com/TimSchoenle/TankoVault/commit/085f8d7222f14e51bf1418ae971997d148bcdcfc))
* **console:** ask for the second factor instead of reporting a permission error ([#157](https://github.com/TimSchoenle/TankoVault/issues/157)) ([bdf940e](https://github.com/TimSchoenle/TankoVault/commit/bdf940eea6833f58d137a52f60bda8d19d862ce1))
* **control-plane:** coalesce scan runs so one provider cannot clog the queue ([#168](https://github.com/TimSchoenle/TankoVault/issues/168)) ([871276b](https://github.com/TimSchoenle/TankoVault/commit/871276b79c5195f58c5d7e3c6ea2ae8fd761be5b))
* **control-plane:** invalidate taste profiles for what an incremental build re-extracts ([#220](https://github.com/TimSchoenle/TankoVault/issues/220)) ([d6184b0](https://github.com/TimSchoenle/TankoVault/commit/d6184b0ee4e1c9b1aef14d55f5913ca75d9d151f))
* correctly calculate new chapters ([72908dd](https://github.com/TimSchoenle/TankoVault/commit/72908ddb8d0fbe6bf1e71ccdd417f38f7785ee0c))
* correctly isolate config contracts on a per service level ([#351](https://github.com/TimSchoenle/TankoVault/issues/351)) ([22570cd](https://github.com/TimSchoenle/TankoVault/commit/22570cd3ece909b21b9f3f21a0e960945c7b774e))
* **db:** clear the dense indices in their own statement ([#118](https://github.com/TimSchoenle/TankoVault/issues/118)) ([6d47743](https://github.com/TimSchoenle/TankoVault/commit/6d477435a9a85193ef368e85dc6bbe668a7d3f7e))
* **db:** disentangle the survivor when an operator unmerges ([#301](https://github.com/TimSchoenle/TankoVault/issues/301)) ([a7314a9](https://github.com/TimSchoenle/TankoVault/commit/a7314a97a9e7fa8afb613658709e27adebf45d89))
* **db:** refuse blocked terms as credits, not only as tags ([#217](https://github.com/TimSchoenle/TankoVault/issues/217)) ([bcce6fe](https://github.com/TimSchoenle/TankoVault/commit/bcce6fe25e117f3088418826ed9c1b63d57eb96c))
* **db:** stop the merge journal failing on a decision that carries an undo ([#298](https://github.com/TimSchoenle/TankoVault/issues/298)) ([051c5dd](https://github.com/TimSchoenle/TankoVault/commit/051c5dd76d87d3b9f760c27b48300a27fdf25e76))
* **db:** take migration 0060's table locks without a deadlock cycle ([#397](https://github.com/TimSchoenle/TankoVault/issues/397)) ([ea1451d](https://github.com/TimSchoenle/TankoVault/commit/ea1451da08369339f98f6a2b87a123f66d932db0))
* **deps:** land pkcs8 0.11 + sec1 0.8 together and hold testcontainers at 0.27 ([#278](https://github.com/TimSchoenle/TankoVault/issues/278)) ([4c3c622](https://github.com/TimSchoenle/TankoVault/commit/4c3c622593723918202ebe3d0cc312b1235b1b5d))
* **deps:** move the rust toolchain to 1.98.1 ([#395](https://github.com/TimSchoenle/TankoVault/issues/395)) ([83aad06](https://github.com/TimSchoenle/TankoVault/commit/83aad06482e0693e05e6c92e39b8f88fec3a8525))
* **deps:** update cargo non-major (minor) ([#26](https://github.com/TimSchoenle/TankoVault/issues/26)) ([bcaae5c](https://github.com/TimSchoenle/TankoVault/commit/bcaae5c6dae3ba75224eaf015056a296f082ce62))
* **deps:** update rust crate jsonwebtoken to v11 ([#31](https://github.com/TimSchoenle/TankoVault/issues/31)) ([0e2f22b](https://github.com/TimSchoenle/TankoVault/commit/0e2f22b8c857942d5041a29b9a10aec951248e70))
* **deps:** update rust crate progenitor-client to v0.15.0 ([#383](https://github.com/TimSchoenle/TankoVault/issues/383)) ([0046f51](https://github.com/TimSchoenle/TankoVault/commit/0046f511105640b019eff2bee626ad5e9b0d4dc5))
* **deps:** update rust crate sha2 to 0.11 ([#100](https://github.com/TimSchoenle/TankoVault/issues/100)) ([47417a4](https://github.com/TimSchoenle/TankoVault/commit/47417a400b9db7e84b0dd7b05afa0795dde56a8c))
* **deps:** update rust crate testcontainers to 0.28.0 ([#162](https://github.com/TimSchoenle/TankoVault/issues/162)) ([15641ee](https://github.com/TimSchoenle/TankoVault/commit/15641ee913b4dea4b4c1d18963347ac40786a8d0))
* **deps:** update rust crate windows-registry to 0.100 ([#352](https://github.com/TimSchoenle/TankoVault/issues/352)) ([a0a8bbc](https://github.com/TimSchoenle/TankoVault/commit/a0a8bbcdfc9507e51bfbe4ba66d02dc418acbc1f))
* **deps:** update rust crate winsafe to 0.0.29 ([#338](https://github.com/TimSchoenle/TankoVault/issues/338)) ([dd67708](https://github.com/TimSchoenle/TankoVault/commit/dd67708e0076b5cf1294c0d2c558875f624bd20a))
* display re-name not working ([20f02bb](https://github.com/TimSchoenle/TankoVault/commit/20f02bb36abe4f8871cb077e78d17939446c7270))
* dockerhub release ([9a774dc](https://github.com/TimSchoenle/TankoVault/commit/9a774dc24c556e3a0502d2640527b4db3fa83047))
* **domain:** publish the adapter token the API actually sends ([#197](https://github.com/TimSchoenle/TankoVault/issues/197)) ([f0467ff](https://github.com/TimSchoenle/TankoVault/commit/f0467ff1320b883b3f93e906717e34a112686ae3))
* **fetch:** decode every gzip member, not just the first ([#299](https://github.com/TimSchoenle/TankoVault/issues/299)) ([b3be476](https://github.com/TimSchoenle/TankoVault/commit/b3be476e8cad9b777d6a92b5ac00ea9267885dfb))
* **Frontend:** chapter tracking bar not updating ([6290c9e](https://github.com/TimSchoenle/TankoVault/commit/6290c9ebe568beb1fbb0c92173ebbd0d1a221ff0))
* **Frontend:** fix load behaviour on first load ([e841063](https://github.com/TimSchoenle/TankoVault/commit/e84106380a21f0cf923f163bbc662a574677c1ed))
* **frontend:** follow the series id, take typed input, and page every list by scrolling ([#184](https://github.com/TimSchoenle/TankoVault/issues/184)) ([f0ea9dd](https://github.com/TimSchoenle/TankoVault/commit/f0ea9ddce717d88e34ab1fb65afec2374b666aa0))
* **frontend:** hold a single desktop instance so a duplicate launch cannot sign the reader out ([#215](https://github.com/TimSchoenle/TankoVault/issues/215)) ([45d6f46](https://github.com/TimSchoenle/TankoVault/commit/45d6f469686ead47ae1969af84fc1f097aaf2c6d))
* **frontend:** hold the desktop UI back until the window is fitted ([#142](https://github.com/TimSchoenle/TankoVault/issues/142)) ([5adb4d7](https://github.com/TimSchoenle/TankoVault/commit/5adb4d7123e23ef72891eac5637eb0a9c0a8717c))
* **frontend:** key feed rows by the identity they are grouped on ([#242](https://github.com/TimSchoenle/TankoVault/issues/242)) ([039f989](https://github.com/TimSchoenle/TankoVault/commit/039f98931f97eb9fe6eb4ac198cd505b16779509))
* **Frontend:** passkey login ([722fbc1](https://github.com/TimSchoenle/TankoVault/commit/722fbc143dc854206a6d68954110e1250b2e0455))
* **frontend:** per-page titles, background fill past the fold, no AniList pill — and page the notifications inbox ([#62](https://github.com/TimSchoenle/TankoVault/issues/62)) ([ec32688](https://github.com/TimSchoenle/TankoVault/commit/ec326889d9542d99231f515b348c7d51f0123a90))
* **Frontend:** refresh access tokens ([68a9762](https://github.com/TimSchoenle/TankoVault/commit/68a9762bc2523679f91d419419ea017e73c0a6af))
* **frontend:** send every step-up-guarded call through the gate ([#222](https://github.com/TimSchoenle/TankoVault/issues/222)) ([f9bc1b9](https://github.com/TimSchoenle/TankoVault/commit/f9bc1b9d283f68d1949c251453dd9ccaf5cc4234))
* **frontend:** size result grids to the window so a page fills whole rows ([#122](https://github.com/TimSchoenle/TankoVault/issues/122)) ([79e13f9](https://github.com/TimSchoenle/TankoVault/commit/79e13f9793849a7faa56b3afcc10618f81e1d1f2))
* **frontend:** size the desktop window from the layout and the OS work area ([#145](https://github.com/TimSchoenle/TankoVault/issues/145)) ([4f6abe1](https://github.com/TimSchoenle/TankoVault/commit/4f6abe1dd3c989ff8ac54ee455c683adc4e015d8))
* **frontend:** stop a 304 pairing a stale shell with a fresh policy ([#171](https://github.com/TimSchoenle/TankoVault/issues/171)) ([894ee80](https://github.com/TimSchoenle/TankoVault/commit/894ee80842b9ca6949889309171ad1df754a4745))
* **frontend:** stop the browser jumping to the top when a screen re-addresses itself ([#153](https://github.com/TimSchoenle/TankoVault/issues/153)) ([282890e](https://github.com/TimSchoenle/TankoVault/commit/282890e214cf755131e105315f7b5ccd51ed9708))
* **frontend:** take the tray's events from the event loop, not its channels ([#221](https://github.com/TimSchoenle/TankoVault/issues/221)) ([a5ac916](https://github.com/TimSchoenle/TankoVault/commit/a5ac91604c95ded3d8d4622b0c3f8a9eab6174c1))
* **Frontend:** wasm filename ([d25ba71](https://github.com/TimSchoenle/TankoVault/commit/d25ba7145402803c86415b8c3187fbf83e2a8911))
* GHCR release ([c126e22](https://github.com/TimSchoenle/TankoVault/commit/c126e22e4ff445187e50a1a5ff3f6f9017b5253c))
* keep a merged-away series from failing the full catalogue sweep ([#266](https://github.com/TimSchoenle/TankoVault/issues/266)) ([6382ed6](https://github.com/TimSchoenle/TankoVault/commit/6382ed62b16c12b8473b2d6cf225dd274b6c019f))
* keep whole catalogues, novels and locked chapters out of the reading surfaces ([#208](https://github.com/TimSchoenle/TankoVault/issues/208)) ([f469885](https://github.com/TimSchoenle/TankoVault/commit/f4698859cb04ae5cda4c36a35125be9d6f140af6))
* **matching:** stop an alias hit attaching a source to the wrong series ([#131](https://github.com/TimSchoenle/TankoVault/issues/131)) ([6da14d5](https://github.com/TimSchoenle/TankoVault/commit/6da14d53447c6173a4f690e29c20d17f3d25bfa5))
* merge system ([15b7053](https://github.com/TimSchoenle/TankoVault/commit/15b70535ba5fd29325c353ac1eb976dc25f7f798))
* **metadata:** make the priority config govern both writers, not one ([#87](https://github.com/TimSchoenle/TankoVault/issues/87)) ([8c0d9a3](https://github.com/TimSchoenle/TankoVault/commit/8c0d9a3db0e369bf50d3ce2924c13c82d95d53c1))
* new dependencies ([0571768](https://github.com/TimSchoenle/TankoVault/commit/05717689980379e4c6a35c8d00fb06a7ae4c1188))
* **recsys:** stop a dead build holding the claim forever ([#108](https://github.com/TimSchoenle/TankoVault/issues/108)) ([31b6b62](https://github.com/TimSchoenle/TankoVault/commit/31b6b6268356f38796edf0b8abcf9990df9bffa5))
* **recsys:** stop the taste profile 500ing on a reader with a long series ([#92](https://github.com/TimSchoenle/TankoVault/issues/92)) ([bedb6a2](https://github.com/TimSchoenle/TankoVault/commit/bedb6a2d78aac5cf7f95cd30fb825a142e26c0d1))
* release please not triggering release ([6abbebf](https://github.com/TimSchoenle/TankoVault/commit/6abbebfc089294a569521ffd11ac82dc30ac11b3))
* restore a green CI on main after the 1.0.0 release ([#57](https://github.com/TimSchoenle/TankoVault/issues/57)) ([f74446e](https://github.com/TimSchoenle/TankoVault/commit/f74446e843b7b2d9ae6fb89a2024a4d5683eebaa))
* **scan:** unwedge the worker queue and repair dispatch that has drifted from the database ([#175](https://github.com/TimSchoenle/TankoVault/issues/175)) ([0dd2ddf](https://github.com/TimSchoenle/TankoVault/commit/0dd2ddf38425eebbdd261d2791fa6c01b97a2e6c))
* security flags ([#41](https://github.com/TimSchoenle/TankoVault/issues/41)) ([e0c7bfc](https://github.com/TimSchoenle/TankoVault/commit/e0c7bfc7d3b842051ddafde89a5527dfc31c6575))
* **service:** accept the private key encodings the mount actually carries ([#192](https://github.com/TimSchoenle/TankoVault/issues/192)) ([f7c25b8](https://github.com/TimSchoenle/TankoVault/commit/f7c25b819b4d8cf9bf7eeb01dc38524b607620ea))
* **service:** give the health probes a plaintext listener under mutual TLS ([#191](https://github.com/TimSchoenle/TankoVault/issues/191)) ([a5bd7a4](https://github.com/TimSchoenle/TankoVault/commit/a5bd7a470b2e1ed2ae0b252f2fff1ffe9aeaaae8))
* **service:** install a rustls crypto provider before anything builds a TLS config ([#187](https://github.com/TimSchoenle/TankoVault/issues/187)) ([5bc894c](https://github.com/TimSchoenle/TankoVault/commit/5bc894c77f12da2390e75e0dd2f1e1f10ded763b))
* **service:** stop a declared 5xx from filing a sentry issue ([#294](https://github.com/TimSchoenle/TankoVault/issues/294)) ([c0b5ba8](https://github.com/TimSchoenle/TankoVault/commit/c0b5ba8588bd1ee544a18549768115055dd0ca0d))
* **solver:** stop reading the cloudflare js-detections beacon as a challenge ([#213](https://github.com/TimSchoenle/TankoVault/issues/213)) ([9f82d23](https://github.com/TimSchoenle/TankoVault/commit/9f82d2318fa2d85065da99ef6560125aa62757a6))
* source scanners not finding all entries ([ace94eb](https://github.com/TimSchoenle/TankoVault/commit/ace94eb882cc28f671f026fb2d79aeac31093b83))
* sync operations on sup parts ([d0be8a7](https://github.com/TimSchoenle/TankoVault/commit/d0be8a72075f315005fccd0869869446433c7a36))
* **Sync:** anilist same source duplication issue ([cd800c8](https://github.com/TimSchoenle/TankoVault/commit/cd800c852c70382df6cd759c8566dbf55bf3ee1d))
* **Sync:** correctly mark whole chapters when marking parts ([b031eb1](https://github.com/TimSchoenle/TankoVault/commit/b031eb17e84c701e8c4558ced1528d7c91f7726f))
* **sync:** keep every series linked to one remote entry in step ([#329](https://github.com/TimSchoenle/TankoVault/issues/329)) ([43856e3](https://github.com/TimSchoenle/TankoVault/commit/43856e3f318151c798029e4c70ac9d2a8745f7c9))
* VACUUM the plan fixture so GIN costs stop racing autovacuum ([#60](https://github.com/TimSchoenle/TankoVault/issues/60)) ([cc3c6ae](https://github.com/TimSchoenle/TankoVault/commit/cc3c6ae1fa5f96c360df6b4d3c6549c1c935d1fd))
* weaken frontend nginx CSP to fix wasm frontend ([3d798e6](https://github.com/TimSchoenle/TankoVault/commit/3d798e69553951f113d6186bb25f90e68504f6ef))
* **Worker:** increase max page default value ([abd56bb](https://github.com/TimSchoenle/TankoVault/commit/abd56bbd422b4169a6275fe3f87f69e93fcb6493))
* **xtask:** exempt git-ignored paths from build-inputs-are-classified ([#147](https://github.com/TimSchoenle/TankoVault/issues/147)) ([4457323](https://github.com/TimSchoenle/TankoVault/commit/4457323397d76e1f7e21e8d9c87458c6debee166))
* **xtask:** key prune-chapters on the composite chapter key ([#391](https://github.com/TimSchoenle/TankoVault/issues/391)) ([053da06](https://github.com/TimSchoenle/TankoVault/commit/053da0652e80701f88db469b6bb012371e74fa4e))


### Performance Improvements

* bound query lifetime, stop Home refetch bursts, fix admin aggregates ([#390](https://github.com/TimSchoenle/TankoVault/issues/390)) ([c635dbb](https://github.com/TimSchoenle/TankoVault/commit/c635dbb38cf77f9308d9b2e09aa22321aa517343))
* **dashboard:** read only the unread tail, and stop Postgres running on defaults ([#78](https://github.com/TimSchoenle/TankoVault/issues/78)) ([cebc25d](https://github.com/TimSchoenle/TankoVault/commit/cebc25d5ad42889806e81e994e73aa2bcc1ba147))
* **db:** halve chapter storage and bound the unchecked inputs ([#240](https://github.com/TimSchoenle/TankoVault/issues/240)) ([9efade0](https://github.com/TimSchoenle/TankoVault/commit/9efade0befacfe3a0191cebedd4e94118b8bae7d))
* **db:** keep the reading surfaces index-only and resolve early access once ([#212](https://github.com/TimSchoenle/TankoVault/issues/212)) ([782fe4a](https://github.com/TimSchoenle/TankoVault/commit/782fe4a0af8889f8c76659b3ab1718d55c30a18a))
* **db:** make the watchlist load in one page's worth of work, and count one source per provider ([#125](https://github.com/TimSchoenle/TankoVault/issues/125)) ([d3011bd](https://github.com/TimSchoenle/TankoVault/commit/d3011bdad8a4e814e750b0d859074007282bbe80))
* **dedupe:** batch the sweep's writes and split its cadence ([#201](https://github.com/TimSchoenle/TankoVault/issues/201)) ([a17b94a](https://github.com/TimSchoenle/TankoVault/commit/a17b94a1cab47aa1816fcebf7b06727828dcaa9e))
* improve slow SQL peformance ([c0c05d5](https://github.com/TimSchoenle/TankoVault/commit/c0c05d5d4d802c34d662b6300bf002f799239f9f))
* take the console rollups off the request path, stop scoring trigram candidates row by row, and fix a batch-aborting chapter upsert ([#69](https://github.com/TimSchoenle/TankoVault/issues/69)) ([231d644](https://github.com/TimSchoenle/TankoVault/commit/231d6442b46d2c4ac96833700f9c2e243afa0505))


### Documentation

* add raw frontend design document ([488146a](https://github.com/TimSchoenle/TankoVault/commit/488146a67d2266fdd251c729e223391708c8ce4b))
* add simple readme ([ca02fc1](https://github.com/TimSchoenle/TankoVault/commit/ca02fc1b46a13b1e2ee3048630ee8640c1a98e0e))
* bring the README onto the estate README standard ([#277](https://github.com/TimSchoenle/TankoVault/issues/277)) ([736cd02](https://github.com/TimSchoenle/TankoVault/commit/736cd024df5ad4979efad36e77ef8e64517c1cd6))
* bring the workspace onto the doc-comment standard ([#283](https://github.com/TimSchoenle/TankoVault/issues/283)) ([aa021d1](https://github.com/TimSchoenle/TankoVault/commit/aa021d142c74138fa8885adb977bd1facdac3da1))
* **console:** plan the operator console v2 overhaul ([#102](https://github.com/TimSchoenle/TankoVault/issues/102)) ([f42aa3e](https://github.com/TimSchoenle/TankoVault/commit/f42aa3eec0974004b54d799981e1b2e3533bcb25))
* **Frontend:** add detailed implementation plan ([9d48e28](https://github.com/TimSchoenle/TankoVault/commit/9d48e28e251d4a85bf0bf41be578565c30c06a18))
* reduce AI gates ([d1835ae](https://github.com/TimSchoenle/TankoVault/commit/d1835aeb2c3dcc8dac6ab9e8eb76717d6de25c7d))
* simplify comments ([1a0ac95](https://github.com/TimSchoenle/TankoVault/commit/1a0ac956f7f88e385b0d81fa6792e7f7ae80eb68))


### Code Refactoring

* add metric endpoints to all services ([dc3e245](https://github.com/TimSchoenle/TankoVault/commit/dc3e245bbb37abb0eb995a3ab14a95ae982789f9))
* add paswword pepper ([4dd4077](https://github.com/TimSchoenle/TankoVault/commit/4dd40778b0a8de5312ff65aef63a060a95baaec6))
* add secrecy to harden security ([35d661c](https://github.com/TimSchoenle/TankoVault/commit/35d661c6e4c4e4d5c204cd6f7fdf1cb96a8a5c39))
* audit based cleanup ([#7](https://github.com/TimSchoenle/TankoVault/issues/7)) ([701a7cb](https://github.com/TimSchoenle/TankoVault/commit/701a7cb71d756684fb6c3385d6125a39d807c429))
* **config:** replace the in-tree config system with terrace-config ([#158](https://github.com/TimSchoenle/TankoVault/issues/158)) ([97905fb](https://github.com/TimSchoenle/TankoVault/commit/97905fb8269d05fe08343167ea0428eb06f70b7c))
* correctly include authors, descriptions and tags ([16c322b](https://github.com/TimSchoenle/TankoVault/commit/16c322b1e2f9f6a09d935507e9afb578588776d0))
* enable sql compiletime verification ([f972873](https://github.com/TimSchoenle/TankoVault/commit/f972873c105005bb6be35bc900ee227c75af8ba8))
* **Frontend:** add propper i18n message support ([f7a138d](https://github.com/TimSchoenle/TankoVault/commit/f7a138d189ad03a494c0568ccddda64ae1c0f260))
* **frontend:** build the csp with csp-shell ([#166](https://github.com/TimSchoenle/TankoVault/issues/166)) ([db6dc3f](https://github.com/TimSchoenle/TankoVault/commit/db6dc3f3c48e47d76f4a2cd979a99b007da54ee5))
* **Frontend:** correctly indicate chapter parts ([bb3a776](https://github.com/TimSchoenle/TankoVault/commit/bb3a776cc823385ac69b5bcd8965647ae3e8ae22))
* **frontend:** extract the design system into a skinnable component kit ([#178](https://github.com/TimSchoenle/TankoVault/issues/178)) ([5511c9c](https://github.com/TimSchoenle/TankoVault/commit/5511c9c125d35a106a52b7d5f1f39aaf1998674f))
* **Frontend:** implement most frontend changes ([affed5e](https://github.com/TimSchoenle/TankoVault/commit/affed5eccab8e5e9b1187205ad7313ec4facb8b5))
* **Frontend:** modularize components ([88da866](https://github.com/TimSchoenle/TankoVault/commit/88da8664f80438c3fcc883e2ee753ee54c30d6d8))
* **Frontend:** rework watchlist ([6081695](https://github.com/TimSchoenle/TankoVault/commit/6081695bdc108213f48c423340125e19a96d03b1))
* implement a fair priority queue ([6389680](https://github.com/TimSchoenle/TankoVault/commit/6389680f4a9935192ed41741c67cb92e8e19eeca))
* improve adapter error handeling ([1fa3048](https://github.com/TimSchoenle/TankoVault/commit/1fa3048ea175d3fb908c26063fc45876fcfeb2ab))
* improve anilist metadata sync ([4cb132f](https://github.com/TimSchoenle/TankoVault/commit/4cb132fc1713c44a1f95e3802123cb44ea33a6ce))
* improve anilist sync behaviour ([60e340b](https://github.com/TimSchoenle/TankoVault/commit/60e340bfde475e804b643a0f2f68eb4bd2401be4))
* improve anilist sync matcher ([06590c7](https://github.com/TimSchoenle/TankoVault/commit/06590c7e356ff1bb3f73fb6b150593907e56606b))
* improve continue reading section ([fcb1632](https://github.com/TimSchoenle/TankoVault/commit/fcb16326ba162e1c004734909732dcd07c01624e))
* improve merge dedupe feature ([a562d42](https://github.com/TimSchoenle/TankoVault/commit/a562d42eeed6824af90dd15979a0866153c00002))
* migrate all rust based docker builds to use scratch runtimes ([33d4649](https://github.com/TimSchoenle/TankoVault/commit/33d46492a6061ea62953b4a591dd0f6c558b0cc8))
* migrate away from nginx to minimal axum server ([01ed204](https://github.com/TimSchoenle/TankoVault/commit/01ed204ae1ed1c74b489bc9717d1938760ce6044))
* migrate to postgres 19 ([851d275](https://github.com/TimSchoenle/TankoVault/commit/851d27530480635439067fc6336916e25814e572))
* migrate to propper OpenAPI definitions and generation ([#4](https://github.com/TimSchoenle/TankoVault/issues/4)) ([081f407](https://github.com/TimSchoenle/TankoVault/commit/081f407b068f75a574d435609b3ba14138195acd))
* re-design chapter overview and console view ([9bae1b6](https://github.com/TimSchoenle/TankoVault/commit/9bae1b6bca9ec70e280d01f077c22896e63d0935))
* rework frontend ([62820c1](https://github.com/TimSchoenle/TankoVault/commit/62820c19c3ddcc2c07ea49b160907679309f3493))
* split the six largest source files into cohesive modules ([#89](https://github.com/TimSchoenle/TankoVault/issues/89)) ([53b11b2](https://github.com/TimSchoenle/TankoVault/commit/53b11b2a1d1b42073678a7cc077702f57a339196))
* standardize backend ([#6](https://github.com/TimSchoenle/TankoVault/issues/6)) ([fcbb9eb](https://github.com/TimSchoenle/TankoVault/commit/fcbb9eb145faecba718c453af1448e72d3825024))


### Tests

* add more access integration checks ([8df8a2c](https://github.com/TimSchoenle/TankoVault/commit/8df8a2cc40a23d49f44df94e06c476eef4dfea8f))
* add sql runtime cost tests ([9b66ce1](https://github.com/TimSchoenle/TankoVault/commit/9b66ce1d554e2511c1c84e7c2f3fac645ef0d953))
* **domain:** narrow the non-empty-key property to characters folding keeps ([#143](https://github.com/TimSchoenle/TankoVault/issues/143)) ([6b2e9e4](https://github.com/TimSchoenle/TankoVault/commit/6b2e9e4e5cd7430e80354226eae089faf2c93ab1))


### CI

* add docker cst rules ([a6c7638](https://github.com/TimSchoenle/TankoVault/commit/a6c76384c7960b8aee5815f9a16a6574027c4bef))
* add release logics ([8ecfe0a](https://github.com/TimSchoenle/TankoVault/commit/8ecfe0ab5b5c2a464a888350fee328bfe55dd6f4))
* **build:** warm both compile chains under one cache lineage ([#195](https://github.com/TimSchoenle/TankoVault/issues/195)) ([c50e397](https://github.com/TimSchoenle/TankoVault/commit/c50e397854f1093f44b109c20f013c1327f84cb4))
* cut the release critical path and fix keyless signing ([#82](https://github.com/TimSchoenle/TankoVault/issues/82)) ([dd79d2a](https://github.com/TimSchoenle/TankoVault/commit/dd79d2a2b7973277ceb368060cd6f67d64086c91))
* fix failing container structure tests ([30b857e](https://github.com/TimSchoenle/TankoVault/commit/30b857efdbfc2a39e37e980b983562620db2fe71))
* fix GHCR publish ([a442379](https://github.com/TimSchoenle/TankoVault/commit/a442379ec15a5647741d122c91ad4f00932ca784))
* fold every auto-fix workflow into one job and one commit ([#80](https://github.com/TimSchoenle/TankoVault/issues/80)) ([52516ec](https://github.com/TimSchoenle/TankoVault/commit/52516ec927bda41542f1f3c66470eaacbc80e374))
* improve ([35b4c75](https://github.com/TimSchoenle/TankoVault/commit/35b4c756d6cc917b803e7f40cc93f75977feec35))
* improve container caching & build times ([d988948](https://github.com/TimSchoenle/TankoVault/commit/d98894801d04571f83b543d7a18133ec6c88e5cd))
* move the layer cache to GHCR and group the Rust caches ([#59](https://github.com/TimSchoenle/TankoVault/issues/59)) ([36d6972](https://github.com/TimSchoenle/TankoVault/commit/36d6972ff1194498fc20ef0ff779af371d3dc661))
* pin SOURCE_DATE_EPOCH to a constant so the build cache hits ([#115](https://github.com/TimSchoenle/TankoVault/issues/115)) ([682585b](https://github.com/TimSchoenle/TankoVault/commit/682585b87102a8d221d3658c9ca1e4aa7ac13a54))
* propose the chart bump after a release publishes ([#54](https://github.com/TimSchoenle/TankoVault/issues/54)) ([e33bbc1](https://github.com/TimSchoenle/TankoVault/commit/e33bbc10a9f0129d9bad1e21a14b910da590166c))
* **release:** read only cache tags the release warm-up wrote ([#152](https://github.com/TimSchoenle/TankoVault/issues/152)) ([61fa968](https://github.com/TimSchoenle/TankoVault/commit/61fa968cf3d1e76c9d2a57f00f1d92756dfdc29d))
* **release:** upload sentry debug information and tag the release ([#276](https://github.com/TimSchoenle/TankoVault/issues/276)) ([bd30977](https://github.com/TimSchoenle/TankoVault/commit/bd30977912983f9f76f046081a3b14d870733ca3))
* remove dependabot ([129b04a](https://github.com/TimSchoenle/TankoVault/commit/129b04ae9d6b6dd9368ec2ac3ec13223253bf0b0))
* remove latest docker target ([7e7696d](https://github.com/TimSchoenle/TankoVault/commit/7e7696d3e69af122533923ceec018ee9de555e74))
* stop auto-fix rebuilding the world, and bound every apt-get ([#84](https://github.com/TimSchoenle/TankoVault/issues/84)) ([eb68989](https://github.com/TimSchoenle/TankoVault/commit/eb68989832dc2cf4ff81e08b8fa9dd26203e7b51))
* stop SOURCE_DATE_EPOCH invalidating every build cache key ([#110](https://github.com/TimSchoenle/TankoVault/issues/110)) ([fa369db](https://github.com/TimSchoenle/TankoVault/commit/fa369db9f656110d3d3bc3eb8e9ed25209399e49))
* strip the newline that made every cosign signature fail ([#86](https://github.com/TimSchoenle/TankoVault/issues/86)) ([bcc4a7d](https://github.com/TimSchoenle/TankoVault/commit/bcc4a7d0d9d0e2e1268a0eabf7940305a6c9b2af))


### Build System

* add license ([c1db408](https://github.com/TimSchoenle/TankoVault/commit/c1db4086f2affbf56e20540ce13ec125257135ae))
* check out generated artefacts as LF, and make rustfmt emit it ([#111](https://github.com/TimSchoenle/TankoVault/issues/111)) ([e695adb](https://github.com/TimSchoenle/TankoVault/commit/e695adbbebb2a1342c88286ab429baf5053fd3d0))
* fix missing libstdc dependency in docker builds ([e3a260f](https://github.com/TimSchoenle/TankoVault/commit/e3a260f7fd1f73ff2e044c3eb031b9a9e16bd144))
* improve docker caching ([6895b2f](https://github.com/TimSchoenle/TankoVault/commit/6895b2fe0d5e3ed13e63aef041ef6946c85c3eda))
* improve docker container release setup ([c9f0c68](https://github.com/TimSchoenle/TankoVault/commit/c9f0c68ccc08f6729cb9e73a1a68db3d7440d288))
* merge all standalone docker build ([cd385a9](https://github.com/TimSchoenle/TankoVault/commit/cd385a997a9770cddeb03642a4eb9ae273d53c6c))
* ship with third party licenses ([d5ce20b](https://github.com/TimSchoenle/TankoVault/commit/d5ce20b6db95434b76a672a4957ae7dc4cfb38de))
* update flaresolverr image to v3.5.0 ([998ec3b](https://github.com/TimSchoenle/TankoVault/commit/998ec3bb698250558f536d639a408e38eff95e27))


### Miscellaneous

* add .gitattributes ([b085111](https://github.com/TimSchoenle/TankoVault/commit/b0851111a7d3de9c4e4f438d681cbb689ee464d4))
* clean up the repository — retire finished docs, drop unused dependencies ([#202](https://github.com/TimSchoenle/TankoVault/issues/202)) ([c73b2a5](https://github.com/TimSchoenle/TankoVault/commit/c73b2a58b49b8daf782962244b80285028e9b6f3))
* cleanup ([8008e67](https://github.com/TimSchoenle/TankoVault/commit/8008e679126fc2c3794f257ffd82a5823b2b264d))
* **deps:** pin dependencies ([#18](https://github.com/TimSchoenle/TankoVault/issues/18)) ([bb6b42b](https://github.com/TimSchoenle/TankoVault/commit/bb6b42b87a449953d68955f079cf27a9a2e3da1e))
* **deps:** update actions/download-artifact action to v8 ([#40](https://github.com/TimSchoenle/TankoVault/issues/40)) ([70c0d6a](https://github.com/TimSchoenle/TankoVault/commit/70c0d6a6ff3d0e376ea1fb1a3406f6c7bee61812))
* **deps:** update actions/download-artifact action to v8 ([#56](https://github.com/TimSchoenle/TankoVault/issues/56)) ([17e3482](https://github.com/TimSchoenle/TankoVault/commit/17e3482bc07c57b3d74c373e95fda7d51a464ed9))
* **deps:** update actions/download-artifact digest to 018cc2c ([#39](https://github.com/TimSchoenle/TankoVault/issues/39)) ([6c0b2e7](https://github.com/TimSchoenle/TankoVault/commit/6c0b2e7247c4cd3f2fca4a6926fc1a5fc6627282))
* **deps:** update all non-major action updates ([c9b32ce](https://github.com/TimSchoenle/TankoVault/commit/c9b32cee9fcf2b03629cc41a7ee73edd05c4558b))
* **deps:** update all non-major action updates ([c1bdba6](https://github.com/TimSchoenle/TankoVault/commit/c1bdba654c45f9b0050c28b6f8a7e651455ec353))
* **deps:** update all non-major action updates ([#169](https://github.com/TimSchoenle/TankoVault/issues/169)) ([c1bdba6](https://github.com/TimSchoenle/TankoVault/commit/c1bdba654c45f9b0050c28b6f8a7e651455ec353))
* **deps:** update all non-major action updates ([#334](https://github.com/TimSchoenle/TankoVault/issues/334)) ([c9b32ce](https://github.com/TimSchoenle/TankoVault/commit/c9b32cee9fcf2b03629cc41a7ee73edd05c4558b))
* **deps:** update all non-major action updates (minor) ([#245](https://github.com/TimSchoenle/TankoVault/issues/245)) ([274eb0d](https://github.com/TimSchoenle/TankoVault/commit/274eb0df4d341e84565265f163686a67ced398f5))
* **deps:** update all non-major action updates (patch) ([#97](https://github.com/TimSchoenle/TankoVault/issues/97)) ([fb5cd40](https://github.com/TimSchoenle/TankoVault/commit/fb5cd402039ee7dc17a00a6b7ac899c0692d2788))
* **deps:** update anchore/sbom-action action to v0.24.1 ([#318](https://github.com/TimSchoenle/TankoVault/issues/318)) ([18ff869](https://github.com/TimSchoenle/TankoVault/commit/18ff869007160196b7d802b56d474b94d85245a1))
* **deps:** update anchore/sbom-action action to v0.24.2 ([#323](https://github.com/TimSchoenle/TankoVault/issues/323)) ([546f7ef](https://github.com/TimSchoenle/TankoVault/commit/546f7efbc1a426d67ecb2ebd749634cfc34186a1))
* **deps:** update cargo non-major (patch) ([#19](https://github.com/TimSchoenle/TankoVault/issues/19)) ([e3128c8](https://github.com/TimSchoenle/TankoVault/commit/e3128c86d2f72f75197fae9877bff76550b5ea81))
* **deps:** update cargo non-major (patch) ([#99](https://github.com/TimSchoenle/TankoVault/issues/99)) ([e5a643c](https://github.com/TimSchoenle/TankoVault/commit/e5a643c6b808fa1217eec99c1695f2e8dd0acd7b))
* **deps:** update cargo non-major to v0.3.34 ([#224](https://github.com/TimSchoenle/TankoVault/issues/224)) ([7e2715e](https://github.com/TimSchoenle/TankoVault/commit/7e2715efbffdd3b1ece07f1f4029a54d156cb752))
* **deps:** update debian docker tag to v13 ([#27](https://github.com/TimSchoenle/TankoVault/issues/27)) ([22d9e48](https://github.com/TimSchoenle/TankoVault/commit/22d9e4890a890d32e3cdfb8986bad47f96f5d0f1))
* **deps:** update debian:13-slim docker digest to 3a39a05 ([#96](https://github.com/TimSchoenle/TankoVault/issues/96)) ([9575583](https://github.com/TimSchoenle/TankoVault/commit/9575583ea5a1a3c8b15e7f5212a6fd087fe5e60a))
* **deps:** update debian:13-slim docker digest to d7e1218 ([#305](https://github.com/TimSchoenle/TankoVault/issues/305)) ([0abecf6](https://github.com/TimSchoenle/TankoVault/commit/0abecf60db54037b77871d236facf7cc5ad7dce3))
* **deps:** update dependency node to v24 ([#28](https://github.com/TimSchoenle/TankoVault/issues/28)) ([00aecba](https://github.com/TimSchoenle/TankoVault/commit/00aecbabdfae7cb19a9afa7e94a4155c3f92e162))
* **deps:** update dependency oras-project/oras to v1.3.4 ([#319](https://github.com/TimSchoenle/TankoVault/issues/319)) ([f027bb6](https://github.com/TimSchoenle/TankoVault/commit/f027bb64850913e857239bccd534f230af292eaf))
* **deps:** update docker/dockerfile:1 docker digest to ecfaec9 ([#229](https://github.com/TimSchoenle/TankoVault/issues/229)) ([ad117fb](https://github.com/TimSchoenle/TankoVault/commit/ad117fb619486877bc6b847859fb12a34e869480))
* **deps:** update docker/setup-buildx-action action to v4.3.0 ([#272](https://github.com/TimSchoenle/TankoVault/issues/272)) ([0ce073b](https://github.com/TimSchoenle/TankoVault/commit/0ce073b097bc7ab2a93c8bb53576b2c5c0d8f205))
* **deps:** update grafana/grafana docker tag to v11.6.16 ([#21](https://github.com/TimSchoenle/TankoVault/issues/21)) ([a48b4c0](https://github.com/TimSchoenle/TankoVault/commit/a48b4c019a04045be9fd4f31f4968046a69bb499))
* **deps:** update grafana/grafana docker tag to v13 ([#29](https://github.com/TimSchoenle/TankoVault/issues/29)) ([f1d963e](https://github.com/TimSchoenle/TankoVault/commit/f1d963ef8d3ae201c60f50bc2e0950ce7e796b7e))
* **deps:** update nats:2-alpine docker digest to ad7a43e ([#316](https://github.com/TimSchoenle/TankoVault/issues/316)) ([d78ee38](https://github.com/TimSchoenle/TankoVault/commit/d78ee3827d07314762b26b33055a684187499553))
* **deps:** update nats:2-alpine docker digest to d4ac358 ([#231](https://github.com/TimSchoenle/TankoVault/issues/231)) ([e1ba363](https://github.com/TimSchoenle/TankoVault/commit/e1ba363f2b5ab661517b78b07a24a90716948507))
* **deps:** update natsio/prometheus-nats-exporter docker tag to v0.20.1 ([#23](https://github.com/TimSchoenle/TankoVault/issues/23)) ([e6fe21b](https://github.com/TimSchoenle/TankoVault/commit/e6fe21b6f9acb734a52a5a967b66afdbac69bc60))
* **deps:** update oasdiff/oasdiff-action action to v0.1.13 ([#247](https://github.com/TimSchoenle/TankoVault/issues/247)) ([ed2021f](https://github.com/TimSchoenle/TankoVault/commit/ed2021f641315bf32135ef65f74206c567c218ba))
* **deps:** update oasdiff/oasdiff-action action to v0.1.15 ([#364](https://github.com/TimSchoenle/TankoVault/issues/364)) ([790118d](https://github.com/TimSchoenle/TankoVault/commit/790118d512545af2b40a3111095cb0e1b083f0ad))
* **deps:** update postgres docker tag to v18 ([#37](https://github.com/TimSchoenle/TankoVault/issues/37)) ([f22cba0](https://github.com/TimSchoenle/TankoVault/commit/f22cba01285a20ad28d97ff801ef15e48fb53752))
* **deps:** update prom/blackbox-exporter docker tag to v0.28.0 ([#24](https://github.com/TimSchoenle/TankoVault/issues/24)) ([63544c3](https://github.com/TimSchoenle/TankoVault/commit/63544c3ea540e2850a09bb735a39e6f11bcff0e1))
* **deps:** update prom/prometheus docker tag to v3.13.1 ([#25](https://github.com/TimSchoenle/TankoVault/issues/25)) ([69aaa5a](https://github.com/TimSchoenle/TankoVault/commit/69aaa5af4fa06f69581b768c16b69432cf551a9e))
* **deps:** update prom/prometheus docker tag to v3.13.2 ([#35](https://github.com/TimSchoenle/TankoVault/issues/35)) ([f547d13](https://github.com/TimSchoenle/TankoVault/commit/f547d130cf623286ab31c3a6ca29ed8c55d4b220))
* **deps:** update prom/prometheus docker tag to v3.5.5 ([#22](https://github.com/TimSchoenle/TankoVault/issues/22)) ([9f074a9](https://github.com/TimSchoenle/TankoVault/commit/9f074a9ad24f23aea90ee2d55782e39817265f61))
* **deps:** update redis docker tag to v8 ([#34](https://github.com/TimSchoenle/TankoVault/issues/34)) ([ed20e85](https://github.com/TimSchoenle/TankoVault/commit/ed20e855839778ad559b8815f69e993e958c517d))
* **deps:** update redis:8-alpine docker digest to 978f0e0 ([#77](https://github.com/TimSchoenle/TankoVault/issues/77)) ([432e966](https://github.com/TimSchoenle/TankoVault/commit/432e96633c913a62bc76dc48e316c0296436bcca))
* **deps:** update redis:8-alpine docker digest to becdda6 ([#279](https://github.com/TimSchoenle/TankoVault/issues/279)) ([bd2a814](https://github.com/TimSchoenle/TankoVault/commit/bd2a8140ea5135bbc9199399730c954828155441))
* **deps:** update rust crate data-encoding to v2.11.1 ([#141](https://github.com/TimSchoenle/TankoVault/issues/141)) ([2049224](https://github.com/TimSchoenle/TankoVault/commit/2049224420294085a5473afd2528afb03f4a2a94))
* **deps:** update rust crate dioxus to v0.7.10 ([#36](https://github.com/TimSchoenle/TankoVault/issues/36)) ([7b3cca0](https://github.com/TimSchoenle/TankoVault/commit/7b3cca07c7e33f1bcece1cba3e825cb1e838d328))
* **deps:** update rust crate keyring to v4.2.0 ([#327](https://github.com/TimSchoenle/TankoVault/issues/327)) ([39868e6](https://github.com/TimSchoenle/TankoVault/commit/39868e64d25778d42cd2d5087a0739ca7a8a3b26))
* **deps:** update rust crate open to v5.4.3 ([#345](https://github.com/TimSchoenle/TankoVault/issues/345)) ([e759b73](https://github.com/TimSchoenle/TankoVault/commit/e759b737a2451671fbf8d5196122548523eba2e5))
* **deps:** update rust crate open to v5.4.4 ([#380](https://github.com/TimSchoenle/TankoVault/issues/380)) ([13417cd](https://github.com/TimSchoenle/TankoVault/commit/13417cdda3aa8ce897657bdfc246240ea181b77d))
* **deps:** update rust crate reqwest to v0.13.5 ([#376](https://github.com/TimSchoenle/TankoVault/issues/376)) ([568ca1d](https://github.com/TimSchoenle/TankoVault/commit/568ca1dc7ab5ac5e88d11cebba195ba32205e02e))
* **deps:** update rust crate rustls to v0.23.44 ([#371](https://github.com/TimSchoenle/TankoVault/issues/371)) ([fd40e7d](https://github.com/TimSchoenle/TankoVault/commit/fd40e7d524fa441ce2e1a77586c7811343658c4b))
* **deps:** update rust crate rustls to v0.23.45 [security] ([#396](https://github.com/TimSchoenle/TankoVault/issues/396)) ([7eabc7e](https://github.com/TimSchoenle/TankoVault/commit/7eabc7e63400b3a66b4c3ef3fc96927b2e8d61cb))
* **deps:** update rust crate sentry to v0.49.2 ([#307](https://github.com/TimSchoenle/TankoVault/issues/307)) ([86319d6](https://github.com/TimSchoenle/TankoVault/commit/86319d644a32215ae714ca5e9ce78f9641913b1c))
* **deps:** update rust crate syn to v3 ([#30](https://github.com/TimSchoenle/TankoVault/issues/30)) ([4d84e74](https://github.com/TimSchoenle/TankoVault/commit/4d84e7462f0bb0a6da6bdbdd1449185a59f59e14))
* **deps:** update rust crate syn to v3.0.3 ([#33](https://github.com/TimSchoenle/TankoVault/issues/33)) ([6ba513c](https://github.com/TimSchoenle/TankoVault/commit/6ba513c090799963457eda7a38c623d2d1602d94))
* **deps:** update rust crate syn to v3.0.5 ([#362](https://github.com/TimSchoenle/TankoVault/issues/362)) ([af63726](https://github.com/TimSchoenle/TankoVault/commit/af63726313587635920e84a1606948dd2113915b))
* **deps:** update rust crate terrace-config to v0.12.0 ([#382](https://github.com/TimSchoenle/TankoVault/issues/382)) ([8875e4c](https://github.com/TimSchoenle/TankoVault/commit/8875e4ca15b7bdee71ee4ee47ddaaf2456bcfcd7))
* **deps:** update rust crate terrace-config to v0.9.1 ([#309](https://github.com/TimSchoenle/TankoVault/issues/309)) ([0040ea3](https://github.com/TimSchoenle/TankoVault/commit/0040ea3fbfeedf5dc0ddd1d9448d367f3e78dc43))
* **deps:** update rust crate tokio-rustls to v0.26.5 ([#355](https://github.com/TimSchoenle/TankoVault/issues/355)) ([f1c4237](https://github.com/TimSchoenle/TankoVault/commit/f1c423751af1915f2aa1f6512163b1cdc00f280c))
* **deps:** update rust crate tower-http to v0.7.1 ([#336](https://github.com/TimSchoenle/TankoVault/issues/336)) ([37f5675](https://github.com/TimSchoenle/TankoVault/commit/37f567565f10f24be771a337f9ee14a613e3ce06))
* **deps:** update rust crate uuid to v1.26.0 ([#310](https://github.com/TimSchoenle/TankoVault/issues/310)) ([a657615](https://github.com/TimSchoenle/TankoVault/commit/a657615918b90a659b60da78291350c087dfcdf5))
* **deps:** update rust crate uuid to v1.26.1 ([#379](https://github.com/TimSchoenle/TankoVault/issues/379)) ([3d68e48](https://github.com/TimSchoenle/TankoVault/commit/3d68e48f1b00134072864f81838bce01e535a268))
* **deps:** update rust crate wreq to v6.0.0-rc.31 ([#268](https://github.com/TimSchoenle/TankoVault/issues/268)) ([7044bf1](https://github.com/TimSchoenle/TankoVault/commit/7044bf12c65dcbc38e2928e0586c98bcca77e1af))
* **deps:** update rust crate x509-parser to 0.18 ([#252](https://github.com/TimSchoenle/TankoVault/issues/252)) ([ca89bd7](https://github.com/TimSchoenle/TankoVault/commit/ca89bd7b1a22e31ca7393360a1674eba0861fff8))
* **deps:** update taiki-e/install-action action to v2.85.10 ([#181](https://github.com/TimSchoenle/TankoVault/issues/181)) ([489abde](https://github.com/TimSchoenle/TankoVault/commit/489abde134be80248059051e8a85c90c2ef70f6d))
* **deps:** update taiki-e/install-action action to v2.85.11 ([#209](https://github.com/TimSchoenle/TankoVault/issues/209)) ([44d6627](https://github.com/TimSchoenle/TankoVault/commit/44d6627c87aab0969929f7f324b87c7957dd8794))
* **deps:** update taiki-e/install-action action to v2.85.12 ([#230](https://github.com/TimSchoenle/TankoVault/issues/230)) ([9f9ea99](https://github.com/TimSchoenle/TankoVault/commit/9f9ea99f039c984f27f276ab60160b1fdd7e1b5a))
* **deps:** update taiki-e/install-action action to v2.85.13 ([#233](https://github.com/TimSchoenle/TankoVault/issues/233)) ([dc387cc](https://github.com/TimSchoenle/TankoVault/commit/dc387cc26ef43219209f3c82a86d7626a697b446))
* **deps:** update taiki-e/install-action action to v2.85.6 ([#71](https://github.com/TimSchoenle/TankoVault/issues/71)) ([e86c2f0](https://github.com/TimSchoenle/TankoVault/commit/e86c2f05e4183484b0b9c23665616180d388214d))
* **deps:** update taiki-e/install-action action to v2.85.7 ([#79](https://github.com/TimSchoenle/TankoVault/issues/79)) ([5edef72](https://github.com/TimSchoenle/TankoVault/commit/5edef72b0a18238519cc134e04a4c8b48d70a3ca))
* **deps:** update taiki-e/install-action action to v2.86.2 ([#261](https://github.com/TimSchoenle/TankoVault/issues/261)) ([4979a58](https://github.com/TimSchoenle/TankoVault/commit/4979a58f81784d31f326b0e8cbe02075450dad8a))
* **deps:** update taiki-e/install-action action to v2.86.4 ([#274](https://github.com/TimSchoenle/TankoVault/issues/274)) ([1b28ed9](https://github.com/TimSchoenle/TankoVault/commit/1b28ed9ac03a01610efa9070f8c2893c8c41a673))
* **deps:** update taiki-e/install-action action to v2.86.5 ([#286](https://github.com/TimSchoenle/TankoVault/issues/286)) ([7571982](https://github.com/TimSchoenle/TankoVault/commit/75719823ed5589ebc26752368422bb9546e1c70e))
* **deps:** update taiki-e/install-action action to v2.86.6 ([#288](https://github.com/TimSchoenle/TankoVault/issues/288)) ([3bb7890](https://github.com/TimSchoenle/TankoVault/commit/3bb7890c952e57e2da44071ae8dfb92959ddf0aa))
* **deps:** update taiki-e/install-action action to v2.86.7 ([#303](https://github.com/TimSchoenle/TankoVault/issues/303)) ([2369ddd](https://github.com/TimSchoenle/TankoVault/commit/2369dddce7d53bf04bf54fa42615c39a1e313aa9))
* **deps:** update taiki-e/install-action action to v2.86.8 ([#308](https://github.com/TimSchoenle/TankoVault/issues/308)) ([cff20a1](https://github.com/TimSchoenle/TankoVault/commit/cff20a10b24ccbbf28cbd15a3e6412c0d4b943fb))
* **deps:** update taiki-e/install-action action to v2.87.0 ([#315](https://github.com/TimSchoenle/TankoVault/issues/315)) ([f7edd65](https://github.com/TimSchoenle/TankoVault/commit/f7edd65c880707af51f3813466dde7b9825b89c3))
* **deps:** update taiki-e/install-action action to v2.87.1 ([#324](https://github.com/TimSchoenle/TankoVault/issues/324)) ([b83e70b](https://github.com/TimSchoenle/TankoVault/commit/b83e70b086c4664bdc1615e7e27912dd41e61d19))
* **deps:** update taiki-e/install-action action to v2.87.10 ([#384](https://github.com/TimSchoenle/TankoVault/issues/384)) ([e63e848](https://github.com/TimSchoenle/TankoVault/commit/e63e848051a06081f28156181d93a725c17c8bc5))
* **deps:** update taiki-e/install-action action to v2.87.11 ([#393](https://github.com/TimSchoenle/TankoVault/issues/393)) ([192896d](https://github.com/TimSchoenle/TankoVault/commit/192896dab70aadeca06ef8908a3978c6d49ff685))
* **deps:** update taiki-e/install-action action to v2.87.2 ([#331](https://github.com/TimSchoenle/TankoVault/issues/331)) ([d71aca3](https://github.com/TimSchoenle/TankoVault/commit/d71aca3fa20beb8393c44c3f7e0662f8d40057ed))
* **deps:** update taiki-e/install-action action to v2.87.3 ([#340](https://github.com/TimSchoenle/TankoVault/issues/340)) ([bef3432](https://github.com/TimSchoenle/TankoVault/commit/bef3432d765f2481d63378dc54f2cf67fff32aae))
* **deps:** update taiki-e/install-action action to v2.87.4 ([#341](https://github.com/TimSchoenle/TankoVault/issues/341)) ([afd2022](https://github.com/TimSchoenle/TankoVault/commit/afd202294c264019af2f1fcee228b438e74d3407))
* **deps:** update taiki-e/install-action action to v2.87.5 ([#363](https://github.com/TimSchoenle/TankoVault/issues/363)) ([1c73b33](https://github.com/TimSchoenle/TankoVault/commit/1c73b33d68721d2843894c8f7fcff37235d2af51))
* **deps:** update taiki-e/install-action action to v2.87.6 ([#365](https://github.com/TimSchoenle/TankoVault/issues/365)) ([b72a54e](https://github.com/TimSchoenle/TankoVault/commit/b72a54ecac8cd5677f1aae64a555029c469180c4))
* **deps:** update taiki-e/install-action action to v2.87.7 ([#366](https://github.com/TimSchoenle/TankoVault/issues/366)) ([3b0b003](https://github.com/TimSchoenle/TankoVault/commit/3b0b0034c37ddf47cf3850d634d826604383ef9c))
* **deps:** update taiki-e/install-action action to v2.87.8 ([#372](https://github.com/TimSchoenle/TankoVault/issues/372)) ([fa9d57a](https://github.com/TimSchoenle/TankoVault/commit/fa9d57ad91aaac85d1b22b36a8fac119fe856a06))
* **deps:** update taiki-e/install-action action to v2.87.9 ([#378](https://github.com/TimSchoenle/TankoVault/issues/378)) ([0b4215b](https://github.com/TimSchoenle/TankoVault/commit/0b4215b17700cb6b0ed1347c7dcd500b1c7eddff))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.17 ([#48](https://github.com/TimSchoenle/TankoVault/issues/48)) ([610b2c6](https://github.com/TimSchoenle/TankoVault/commit/610b2c694d8fb7635ced01cad69898bffee72559))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.18 ([#119](https://github.com/TimSchoenle/TankoVault/issues/119)) ([bcbbf8c](https://github.com/TimSchoenle/TankoVault/commit/bcbbf8c7febb38dd80b04e3ae59d220f673d8dd1))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.19 ([#203](https://github.com/TimSchoenle/TankoVault/issues/203)) ([f00f5c0](https://github.com/TimSchoenle/TankoVault/commit/f00f5c079ee57f5620795cbf1b602b6474e40d24))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.20 ([#226](https://github.com/TimSchoenle/TankoVault/issues/226)) ([ec8e271](https://github.com/TimSchoenle/TankoVault/commit/ec8e271e8b2b64a6af4eb425187b112f5adb6c6f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.21 ([#263](https://github.com/TimSchoenle/TankoVault/issues/263)) ([40f7f95](https://github.com/TimSchoenle/TankoVault/commit/40f7f9577f857dbae7f534c3505682fbbe8c521f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.22 ([#342](https://github.com/TimSchoenle/TankoVault/issues/342)) ([a244c1d](https://github.com/TimSchoenle/TankoVault/commit/a244c1df6397434325cbacb7b7c9b9810a4fc55b))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.23 ([#356](https://github.com/TimSchoenle/TankoVault/issues/356)) ([b437348](https://github.com/TimSchoenle/TankoVault/commit/b43734874bdd190111d328fb92ae0546da2bae66))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.28 ([#53](https://github.com/TimSchoenle/TankoVault/issues/53)) ([a4d2b8b](https://github.com/TimSchoenle/TankoVault/commit/a4d2b8b0c2739d7c238e8a881f9f68f2285b1b7f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.29 ([#104](https://github.com/TimSchoenle/TankoVault/issues/104)) ([8ee2b70](https://github.com/TimSchoenle/TankoVault/commit/8ee2b7032605c4e0a4a5a7126be98387e508d6e9))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.30 ([#204](https://github.com/TimSchoenle/TankoVault/issues/204)) ([6a894fc](https://github.com/TimSchoenle/TankoVault/commit/6a894fc1ac87b84d3d06b91904dd86db37a42b44))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.31 ([#228](https://github.com/TimSchoenle/TankoVault/issues/228)) ([1eb5c9a](https://github.com/TimSchoenle/TankoVault/commit/1eb5c9a1b121f13e89fc85dc3a5008c61201f1e4))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.32 ([#264](https://github.com/TimSchoenle/TankoVault/issues/264)) ([92bbad0](https://github.com/TimSchoenle/TankoVault/commit/92bbad0e306aec1985dae680868ed5bd13318d01))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.33 ([#317](https://github.com/TimSchoenle/TankoVault/issues/317)) ([b5635c0](https://github.com/TimSchoenle/TankoVault/commit/b5635c039975e610c62f7a2f217ecc8002270758))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.34 ([#343](https://github.com/TimSchoenle/TankoVault/issues/343)) ([7487470](https://github.com/TimSchoenle/TankoVault/commit/748747020233a95331ec896283c34a5d41ad92d8))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.35 ([#357](https://github.com/TimSchoenle/TankoVault/issues/357)) ([154d3eb](https://github.com/TimSchoenle/TankoVault/commit/154d3eb86ac5a8693edfd929f923f2722b63b810))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.36 ([#385](https://github.com/TimSchoenle/TankoVault/issues/385)) ([3e15169](https://github.com/TimSchoenle/TankoVault/commit/3e15169f40dc323903b9adbdd71fc4eb96f555e3))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.0 ([#64](https://github.com/TimSchoenle/TankoVault/issues/64)) ([dbacb87](https://github.com/TimSchoenle/TankoVault/commit/dbacb87069021fb5f97b324007a8cfbe6a00bca6))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.1 ([#218](https://github.com/TimSchoenle/TankoVault/issues/218)) ([c033a86](https://github.com/TimSchoenle/TankoVault/commit/c033a868af42e5bd18664f5bfe9e29eab79228a2))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.2 ([#248](https://github.com/TimSchoenle/TankoVault/issues/248)) ([a026060](https://github.com/TimSchoenle/TankoVault/commit/a026060067b3c05d99610ad9de6121d262f87426))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.3 ([#287](https://github.com/TimSchoenle/TankoVault/issues/287)) ([1a0555b](https://github.com/TimSchoenle/TankoVault/commit/1a0555be68d24c94824f3f9e6e56a11c3396dea7))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.4.0 ([#320](https://github.com/TimSchoenle/TankoVault/issues/320)) ([b2ee1c8](https://github.com/TimSchoenle/TankoVault/commit/b2ee1c80bc7dc1424f42fd9733e4d0753197b222))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.4.1 ([#344](https://github.com/TimSchoenle/TankoVault/issues/344)) ([2093e86](https://github.com/TimSchoenle/TankoVault/commit/2093e864d422e3911d656ac820125089d715f028))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.0 ([#360](https://github.com/TimSchoenle/TankoVault/issues/360)) ([e372c9a](https://github.com/TimSchoenle/TankoVault/commit/e372c9a991944eab14a3ddcf920257128ca3bf82))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.1 ([#367](https://github.com/TimSchoenle/TankoVault/issues/367)) ([3fa510b](https://github.com/TimSchoenle/TankoVault/commit/3fa510b8d1ea93523b6e1404cd50bd5b69839168))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.1.2 ([#314](https://github.com/TimSchoenle/TankoVault/issues/314)) ([949b608](https://github.com/TimSchoenle/TankoVault/commit/949b608733f56fc39f9f9649ef0d3b02800a9dbf))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.1.3 ([#346](https://github.com/TimSchoenle/TankoVault/issues/346)) ([b86cc5d](https://github.com/TimSchoenle/TankoVault/commit/b86cc5dbf0ed59de0b4bea99ebfe93eb38d02151))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.0 ([#361](https://github.com/TimSchoenle/TankoVault/issues/361)) ([775c597](https://github.com/TimSchoenle/TankoVault/commit/775c597b8e5fff3398117376164e10353e578676))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.1 ([#368](https://github.com/TimSchoenle/TankoVault/issues/368)) ([b88c699](https://github.com/TimSchoenle/TankoVault/commit/b88c699734870ecf004cd27ae24c6992f047b230))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.4 ([#312](https://github.com/TimSchoenle/TankoVault/issues/312)) ([9b135f6](https://github.com/TimSchoenle/TankoVault/commit/9b135f62e26da44c118e4fb222a4702b92369a1c))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.5 ([#325](https://github.com/TimSchoenle/TankoVault/issues/325)) ([3da5ea4](https://github.com/TimSchoenle/TankoVault/commit/3da5ea4cea7d2089e58f9df19f1bfbd647628db7))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.6 ([#358](https://github.com/TimSchoenle/TankoVault/issues/358)) ([869d5d0](https://github.com/TimSchoenle/TankoVault/commit/869d5d070e030a39563741a11f2d9aa447a00704))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.7 ([#369](https://github.com/TimSchoenle/TankoVault/issues/369)) ([806589f](https://github.com/TimSchoenle/TankoVault/commit/806589f07b251cef9301e6c7b93d5433ac0d2c88))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.8 ([#373](https://github.com/TimSchoenle/TankoVault/issues/373)) ([ce6d280](https://github.com/TimSchoenle/TankoVault/commit/ce6d280d7ecb28a2f5ec7c9f028b272fa16fada7))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.9 ([#387](https://github.com/TimSchoenle/TankoVault/issues/387)) ([9029b1d](https://github.com/TimSchoenle/TankoVault/commit/9029b1d881f63e96893ab2f558e4f120c33f1668))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.1 ([#105](https://github.com/TimSchoenle/TankoVault/issues/105)) ([107d4e0](https://github.com/TimSchoenle/TankoVault/commit/107d4e01ac36001b78755ac69761042320a7e6a0))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.10 ([#388](https://github.com/TimSchoenle/TankoVault/issues/388)) ([9bbcdd4](https://github.com/TimSchoenle/TankoVault/commit/9bbcdd4a16234cd3e508b3c97f98f0c441c9c279))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.2 ([#227](https://github.com/TimSchoenle/TankoVault/issues/227)) ([4816f65](https://github.com/TimSchoenle/TankoVault/commit/4816f651fa52b394511a1e17c8aadd7db0f4d2f3))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.3 ([#236](https://github.com/TimSchoenle/TankoVault/issues/236)) ([dd8a3f3](https://github.com/TimSchoenle/TankoVault/commit/dd8a3f39dccb42144dbf55908e8e6295535fde2c))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.4 ([#311](https://github.com/TimSchoenle/TankoVault/issues/311)) ([77028c5](https://github.com/TimSchoenle/TankoVault/commit/77028c507f842750b44a3ab077fb843666ddfea6))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.5 ([#326](https://github.com/TimSchoenle/TankoVault/issues/326)) ([6962e33](https://github.com/TimSchoenle/TankoVault/commit/6962e336a93bc4809e96fd86c55b060a2c07557c))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.6 ([#347](https://github.com/TimSchoenle/TankoVault/issues/347)) ([560a5cc](https://github.com/TimSchoenle/TankoVault/commit/560a5cc6777893dd859839a8924520f82f42715d))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.7 ([#359](https://github.com/TimSchoenle/TankoVault/issues/359)) ([0b1e673](https://github.com/TimSchoenle/TankoVault/commit/0b1e6734c8218eed59b62aea10fd96bdfe255870))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.8 ([#370](https://github.com/TimSchoenle/TankoVault/issues/370)) ([fae292e](https://github.com/TimSchoenle/TankoVault/commit/fae292e69cabf02e24a500377d011c51a21f69b1))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.9 ([#374](https://github.com/TimSchoenle/TankoVault/issues/374)) ([4b75855](https://github.com/TimSchoenle/TankoVault/commit/4b75855dfdb36b98233c4dab208e229513ed2db5))
* **deps:** update timschoenle/actions/actions/rust/auto-format to vactions-rust-auto-format-v1.1.9 ([#63](https://github.com/TimSchoenle/TankoVault/issues/63)) ([c20efd0](https://github.com/TimSchoenle/TankoVault/commit/c20efd0e1101a684d283058201f95a892fbeccf6))
* **deps:** update zizmorcore/zizmor-action action to v0.6.2 ([#75](https://github.com/TimSchoenle/TankoVault/issues/75)) ([e3b2b77](https://github.com/TimSchoenle/TankoVault/commit/e3b2b77e5d3fa100ba6fdb0bbdb9b06bb8e264da))
* **deps:** update zizmorcore/zizmor-action action to v0.6.4 ([#377](https://github.com/TimSchoenle/TankoVault/issues/377)) ([9b19704](https://github.com/TimSchoenle/TankoVault/commit/9b197046aebe30b39ba37ef10591d0c8068b6c08))
* lockfile update ([8f6efc6](https://github.com/TimSchoenle/TankoVault/commit/8f6efc62fe8dae73f5ca57f7c2d4ea5ec658c4d0))
* release main ([#103](https://github.com/TimSchoenle/TankoVault/issues/103)) ([bb4518b](https://github.com/TimSchoenle/TankoVault/commit/bb4518bb60db18c2a11764a81a5f72ea8a7a0ada))
* release main ([#107](https://github.com/TimSchoenle/TankoVault/issues/107)) ([7721695](https://github.com/TimSchoenle/TankoVault/commit/772169547d2d2144004fe4789412e4dedb20c03b))
* release main ([#109](https://github.com/TimSchoenle/TankoVault/issues/109)) ([35b9634](https://github.com/TimSchoenle/TankoVault/commit/35b9634c1fd236bfff03e2da032175962049b9ff))
* release main ([#112](https://github.com/TimSchoenle/TankoVault/issues/112)) ([db34ad8](https://github.com/TimSchoenle/TankoVault/commit/db34ad8d43be3202103f26ab5f5c3ea8a3106194))
* release main ([#116](https://github.com/TimSchoenle/TankoVault/issues/116)) ([c2af744](https://github.com/TimSchoenle/TankoVault/commit/c2af744c923d467620713ef509c7179fd78a30df))
* release main ([#126](https://github.com/TimSchoenle/TankoVault/issues/126)) ([8547cc8](https://github.com/TimSchoenle/TankoVault/commit/8547cc86b99c9468e1303cbbd022d60e48ad1fdb))
* release main ([#130](https://github.com/TimSchoenle/TankoVault/issues/130)) ([61bc55b](https://github.com/TimSchoenle/TankoVault/commit/61bc55b8887985ac53e156ec111d11b2ea35a477))
* release main ([#134](https://github.com/TimSchoenle/TankoVault/issues/134)) ([5412a17](https://github.com/TimSchoenle/TankoVault/commit/5412a175b0f3632a5fe21d4f07f1d6044f0fcc40))
* release main ([#138](https://github.com/TimSchoenle/TankoVault/issues/138)) ([d2bce60](https://github.com/TimSchoenle/TankoVault/commit/d2bce6089602bc610152f5648ec82f4a3533644b))
* release main ([#144](https://github.com/TimSchoenle/TankoVault/issues/144)) ([ac2d49e](https://github.com/TimSchoenle/TankoVault/commit/ac2d49ee5de9cbb47b20e3d5b78c61e3d974f35e))
* release main ([#151](https://github.com/TimSchoenle/TankoVault/issues/151)) ([1130f40](https://github.com/TimSchoenle/TankoVault/commit/1130f40b5361c0256244e1e7e2d7f49430ff3ec0))
* release main ([#156](https://github.com/TimSchoenle/TankoVault/issues/156)) ([1de5a11](https://github.com/TimSchoenle/TankoVault/commit/1de5a11c09e3368764096535ff8540f8c5fde799))
* release main ([#160](https://github.com/TimSchoenle/TankoVault/issues/160)) ([ddea89f](https://github.com/TimSchoenle/TankoVault/commit/ddea89fcd929448ac243cb64aa2925fe4c065de7))
* release main ([#163](https://github.com/TimSchoenle/TankoVault/issues/163)) ([ed9d8ae](https://github.com/TimSchoenle/TankoVault/commit/ed9d8aeeb6bfade0d0fbab356000333bf098a5aa))
* release main ([#167](https://github.com/TimSchoenle/TankoVault/issues/167)) ([203d4c1](https://github.com/TimSchoenle/TankoVault/commit/203d4c17844df15e42221b622921a7b2042f14bf))
* release main ([#170](https://github.com/TimSchoenle/TankoVault/issues/170)) ([d47df0e](https://github.com/TimSchoenle/TankoVault/commit/d47df0edd6d59b79f2bf087369f7c88b84d2680f))
* release main ([#174](https://github.com/TimSchoenle/TankoVault/issues/174)) ([3c1b09b](https://github.com/TimSchoenle/TankoVault/commit/3c1b09b6d652c344103cdf6e5a0b034d1f3dfea5))
* release main ([#177](https://github.com/TimSchoenle/TankoVault/issues/177)) ([5ad3b32](https://github.com/TimSchoenle/TankoVault/commit/5ad3b323cf4de3c453695dcecc5e5a098aea8a14))
* release main ([#179](https://github.com/TimSchoenle/TankoVault/issues/179)) ([ccd784b](https://github.com/TimSchoenle/TankoVault/commit/ccd784b6fb6701b37b6208d5887f9fe123ee8cf6))
* release main ([#182](https://github.com/TimSchoenle/TankoVault/issues/182)) ([924e2ce](https://github.com/TimSchoenle/TankoVault/commit/924e2ce5eab9818a6c03af5e12cd53c4fd3b5e84))
* release main ([#185](https://github.com/TimSchoenle/TankoVault/issues/185)) ([8d666b8](https://github.com/TimSchoenle/TankoVault/commit/8d666b8282df333e8b738303061f25e2161338fb))
* release main ([#189](https://github.com/TimSchoenle/TankoVault/issues/189)) ([fc55345](https://github.com/TimSchoenle/TankoVault/commit/fc553457a67827dba5df2614ceb0682426dfcef0))
* release main ([#193](https://github.com/TimSchoenle/TankoVault/issues/193)) ([3d1bb89](https://github.com/TimSchoenle/TankoVault/commit/3d1bb8954629a55cd4652e45efb8531a06d12ef4))
* release main ([#196](https://github.com/TimSchoenle/TankoVault/issues/196)) ([2c1b770](https://github.com/TimSchoenle/TankoVault/commit/2c1b7703160173362bfbaec8554eb129258de9f9))
* release main ([#200](https://github.com/TimSchoenle/TankoVault/issues/200)) ([7eca067](https://github.com/TimSchoenle/TankoVault/commit/7eca0673e28a20a9650485afa2721c20b405fe52))
* release main ([#205](https://github.com/TimSchoenle/TankoVault/issues/205)) ([00820f8](https://github.com/TimSchoenle/TankoVault/commit/00820f84fe8999e3a96523fb0073cca2d2ae0b59))
* release main ([#210](https://github.com/TimSchoenle/TankoVault/issues/210)) ([b30e649](https://github.com/TimSchoenle/TankoVault/commit/b30e64910cc425800e16a5bfaa49aaa5864d8a94))
* release main ([#211](https://github.com/TimSchoenle/TankoVault/issues/211)) ([3b1f507](https://github.com/TimSchoenle/TankoVault/commit/3b1f5074b4a03fd683e3de4559d29a23e625eb4a))
* release main ([#214](https://github.com/TimSchoenle/TankoVault/issues/214)) ([9e7f987](https://github.com/TimSchoenle/TankoVault/commit/9e7f9875d58514e495dffc800618070a3f98d35b))
* release main ([#216](https://github.com/TimSchoenle/TankoVault/issues/216)) ([2784d39](https://github.com/TimSchoenle/TankoVault/commit/2784d391bbf0856ecc14da0734ada1c5de59f687))
* release main ([#223](https://github.com/TimSchoenle/TankoVault/issues/223)) ([81d5619](https://github.com/TimSchoenle/TankoVault/commit/81d5619f0caa5ca1f66e9fdfa7b8a7675c0cf599))
* release main ([#225](https://github.com/TimSchoenle/TankoVault/issues/225)) ([e589ccf](https://github.com/TimSchoenle/TankoVault/commit/e589ccf098e3bc402f7bc941665881be720e4d07))
* release main ([#234](https://github.com/TimSchoenle/TankoVault/issues/234)) ([8d5f338](https://github.com/TimSchoenle/TankoVault/commit/8d5f33808f0d24ebea4b80896cd15e8c82ba813f))
* release main ([#241](https://github.com/TimSchoenle/TankoVault/issues/241)) ([56b38d1](https://github.com/TimSchoenle/TankoVault/commit/56b38d14bf2ab60b2e822d4955300218868866ac))
* release main ([#243](https://github.com/TimSchoenle/TankoVault/issues/243)) ([2f23508](https://github.com/TimSchoenle/TankoVault/commit/2f235083290522634d45f87a6de3e3029a065887))
* release main ([#246](https://github.com/TimSchoenle/TankoVault/issues/246)) ([8f206fc](https://github.com/TimSchoenle/TankoVault/commit/8f206fc06a4c27679454d360ddc65b124b70b25e))
* release main ([#256](https://github.com/TimSchoenle/TankoVault/issues/256)) ([c86015f](https://github.com/TimSchoenle/TankoVault/commit/c86015f5548fdb67154f71c8ba4578687e541c39))
* release main ([#258](https://github.com/TimSchoenle/TankoVault/issues/258)) ([6ed5bac](https://github.com/TimSchoenle/TankoVault/commit/6ed5bac9dc46ba6ac33fdd9dbf45b186b88b4a42))
* release main ([#262](https://github.com/TimSchoenle/TankoVault/issues/262)) ([18f4b1a](https://github.com/TimSchoenle/TankoVault/commit/18f4b1afc91ec14881a6d0f4167625c1362d6827))
* release main ([#265](https://github.com/TimSchoenle/TankoVault/issues/265)) ([a664aeb](https://github.com/TimSchoenle/TankoVault/commit/a664aeb96beb5cd327f2aee642b50fe339f548b6))
* release main ([#270](https://github.com/TimSchoenle/TankoVault/issues/270)) ([8c72b69](https://github.com/TimSchoenle/TankoVault/commit/8c72b69a8eb105fb61d819388c8701826f07285d))
* release main ([#271](https://github.com/TimSchoenle/TankoVault/issues/271)) ([26ba673](https://github.com/TimSchoenle/TankoVault/commit/26ba673cc05bba6c380cbb3cf854b28099821a39))
* release main ([#275](https://github.com/TimSchoenle/TankoVault/issues/275)) ([d37f21b](https://github.com/TimSchoenle/TankoVault/commit/d37f21b892623a155a10361dd2c65023a8fb47ba))
* release main ([#281](https://github.com/TimSchoenle/TankoVault/issues/281)) ([f3756f4](https://github.com/TimSchoenle/TankoVault/commit/f3756f41dcf7f907ef8de24fa9fe298f6bd85b90))
* release main ([#284](https://github.com/TimSchoenle/TankoVault/issues/284)) ([5b60b89](https://github.com/TimSchoenle/TankoVault/commit/5b60b89d04fcfeb657689d100499866d3a5f7e26))
* release main ([#296](https://github.com/TimSchoenle/TankoVault/issues/296)) ([ed9cbcc](https://github.com/TimSchoenle/TankoVault/commit/ed9cbcc1c5621887e299cc1812432aeb2e7bc0e5))
* release main ([#302](https://github.com/TimSchoenle/TankoVault/issues/302)) ([f0e485b](https://github.com/TimSchoenle/TankoVault/commit/f0e485b91a687c21d3fbdd2bf4ec05998128055e))
* release main ([#306](https://github.com/TimSchoenle/TankoVault/issues/306)) ([73f9463](https://github.com/TimSchoenle/TankoVault/commit/73f946309031af8b06e4263170460cf9abd21932))
* release main ([#330](https://github.com/TimSchoenle/TankoVault/issues/330)) ([be99550](https://github.com/TimSchoenle/TankoVault/commit/be995507824ec0d657ca83cea0aec264de99e349))
* release main ([#333](https://github.com/TimSchoenle/TankoVault/issues/333)) ([9594201](https://github.com/TimSchoenle/TankoVault/commit/9594201808b53adcd9fa3c88fe50da6713ffd474))
* release main ([#337](https://github.com/TimSchoenle/TankoVault/issues/337)) ([5314066](https://github.com/TimSchoenle/TankoVault/commit/53140665714b810fed2bf39481bebfb50aa1c5ba))
* release main ([#339](https://github.com/TimSchoenle/TankoVault/issues/339)) ([b987194](https://github.com/TimSchoenle/TankoVault/commit/b98719492b3a87036926b8df444e19dca77bd87c))
* release main ([#350](https://github.com/TimSchoenle/TankoVault/issues/350)) ([c8be5f9](https://github.com/TimSchoenle/TankoVault/commit/c8be5f933c34afe2d6071ddbc0f53e1ef314e359))
* release main ([#353](https://github.com/TimSchoenle/TankoVault/issues/353)) ([8d967d3](https://github.com/TimSchoenle/TankoVault/commit/8d967d3c9b6131be5c2cedb0bbd01be3668c43be))
* release main ([#354](https://github.com/TimSchoenle/TankoVault/issues/354)) ([d3b9ec0](https://github.com/TimSchoenle/TankoVault/commit/d3b9ec05cda64f08fbecdc59aac866d50bb5712d))
* release main ([#38](https://github.com/TimSchoenle/TankoVault/issues/38)) ([3711052](https://github.com/TimSchoenle/TankoVault/commit/3711052df841d796a4dfc31c05a46b3c530c4d77))
* release main ([#389](https://github.com/TimSchoenle/TankoVault/issues/389)) ([c6569c2](https://github.com/TimSchoenle/TankoVault/commit/c6569c25a1925f6c4a0bc9ee9327c1fe9dd6f94d))
* release main ([#42](https://github.com/TimSchoenle/TankoVault/issues/42)) ([4c21da4](https://github.com/TimSchoenle/TankoVault/commit/4c21da4bc5b1bd97e6729190f7ca01dd3d831f06))
* release main ([#43](https://github.com/TimSchoenle/TankoVault/issues/43)) ([a882c11](https://github.com/TimSchoenle/TankoVault/commit/a882c11d661af5dfc92521789c6ae961e16d1ab5))
* release main ([#44](https://github.com/TimSchoenle/TankoVault/issues/44)) ([65a180a](https://github.com/TimSchoenle/TankoVault/commit/65a180abe510adefd6980385eb1925e54e23ecb5))
* release main ([#45](https://github.com/TimSchoenle/TankoVault/issues/45)) ([d979e34](https://github.com/TimSchoenle/TankoVault/commit/d979e342c7efbed9312d25be4fef278b0dfd2e35))
* release main ([#46](https://github.com/TimSchoenle/TankoVault/issues/46)) ([afde0fe](https://github.com/TimSchoenle/TankoVault/commit/afde0fe0c365d45e7315ecd1a3617577e89d922d))
* release main ([#47](https://github.com/TimSchoenle/TankoVault/issues/47)) ([2074cec](https://github.com/TimSchoenle/TankoVault/commit/2074cecf5210c81aa8116f12d5a3cd8dd8ea4ec9))
* release main ([#50](https://github.com/TimSchoenle/TankoVault/issues/50)) ([2507d29](https://github.com/TimSchoenle/TankoVault/commit/2507d29551fd75a7c1130de65ad6d6e349f111d7))
* release main ([#58](https://github.com/TimSchoenle/TankoVault/issues/58)) ([73c3535](https://github.com/TimSchoenle/TankoVault/commit/73c353569546c1c053af1886220497ebcfe31c1d))
* release main ([#65](https://github.com/TimSchoenle/TankoVault/issues/65)) ([d5688ec](https://github.com/TimSchoenle/TankoVault/commit/d5688ec3a45f2a8d58e2061bce1d39a9bdb9262a))
* release main ([#67](https://github.com/TimSchoenle/TankoVault/issues/67)) ([81598f2](https://github.com/TimSchoenle/TankoVault/commit/81598f2d7b89cb6c7b75e62fe40ddd82dc1417c7))
* release main ([#70](https://github.com/TimSchoenle/TankoVault/issues/70)) ([29cf8e0](https://github.com/TimSchoenle/TankoVault/commit/29cf8e04536abfaec9442ab1d99afe59d8f9c833))
* release main ([#74](https://github.com/TimSchoenle/TankoVault/issues/74)) ([5e68a6c](https://github.com/TimSchoenle/TankoVault/commit/5e68a6c145c6e8c52b9a82e0cbc12f8dd8762d65))
* release main ([#81](https://github.com/TimSchoenle/TankoVault/issues/81)) ([e5b6c8b](https://github.com/TimSchoenle/TankoVault/commit/e5b6c8b0bd69ed24b10393df80d2c09c14726995))
* release main ([#83](https://github.com/TimSchoenle/TankoVault/issues/83)) ([c180c75](https://github.com/TimSchoenle/TankoVault/commit/c180c756014d07448f22fee1e57b662c931de577))
* release main ([#85](https://github.com/TimSchoenle/TankoVault/issues/85)) ([2ba86b1](https://github.com/TimSchoenle/TankoVault/commit/2ba86b1cf59e7b65258aa5437e08f907182eca0b))
* release main ([#88](https://github.com/TimSchoenle/TankoVault/issues/88)) ([590aa21](https://github.com/TimSchoenle/TankoVault/commit/590aa21d713dea61bb4c6f71bd51e828b7cb3499))
* release main ([#90](https://github.com/TimSchoenle/TankoVault/issues/90)) ([41c5eb1](https://github.com/TimSchoenle/TankoVault/commit/41c5eb14ec38b29c0d112297c74d09e8338bc0a1))
* release main ([#93](https://github.com/TimSchoenle/TankoVault/issues/93)) ([c4925e1](https://github.com/TimSchoenle/TankoVault/commit/c4925e1db9f4bc22dcdda845d4dc17bc4355271a))
* release main ([#98](https://github.com/TimSchoenle/TankoVault/issues/98)) ([20de152](https://github.com/TimSchoenle/TankoVault/commit/20de1524be2b52d88c19ff81cf0210048293b3ef))
* update wreq to remove GPL-3.0 licence ([3fdee96](https://github.com/TimSchoenle/TankoVault/commit/3fdee96dd05154daefd2254cc0e43a047de84914))


### Dependencies

* **deps:** lock file maintenance ([#173](https://github.com/TimSchoenle/TankoVault/issues/173)) ([9b60a63](https://github.com/TimSchoenle/TankoVault/commit/9b60a6339bfd4ba4affab8e34cd990621155d3e0))
* **deps:** lock file maintenance ([#235](https://github.com/TimSchoenle/TankoVault/issues/235)) ([705abff](https://github.com/TimSchoenle/TankoVault/commit/705abffd4b2085e61d5ea86bcfe5c91bf8ba7b2f))
* **deps:** lock file maintenance ([#280](https://github.com/TimSchoenle/TankoVault/issues/280)) ([f6719eb](https://github.com/TimSchoenle/TankoVault/commit/f6719ebd6042d25706d34d604443e790b8e37896))
* **deps:** lock file maintenance ([#282](https://github.com/TimSchoenle/TankoVault/issues/282)) ([0da1105](https://github.com/TimSchoenle/TankoVault/commit/0da11054a6614cbf76d154fc7d191d9a341c7431))
* **deps:** lock file maintenance ([#32](https://github.com/TimSchoenle/TankoVault/issues/32)) ([0584614](https://github.com/TimSchoenle/TankoVault/commit/0584614a0e6c384b495615ca3fe1f75b78f384b6))
* **deps:** lock file maintenance ([#49](https://github.com/TimSchoenle/TankoVault/issues/49)) ([6ce45cf](https://github.com/TimSchoenle/TankoVault/commit/6ce45cf111880cbcca54b3b79e66f40ad4fed719))

## [9.0.0](https://github.com/TimSchoenle/TankoVault/compare/v8.11.0...v9.0.0) (2026-09-14)


### ⚠ BREAKING CHANGES

* **db:** halve chapter storage and bound the unchecked inputs ([#240](https://github.com/TimSchoenle/TankoVault/issues/240))
* **api-client:** read the nullable schema fields the API actually sends ([#198](https://github.com/TimSchoenle/TankoVault/issues/198))
* **providers:** keep built-in presets in step with the build, and let operators break away ([#194](https://github.com/TimSchoenle/TankoVault/issues/194))
* **adapters:** onboard fifteen sources, model paid early access, and fix the catalogue caps that truncated scans ([#186](https://github.com/TimSchoenle/TankoVault/issues/186))
* **config:** move branding and copyright into a [branding] config block ([#190](https://github.com/TimSchoenle/TankoVault/issues/190))
* **internal:** give every inter-service caller its own identity and type the sync contract ([#183](https://github.com/TimSchoenle/TankoVault/issues/183))
* **catalogue,recsys:** gate adult content behind a deployment flag and a per-reader opt-in ([#129](https://github.com/TimSchoenle/TankoVault/issues/129))
* **notifications:** readable rows, grouping, and preferences that gate delivery ([#117](https://github.com/TimSchoenle/TankoVault/issues/117))
* replace FlareSolverr with TRAWL as the solver back-end ([#55](https://github.com/TimSchoenle/TankoVault/issues/55))

### Features

* **adapters:** add 58 provider presets, verified end to end ([#300](https://github.com/TimSchoenle/TankoVault/issues/300)) ([ec916b0](https://github.com/TimSchoenle/TankoVault/commit/ec916b0887585e12e8fe797c1ba894887ea87310))
* **adapters:** drop the comick preset and its adapter ([#206](https://github.com/TimSchoenle/TankoVault/issues/206)) ([3040a2f](https://github.com/TimSchoenle/TankoVault/commit/3040a2f32b860ab0552ea651ff146ff87cadee62))
* **adapters:** onboard fifteen sources, model paid early access, and fix the catalogue caps that truncated scans ([#186](https://github.com/TimSchoenle/TankoVault/issues/186)) ([bdd5326](https://github.com/TimSchoenle/TankoVault/commit/bdd5326dd6eb802d8e795f7cf6cca1a4cbd39ca0))
* **adapters:** onboard thirty sources, and fix the family defaults that silently truncated scans ([#207](https://github.com/TimSchoenle/TankoVault/issues/207)) ([f4b5863](https://github.com/TimSchoenle/TankoVault/commit/f4b5863f76b5bbdbc8144d0cbb9dfff1010ece0e))
* **adapters:** remove the manhuarm source ([#332](https://github.com/TimSchoenle/TankoVault/issues/332)) ([4a7d1d0](https://github.com/TimSchoenle/TankoVault/commit/4a7d1d01053c95fb7d141d2eb8a1142d476d9b07))
* **adapters:** retire 31 low-quality built-in providers ([#386](https://github.com/TimSchoenle/TankoVault/issues/386)) ([d85b316](https://github.com/TimSchoenle/TankoVault/commit/d85b316708a004ed96d15e8c5f33175bdb257ea7))
* add 2fa ([#139](https://github.com/TimSchoenle/TankoVault/issues/139)) ([288ace0](https://github.com/TimSchoenle/TankoVault/commit/288ace009fef068d7188d263406d0c95a52cfceb))
* add anilist meta enrincher ([#3](https://github.com/TimSchoenle/TankoVault/issues/3)) ([39346df](https://github.com/TimSchoenle/TankoVault/commit/39346df2fdc24882c4636efd9c687d04e4092dff))
* add chapter adapter outlier detection ([9cc7560](https://github.com/TimSchoenle/TankoVault/commit/9cc7560395ab2f1f9cdd78c2832aec8603e868dc))
* add file-backed configuration layers ([31cd512](https://github.com/TimSchoenle/TankoVault/commit/31cd5127731720c7ffeb85f5ab9669a2ba16b5fd))
* add independent read history tracking feature ([#2](https://github.com/TimSchoenle/TankoVault/issues/2)) ([002f9a6](https://github.com/TimSchoenle/TankoVault/commit/002f9a642c4c670ee20cc8c0a403520a97ac2c4e))
* add passkey support ([7dbd7c7](https://github.com/TimSchoenle/TankoVault/commit/7dbd7c7f86f0e8a7ce0b7ac05f7e91e6221efe32))
* add prototype ([09a7c06](https://github.com/TimSchoenle/TankoVault/commit/09a7c0665cb196d8ee166d2b3ad1fcb9262c04c0))
* **api,frontend:** let readers choose which source a series opens on ([#127](https://github.com/TimSchoenle/TankoVault/issues/127)) ([d0e6dd5](https://github.com/TimSchoenle/TankoVault/commit/d0e6dd59de3ac855e63d7363056ea844051483cd))
* **api:** give the super user a stored grant for every capability at startup ([#155](https://github.com/TimSchoenle/TankoVault/issues/155)) ([b998d24](https://github.com/TimSchoenle/TankoVault/commit/b998d2402c73560593057632396f3aabc844fe52))
* **api:** lock the whole deployment behind an account with accounts.required ([#188](https://github.com/TimSchoenle/TankoVault/issues/188)) ([9e393f2](https://github.com/TimSchoenle/TankoVault/commit/9e393f2b5b6cc79049dceb08fa132365c0626605))
* **api:** reconcile the deployment's super user at startup ([#154](https://github.com/TimSchoenle/TankoVault/issues/154)) ([806ff30](https://github.com/TimSchoenle/TankoVault/commit/806ff30f4e18a42393b26f737b3e8db7ff9a3aeb))
* **api:** track a series when a chapter is marked read ([#289](https://github.com/TimSchoenle/TankoVault/issues/289)) ([1f4f5dc](https://github.com/TimSchoenle/TankoVault/commit/1f4f5dc77cf662973c55b49c619afbaa4251e46c))
* **auth:** make the step-up prompt a modal that resumes what it interrupted ([#176](https://github.com/TimSchoenle/TankoVault/issues/176)) ([9d78962](https://github.com/TimSchoenle/TankoVault/commit/9d789621ed77909655f74e4a6eda0b4d29bca77f))
* **catalogue,recsys:** gate adult content behind a deployment flag and a per-reader opt-in ([#129](https://github.com/TimSchoenle/TankoVault/issues/129)) ([2feeb24](https://github.com/TimSchoenle/TankoVault/commit/2feeb24db5d64d4da24caa0b9324889cd42aff45))
* **ci:** publish only the images a release changed ([#61](https://github.com/TimSchoenle/TankoVault/issues/61)) ([4f3d4df](https://github.com/TimSchoenle/TankoVault/commit/4f3d4dffb61d2e807bbfd9634e9f691731ae2b38))
* **client:** let the server name the update channel it supports ([#199](https://github.com/TimSchoenle/TankoVault/issues/199)) ([8a1a104](https://github.com/TimSchoenle/TankoVault/commit/8a1a1048ec01f8b477565ee7430ab994a1d35720))
* **config:** move branding and copyright into a [branding] config block ([#190](https://github.com/TimSchoenle/TankoVault/issues/190)) ([ac48306](https://github.com/TimSchoenle/TankoVault/commit/ac483061c65f0a80287914d270dbc4868a1ac1bc))
* **config:** take terrace-config v0.9.0, and split the writer from the gate ([#257](https://github.com/TimSchoenle/TankoVault/issues/257)) ([8876523](https://github.com/TimSchoenle/TankoVault/commit/8876523045852d93b7aab140d5df42dd898d3211))
* **config:** update terrace-config to 0.5.0 and generate the README ([#244](https://github.com/TimSchoenle/TankoVault/issues/244)) ([da04d40](https://github.com/TimSchoenle/TankoVault/commit/da04d4093f48d00c41eaa03116f1c071353627fd))
* **console:** catalogue maintenance — bulk delete, purge, and three console fixes ([#146](https://github.com/TimSchoenle/TankoVault/issues/146)) ([e01bd9d](https://github.com/TimSchoenle/TankoVault/commit/e01bd9db537130697b3364d62ac1436969e24066))
* **console:** make the scan queue's filters real and show what a run is doing ([#164](https://github.com/TimSchoenle/TankoVault/issues/164)) ([e303f1b](https://github.com/TimSchoenle/TankoVault/commit/e303f1b09a5d6bd38afcff99c180c7d77a48063e))
* **console:** operator console v2 — phases 1–3 ([#106](https://github.com/TimSchoenle/TankoVault/issues/106)) ([b433660](https://github.com/TimSchoenle/TankoVault/commit/b43366091155401d5f3f1a6daee869b19fcea412))
* **console:** run the whole-catalogue sweep to the end ([#269](https://github.com/TimSchoenle/TankoVault/issues/269)) ([ba8483b](https://github.com/TimSchoenle/TankoVault/commit/ba8483bc38eeb1865a243e6005f08dfa41ebbdf5))
* **console:** sweep the whole catalogue from the merge panel ([#260](https://github.com/TimSchoenle/TankoVault/issues/260)) ([471ffbc](https://github.com/TimSchoenle/TankoVault/commit/471ffbcfd1ad1c09e89996e77b54d5ebe7b20713))
* **console:** tune the automatic-merge policy from the merge panel ([#259](https://github.com/TimSchoenle/TankoVault/issues/259)) ([7bac0d2](https://github.com/TimSchoenle/TankoVault/commit/7bac0d22d832ff206cb94fa4fcf74b36311b1150))
* **deploy:** publish a configuration contract from every service image ([#251](https://github.com/TimSchoenle/TankoVault/issues/251)) ([fcb1ebe](https://github.com/TimSchoenle/TankoVault/commit/fcb1ebed0091e7a3e8da1e3454bfb0053c6f32e9))
* **desktop:** log to disk and write a crash report on panic ([#238](https://github.com/TimSchoenle/TankoVault/issues/238)) ([9953063](https://github.com/TimSchoenle/TankoVault/commit/9953063a17dc7f2eb6eee842d0717757d86cbb81))
* **domain,api:** give the installer's first account a super user grant ([#135](https://github.com/TimSchoenle/TankoVault/issues/135)) ([8416fd4](https://github.com/TimSchoenle/TankoVault/commit/8416fd418bd3d5dcffb303e5c2ea6b9b7663efdd))
* **Email:** add proper email features ([#5](https://github.com/TimSchoenle/TankoVault/issues/5)) ([c0c0dce](https://github.com/TimSchoenle/TankoVault/commit/c0c0dced3e3c1b6d40eb9ae7133919bdfa0211e1))
* **frontend:** accept a security key at the confirm-it-is-you prompt ([#148](https://github.com/TimSchoenle/TankoVault/issues/148)) ([8a94d8d](https://github.com/TimSchoenle/TankoVault/commit/8a94d8d0bb6f2f7da6e3e4f44a25a57051d715f5))
* **frontend:** admit cloudflare's edge-injected scripts behind two csp flags ([#149](https://github.com/TimSchoenle/TankoVault/issues/149)) ([f7e06c2](https://github.com/TimSchoenle/TankoVault/commit/f7e06c2af3083d40d4238ef7e8fae4f2403331e3))
* **frontend:** build and publish a native desktop client ([#113](https://github.com/TimSchoenle/TankoVault/issues/113)) ([a213bc0](https://github.com/TimSchoenle/TankoVault/commit/a213bc092c5c9c551246bc0b0e33c087d0c1dd8a))
* **frontend:** close the design audit's improvement backlog ([#290](https://github.com/TimSchoenle/TankoVault/issues/290)) ([1be25f3](https://github.com/TimSchoenle/TankoVault/commit/1be25f37d1ea85e950552d51b7e1de568b112ae7))
* **frontend:** fix the console's filters and rework search, discovery and the shelf ([#180](https://github.com/TimSchoenle/TankoVault/issues/180)) ([4c9eb55](https://github.com/TimSchoenle/TankoVault/commit/4c9eb5559932599da7a42701f5df1f8934b7bc90))
* **Frontend:** improve anilink syncing ([e4e5719](https://github.com/TimSchoenle/TankoVault/commit/e4e5719fa9a48c1c5e58a923fe23b83eb1a157c6))
* **frontend:** installer options, an in-app autostart switch, and a theme-aware scrollbar ([#136](https://github.com/TimSchoenle/TankoVault/issues/136)) ([76a09e1](https://github.com/TimSchoenle/TankoVault/commit/76a09e1df7b939cd0252d7799e2ba6e6ae8a7c52))
* **frontend:** keep the desktop client in the tray, and reopen it after an update ([#150](https://github.com/TimSchoenle/TankoVault/issues/150)) ([69e5ad9](https://github.com/TimSchoenle/TankoVault/commit/69e5ad9fc17a175f036254eedff4e6def3821ddd))
* **frontend:** keep the desktop refresh credential in the OS keyring ([#121](https://github.com/TimSchoenle/TankoVault/issues/121)) ([3c895ed](https://github.com/TimSchoenle/TankoVault/commit/3c895ed83d1f187b3d7acafa588c600e53414e09))
* **frontend:** page discover on a scroll sentinel and address the position ([#137](https://github.com/TimSchoenle/TankoVault/issues/137)) ([ccd7182](https://github.com/TimSchoenle/TankoVault/commit/ccd7182a53d325d9296a442cd5dacfdfe463d64b))
* **frontend:** render the third-party notices as a screen ([#285](https://github.com/TimSchoenle/TankoVault/issues/285)) ([42b4078](https://github.com/TimSchoenle/TankoVault/commit/42b4078501f3c1b795df38e94eb74e4feb71b7b6))
* **frontend:** show what a release changed when the desktop client updates ([#297](https://github.com/TimSchoenle/TankoVault/issues/297)) ([a944257](https://github.com/TimSchoenle/TankoVault/commit/a9442578c365ac9ab00d0feddfd2d268475d0ed9))
* **Frontend:** start implementing anilist sync feature ([b6e35a1](https://github.com/TimSchoenle/TankoVault/commit/b6e35a130e2bd1d50f452440ccdc07edfcb01be2))
* **frontend:** update the desktop client from the github releases ([#132](https://github.com/TimSchoenle/TankoVault/issues/132)) ([9d22618](https://github.com/TimSchoenle/TankoVault/commit/9d22618aedca620a804a0bf9083a797faf6935bf))
* improve crawler through wreq ([c879cd0](https://github.com/TimSchoenle/TankoVault/commit/c879cd04ba1c68140bb7253580c279f4261f1b91))
* **internal:** give every inter-service caller its own identity and type the sync contract ([#183](https://github.com/TimSchoenle/TankoVault/issues/183)) ([84f69f0](https://github.com/TimSchoenle/TankoVault/commit/84f69f08215173357f2e52a206597fe6643c8bb4))
* layout at scale, a bottom tab bar, and operator-published legal documents ([#68](https://github.com/TimSchoenle/TankoVault/issues/68)) ([43837ad](https://github.com/TimSchoenle/TankoVault/commit/43837ad749a3530d9b77b495b417cd885649ce3d))
* **matching,sync:** journal every automatic merge and sync decision, and make both revertible ([#120](https://github.com/TimSchoenle/TankoVault/issues/120)) ([789c828](https://github.com/TimSchoenle/TankoVault/commit/789c828a9400e7ceee8560c0b376323817d53ab4))
* **notifications:** readable rows, grouping, and preferences that gate delivery ([#117](https://github.com/TimSchoenle/TankoVault/issues/117)) ([c07ace7](https://github.com/TimSchoenle/TankoVault/commit/c07ace7842074eea5409041a126211c2d9753438))
* **observability:** a described metric catalogue, 23 new metrics, and a gate on both ([#66](https://github.com/TimSchoenle/TankoVault/issues/66)) ([7838410](https://github.com/TimSchoenle/TankoVault/commit/7838410bb62986d6102db312847b1fe6a0229b87))
* **providers:** keep built-in presets in step with the build, and let operators break away ([#194](https://github.com/TimSchoenle/TankoVault/issues/194)) ([b536e25](https://github.com/TimSchoenle/TankoVault/commit/b536e2501771baa0d35f2fd4c8b595c3c98da411))
* **recsys:** the suggestion-system design, pgvector, and a guard on merges ([#72](https://github.com/TimSchoenle/TankoVault/issues/72)) ([5d8eaf4](https://github.com/TimSchoenle/TankoVault/commit/5d8eaf400d4b8663e483b5d020937cd5d051b846))
* **recsys:** wire every published recommendation surface into the SPA ([#91](https://github.com/TimSchoenle/TankoVault/issues/91)) ([f2e6ab7](https://github.com/TimSchoenle/TankoVault/commit/f2e6ab7559409d80a3e7c31d22de247ba52ee0ee))
* replace FlareSolverr with TRAWL as the solver back-end ([#55](https://github.com/TimSchoenle/TankoVault/issues/55)) ([646cd03](https://github.com/TimSchoenle/TankoVault/commit/646cd03309639ec19f43ebd1a601cf9e1a6fa98f))
* reverse a merge from its own console section, act on a series from Tracking ([#291](https://github.com/TimSchoenle/TankoVault/issues/291)) ([3acd61b](https://github.com/TimSchoenle/TankoVault/commit/3acd61b0e4980f9470bc06ba57fa8e66a639291c))
* **scan:** report the stage a run is in and why it is taking that long ([#172](https://github.com/TimSchoenle/TankoVault/issues/172)) ([ecda051](https://github.com/TimSchoenle/TankoVault/commit/ecda0514eb5b5d5a651060caf69db0d6cab06595))
* **scan:** tell a provider's refusal from its answer, and stop re-asking a broken one ([#219](https://github.com/TimSchoenle/TankoVault/issues/219)) ([d57a68d](https://github.com/TimSchoenle/TankoVault/commit/d57a68d8a3742cbdd154bcc1186cb6eaad6acee3))
* **service:** add optional per-service Sentry error reporting and tracing ([#273](https://github.com/TimSchoenle/TankoVault/issues/273)) ([8a7a72d](https://github.com/TimSchoenle/TankoVault/commit/8a7a72d025eef57c4217b17f58fbb02ceb0bfd48))
* smart merge duplicated entries from the same adapter ([e68fef5](https://github.com/TimSchoenle/TankoVault/commit/e68fef5307948367b96d6519ff3953cc9e1b888f))
* update terrace to 0.10.0 and opt in to new nested feature ([#328](https://github.com/TimSchoenle/TankoVault/issues/328)) ([8623ed6](https://github.com/TimSchoenle/TankoVault/commit/8623ed6e00d508d550eee52fe275042cc93bd55f))
* update terrace to 0.11.0 ([#349](https://github.com/TimSchoenle/TankoVault/issues/349)) ([455d661](https://github.com/TimSchoenle/TankoVault/commit/455d6610d091264e7487c32389e0e866fe2cdf9b))


### Bug Fixes

* **Adapter:** kunmanga missing entries ([f3750e8](https://github.com/TimSchoenle/TankoVault/commit/f3750e84371f9fc5edd944d14fbc7550e4391623))
* **adapters:** drop prose novels from provider listings ([#335](https://github.com/TimSchoenle/TankoVault/issues/335)) ([113bd76](https://github.com/TimSchoenle/TankoVault/commit/113bd765eab34fc7f9a5493e3bdadc20b6b52ad1))
* **Adapters:** mandara full scan detection ([f75adfa](https://github.com/TimSchoenle/TankoVault/commit/f75adfa445264ad7b46242c7dc89f3f06aaafda1))
* **adapters:** read asura early access from is_premium and the window ([#239](https://github.com/TimSchoenle/TankoVault/issues/239)) ([826b4dd](https://github.com/TimSchoenle/TankoVault/commit/826b4ddc66880af9a320df6cb89918aba2a2928a))
* **adapters:** read kunmanga's latest feed from the updates slider ([#114](https://github.com/TimSchoenle/TankoVault/issues/114)) ([3efc407](https://github.com/TimSchoenle/TankoVault/commit/3efc407b51836fdd0b04b3e480c4ed7dc602d47d))
* **adapters:** read the coin badge as a chapter lock on rokaricomics ([#292](https://github.com/TimSchoenle/TankoVault/issues/292)) ([dd93805](https://github.com/TimSchoenle/TankoVault/commit/dd938056c3111fe6153edfff47b96f775e51b8a2))
* **adapters:** read the table-shaped mangathemesia info block ([#293](https://github.com/TimSchoenle/TankoVault/issues/293)) ([299c12b](https://github.com/TimSchoenle/TankoVault/commit/299c12bfc0f3389a9ee1a0b1603a48c962897a00))
* **adapters:** unbreak witchscans and the keyoapp family ([#237](https://github.com/TimSchoenle/TankoVault/issues/237)) ([6bced46](https://github.com/TimSchoenle/TankoVault/commit/6bced46058845ccd9e43ff858870c4808d754d06))
* **api-client:** read the nullable schema fields the API actually sends ([#198](https://github.com/TimSchoenle/TankoVault/issues/198)) ([2a9c00f](https://github.com/TimSchoenle/TankoVault/commit/2a9c00f3dbfb54360193e001d7abeee50abb8926))
* **api:** count a merged series once on Home and in Discover ([#295](https://github.com/TimSchoenle/TankoVault/issues/295)) ([f239ba4](https://github.com/TimSchoenle/TankoVault/commit/f239ba4a0045c7a9e3b4444d71728333a2d8f8a5))
* **api:** serve every source's chapters in one request ([#348](https://github.com/TimSchoenle/TankoVault/issues/348)) ([060c489](https://github.com/TimSchoenle/TankoVault/commit/060c489b42baa00d3057cec5c0542dc4d56a0793))
* **api:** stop publishing the domain scan run under the ScanRun schema ([#392](https://github.com/TimSchoenle/TankoVault/issues/392)) ([68d86ac](https://github.com/TimSchoenle/TankoVault/commit/68d86ac68eb04ed734a721462f2bd5247bdc830b))
* **Auth:** invalid season token invalidation ([b409dbb](https://github.com/TimSchoenle/TankoVault/commit/b409dbbf001ba7fdda1464d05e49fa4e207ece96))
* ci failures ([4aaecbb](https://github.com/TimSchoenle/TankoVault/commit/4aaecbb9ae6a346fda4da61053145c99ff5c779e))
* **ci:** attach the contract by name and poll for its referrer ([#254](https://github.com/TimSchoenle/TankoVault/issues/254)) ([d3a775e](https://github.com/TimSchoenle/TankoVault/commit/d3a775eac73f85bd11d4ebf33121078c5a4472c7))
* **ci:** make the desktop release actually ship ([#124](https://github.com/TimSchoenle/TankoVault/issues/124)) ([906a49f](https://github.com/TimSchoenle/TankoVault/commit/906a49f71d6e16d257ad2b27a4675945c6617cde))
* **ci:** name the registry in every Docker Hub image reference ([#255](https://github.com/TimSchoenle/TankoVault/issues/255)) ([9c17961](https://github.com/TimSchoenle/TankoVault/commit/9c1796167e18815051a8875a1cd9a237050cdd50))
* **ci:** retry the release's by-digest push past GHCR's throttled token ([#133](https://github.com/TimSchoenle/TankoVault/issues/133)) ([4fed264](https://github.com/TimSchoenle/TankoVault/commit/4fed264923e44c34e903ac5aea2bbc736db6f6f5))
* **ci:** retry the release's registry calls past GHCR throttling ([#128](https://github.com/TimSchoenle/TankoVault/issues/128)) ([7f27c14](https://github.com/TimSchoenle/TankoVault/commit/7f27c145c45f1d47f1251529e14e2369be0f1e28))
* **ci:** split release-please's tagging pass from its pull-request pass ([#140](https://github.com/TimSchoenle/TankoVault/issues/140)) ([785ce01](https://github.com/TimSchoenle/TankoVault/commit/785ce01d2c4df3f9d48ab42ffd8ca2757bf1d0d7))
* **ci:** sync the 1.2.1 generated artefacts and stop the release PR losing its own fixups ([#73](https://github.com/TimSchoenle/TankoVault/issues/73)) ([82322ab](https://github.com/TimSchoenle/TankoVault/commit/82322ab65538a7d9833162cc379d3737504a3dd7))
* config symlink handling and test ([085f8d7](https://github.com/TimSchoenle/TankoVault/commit/085f8d7222f14e51bf1418ae971997d148bcdcfc))
* **console:** ask for the second factor instead of reporting a permission error ([#157](https://github.com/TimSchoenle/TankoVault/issues/157)) ([bdf940e](https://github.com/TimSchoenle/TankoVault/commit/bdf940eea6833f58d137a52f60bda8d19d862ce1))
* **control-plane:** coalesce scan runs so one provider cannot clog the queue ([#168](https://github.com/TimSchoenle/TankoVault/issues/168)) ([871276b](https://github.com/TimSchoenle/TankoVault/commit/871276b79c5195f58c5d7e3c6ea2ae8fd761be5b))
* **control-plane:** invalidate taste profiles for what an incremental build re-extracts ([#220](https://github.com/TimSchoenle/TankoVault/issues/220)) ([d6184b0](https://github.com/TimSchoenle/TankoVault/commit/d6184b0ee4e1c9b1aef14d55f5913ca75d9d151f))
* correctly calculate new chapters ([72908dd](https://github.com/TimSchoenle/TankoVault/commit/72908ddb8d0fbe6bf1e71ccdd417f38f7785ee0c))
* correctly isolate config contracts on a per service level ([#351](https://github.com/TimSchoenle/TankoVault/issues/351)) ([22570cd](https://github.com/TimSchoenle/TankoVault/commit/22570cd3ece909b21b9f3f21a0e960945c7b774e))
* **db:** clear the dense indices in their own statement ([#118](https://github.com/TimSchoenle/TankoVault/issues/118)) ([6d47743](https://github.com/TimSchoenle/TankoVault/commit/6d477435a9a85193ef368e85dc6bbe668a7d3f7e))
* **db:** disentangle the survivor when an operator unmerges ([#301](https://github.com/TimSchoenle/TankoVault/issues/301)) ([a7314a9](https://github.com/TimSchoenle/TankoVault/commit/a7314a97a9e7fa8afb613658709e27adebf45d89))
* **db:** refuse blocked terms as credits, not only as tags ([#217](https://github.com/TimSchoenle/TankoVault/issues/217)) ([bcce6fe](https://github.com/TimSchoenle/TankoVault/commit/bcce6fe25e117f3088418826ed9c1b63d57eb96c))
* **db:** stop the merge journal failing on a decision that carries an undo ([#298](https://github.com/TimSchoenle/TankoVault/issues/298)) ([051c5dd](https://github.com/TimSchoenle/TankoVault/commit/051c5dd76d87d3b9f760c27b48300a27fdf25e76))
* **deps:** land pkcs8 0.11 + sec1 0.8 together and hold testcontainers at 0.27 ([#278](https://github.com/TimSchoenle/TankoVault/issues/278)) ([4c3c622](https://github.com/TimSchoenle/TankoVault/commit/4c3c622593723918202ebe3d0cc312b1235b1b5d))
* **deps:** update cargo non-major (minor) ([#26](https://github.com/TimSchoenle/TankoVault/issues/26)) ([bcaae5c](https://github.com/TimSchoenle/TankoVault/commit/bcaae5c6dae3ba75224eaf015056a296f082ce62))
* **deps:** update rust crate jsonwebtoken to v11 ([#31](https://github.com/TimSchoenle/TankoVault/issues/31)) ([0e2f22b](https://github.com/TimSchoenle/TankoVault/commit/0e2f22b8c857942d5041a29b9a10aec951248e70))
* **deps:** update rust crate progenitor-client to v0.15.0 ([#383](https://github.com/TimSchoenle/TankoVault/issues/383)) ([0046f51](https://github.com/TimSchoenle/TankoVault/commit/0046f511105640b019eff2bee626ad5e9b0d4dc5))
* **deps:** update rust crate sha2 to 0.11 ([#100](https://github.com/TimSchoenle/TankoVault/issues/100)) ([47417a4](https://github.com/TimSchoenle/TankoVault/commit/47417a400b9db7e84b0dd7b05afa0795dde56a8c))
* **deps:** update rust crate testcontainers to 0.28.0 ([#162](https://github.com/TimSchoenle/TankoVault/issues/162)) ([15641ee](https://github.com/TimSchoenle/TankoVault/commit/15641ee913b4dea4b4c1d18963347ac40786a8d0))
* **deps:** update rust crate windows-registry to 0.100 ([#352](https://github.com/TimSchoenle/TankoVault/issues/352)) ([a0a8bbc](https://github.com/TimSchoenle/TankoVault/commit/a0a8bbcdfc9507e51bfbe4ba66d02dc418acbc1f))
* **deps:** update rust crate winsafe to 0.0.29 ([#338](https://github.com/TimSchoenle/TankoVault/issues/338)) ([dd67708](https://github.com/TimSchoenle/TankoVault/commit/dd67708e0076b5cf1294c0d2c558875f624bd20a))
* display re-name not working ([20f02bb](https://github.com/TimSchoenle/TankoVault/commit/20f02bb36abe4f8871cb077e78d17939446c7270))
* dockerhub release ([9a774dc](https://github.com/TimSchoenle/TankoVault/commit/9a774dc24c556e3a0502d2640527b4db3fa83047))
* **domain:** publish the adapter token the API actually sends ([#197](https://github.com/TimSchoenle/TankoVault/issues/197)) ([f0467ff](https://github.com/TimSchoenle/TankoVault/commit/f0467ff1320b883b3f93e906717e34a112686ae3))
* **fetch:** decode every gzip member, not just the first ([#299](https://github.com/TimSchoenle/TankoVault/issues/299)) ([b3be476](https://github.com/TimSchoenle/TankoVault/commit/b3be476e8cad9b777d6a92b5ac00ea9267885dfb))
* **Frontend:** chapter tracking bar not updating ([6290c9e](https://github.com/TimSchoenle/TankoVault/commit/6290c9ebe568beb1fbb0c92173ebbd0d1a221ff0))
* **Frontend:** fix load behaviour on first load ([e841063](https://github.com/TimSchoenle/TankoVault/commit/e84106380a21f0cf923f163bbc662a574677c1ed))
* **frontend:** follow the series id, take typed input, and page every list by scrolling ([#184](https://github.com/TimSchoenle/TankoVault/issues/184)) ([f0ea9dd](https://github.com/TimSchoenle/TankoVault/commit/f0ea9ddce717d88e34ab1fb65afec2374b666aa0))
* **frontend:** hold a single desktop instance so a duplicate launch cannot sign the reader out ([#215](https://github.com/TimSchoenle/TankoVault/issues/215)) ([45d6f46](https://github.com/TimSchoenle/TankoVault/commit/45d6f469686ead47ae1969af84fc1f097aaf2c6d))
* **frontend:** hold the desktop UI back until the window is fitted ([#142](https://github.com/TimSchoenle/TankoVault/issues/142)) ([5adb4d7](https://github.com/TimSchoenle/TankoVault/commit/5adb4d7123e23ef72891eac5637eb0a9c0a8717c))
* **frontend:** key feed rows by the identity they are grouped on ([#242](https://github.com/TimSchoenle/TankoVault/issues/242)) ([039f989](https://github.com/TimSchoenle/TankoVault/commit/039f98931f97eb9fe6eb4ac198cd505b16779509))
* **Frontend:** passkey login ([722fbc1](https://github.com/TimSchoenle/TankoVault/commit/722fbc143dc854206a6d68954110e1250b2e0455))
* **frontend:** per-page titles, background fill past the fold, no AniList pill — and page the notifications inbox ([#62](https://github.com/TimSchoenle/TankoVault/issues/62)) ([ec32688](https://github.com/TimSchoenle/TankoVault/commit/ec326889d9542d99231f515b348c7d51f0123a90))
* **Frontend:** refresh access tokens ([68a9762](https://github.com/TimSchoenle/TankoVault/commit/68a9762bc2523679f91d419419ea017e73c0a6af))
* **frontend:** send every step-up-guarded call through the gate ([#222](https://github.com/TimSchoenle/TankoVault/issues/222)) ([f9bc1b9](https://github.com/TimSchoenle/TankoVault/commit/f9bc1b9d283f68d1949c251453dd9ccaf5cc4234))
* **frontend:** size result grids to the window so a page fills whole rows ([#122](https://github.com/TimSchoenle/TankoVault/issues/122)) ([79e13f9](https://github.com/TimSchoenle/TankoVault/commit/79e13f9793849a7faa56b3afcc10618f81e1d1f2))
* **frontend:** size the desktop window from the layout and the OS work area ([#145](https://github.com/TimSchoenle/TankoVault/issues/145)) ([4f6abe1](https://github.com/TimSchoenle/TankoVault/commit/4f6abe1dd3c989ff8ac54ee455c683adc4e015d8))
* **frontend:** stop a 304 pairing a stale shell with a fresh policy ([#171](https://github.com/TimSchoenle/TankoVault/issues/171)) ([894ee80](https://github.com/TimSchoenle/TankoVault/commit/894ee80842b9ca6949889309171ad1df754a4745))
* **frontend:** stop the browser jumping to the top when a screen re-addresses itself ([#153](https://github.com/TimSchoenle/TankoVault/issues/153)) ([282890e](https://github.com/TimSchoenle/TankoVault/commit/282890e214cf755131e105315f7b5ccd51ed9708))
* **frontend:** take the tray's events from the event loop, not its channels ([#221](https://github.com/TimSchoenle/TankoVault/issues/221)) ([a5ac916](https://github.com/TimSchoenle/TankoVault/commit/a5ac91604c95ded3d8d4622b0c3f8a9eab6174c1))
* **Frontend:** wasm filename ([d25ba71](https://github.com/TimSchoenle/TankoVault/commit/d25ba7145402803c86415b8c3187fbf83e2a8911))
* GHCR release ([c126e22](https://github.com/TimSchoenle/TankoVault/commit/c126e22e4ff445187e50a1a5ff3f6f9017b5253c))
* keep a merged-away series from failing the full catalogue sweep ([#266](https://github.com/TimSchoenle/TankoVault/issues/266)) ([6382ed6](https://github.com/TimSchoenle/TankoVault/commit/6382ed62b16c12b8473b2d6cf225dd274b6c019f))
* keep whole catalogues, novels and locked chapters out of the reading surfaces ([#208](https://github.com/TimSchoenle/TankoVault/issues/208)) ([f469885](https://github.com/TimSchoenle/TankoVault/commit/f4698859cb04ae5cda4c36a35125be9d6f140af6))
* **matching:** stop an alias hit attaching a source to the wrong series ([#131](https://github.com/TimSchoenle/TankoVault/issues/131)) ([6da14d5](https://github.com/TimSchoenle/TankoVault/commit/6da14d53447c6173a4f690e29c20d17f3d25bfa5))
* merge system ([15b7053](https://github.com/TimSchoenle/TankoVault/commit/15b70535ba5fd29325c353ac1eb976dc25f7f798))
* **metadata:** make the priority config govern both writers, not one ([#87](https://github.com/TimSchoenle/TankoVault/issues/87)) ([8c0d9a3](https://github.com/TimSchoenle/TankoVault/commit/8c0d9a3db0e369bf50d3ce2924c13c82d95d53c1))
* new dependencies ([0571768](https://github.com/TimSchoenle/TankoVault/commit/05717689980379e4c6a35c8d00fb06a7ae4c1188))
* **recsys:** stop a dead build holding the claim forever ([#108](https://github.com/TimSchoenle/TankoVault/issues/108)) ([31b6b62](https://github.com/TimSchoenle/TankoVault/commit/31b6b6268356f38796edf0b8abcf9990df9bffa5))
* **recsys:** stop the taste profile 500ing on a reader with a long series ([#92](https://github.com/TimSchoenle/TankoVault/issues/92)) ([bedb6a2](https://github.com/TimSchoenle/TankoVault/commit/bedb6a2d78aac5cf7f95cd30fb825a142e26c0d1))
* release please not triggering release ([6abbebf](https://github.com/TimSchoenle/TankoVault/commit/6abbebfc089294a569521ffd11ac82dc30ac11b3))
* restore a green CI on main after the 1.0.0 release ([#57](https://github.com/TimSchoenle/TankoVault/issues/57)) ([f74446e](https://github.com/TimSchoenle/TankoVault/commit/f74446e843b7b2d9ae6fb89a2024a4d5683eebaa))
* **scan:** unwedge the worker queue and repair dispatch that has drifted from the database ([#175](https://github.com/TimSchoenle/TankoVault/issues/175)) ([0dd2ddf](https://github.com/TimSchoenle/TankoVault/commit/0dd2ddf38425eebbdd261d2791fa6c01b97a2e6c))
* security flags ([#41](https://github.com/TimSchoenle/TankoVault/issues/41)) ([e0c7bfc](https://github.com/TimSchoenle/TankoVault/commit/e0c7bfc7d3b842051ddafde89a5527dfc31c6575))
* **service:** accept the private key encodings the mount actually carries ([#192](https://github.com/TimSchoenle/TankoVault/issues/192)) ([f7c25b8](https://github.com/TimSchoenle/TankoVault/commit/f7c25b819b4d8cf9bf7eeb01dc38524b607620ea))
* **service:** give the health probes a plaintext listener under mutual TLS ([#191](https://github.com/TimSchoenle/TankoVault/issues/191)) ([a5bd7a4](https://github.com/TimSchoenle/TankoVault/commit/a5bd7a470b2e1ed2ae0b252f2fff1ffe9aeaaae8))
* **service:** install a rustls crypto provider before anything builds a TLS config ([#187](https://github.com/TimSchoenle/TankoVault/issues/187)) ([5bc894c](https://github.com/TimSchoenle/TankoVault/commit/5bc894c77f12da2390e75e0dd2f1e1f10ded763b))
* **service:** stop a declared 5xx from filing a sentry issue ([#294](https://github.com/TimSchoenle/TankoVault/issues/294)) ([c0b5ba8](https://github.com/TimSchoenle/TankoVault/commit/c0b5ba8588bd1ee544a18549768115055dd0ca0d))
* **solver:** stop reading the cloudflare js-detections beacon as a challenge ([#213](https://github.com/TimSchoenle/TankoVault/issues/213)) ([9f82d23](https://github.com/TimSchoenle/TankoVault/commit/9f82d2318fa2d85065da99ef6560125aa62757a6))
* source scanners not finding all entries ([ace94eb](https://github.com/TimSchoenle/TankoVault/commit/ace94eb882cc28f671f026fb2d79aeac31093b83))
* sync operations on sup parts ([d0be8a7](https://github.com/TimSchoenle/TankoVault/commit/d0be8a72075f315005fccd0869869446433c7a36))
* **Sync:** anilist same source duplication issue ([cd800c8](https://github.com/TimSchoenle/TankoVault/commit/cd800c852c70382df6cd759c8566dbf55bf3ee1d))
* **Sync:** correctly mark whole chapters when marking parts ([b031eb1](https://github.com/TimSchoenle/TankoVault/commit/b031eb17e84c701e8c4558ced1528d7c91f7726f))
* **sync:** keep every series linked to one remote entry in step ([#329](https://github.com/TimSchoenle/TankoVault/issues/329)) ([43856e3](https://github.com/TimSchoenle/TankoVault/commit/43856e3f318151c798029e4c70ac9d2a8745f7c9))
* VACUUM the plan fixture so GIN costs stop racing autovacuum ([#60](https://github.com/TimSchoenle/TankoVault/issues/60)) ([cc3c6ae](https://github.com/TimSchoenle/TankoVault/commit/cc3c6ae1fa5f96c360df6b4d3c6549c1c935d1fd))
* weaken frontend nginx CSP to fix wasm frontend ([3d798e6](https://github.com/TimSchoenle/TankoVault/commit/3d798e69553951f113d6186bb25f90e68504f6ef))
* **Worker:** increase max page default value ([abd56bb](https://github.com/TimSchoenle/TankoVault/commit/abd56bbd422b4169a6275fe3f87f69e93fcb6493))
* **xtask:** exempt git-ignored paths from build-inputs-are-classified ([#147](https://github.com/TimSchoenle/TankoVault/issues/147)) ([4457323](https://github.com/TimSchoenle/TankoVault/commit/4457323397d76e1f7e21e8d9c87458c6debee166))
* **xtask:** key prune-chapters on the composite chapter key ([#391](https://github.com/TimSchoenle/TankoVault/issues/391)) ([053da06](https://github.com/TimSchoenle/TankoVault/commit/053da0652e80701f88db469b6bb012371e74fa4e))


### Performance Improvements

* bound query lifetime, stop Home refetch bursts, fix admin aggregates ([#390](https://github.com/TimSchoenle/TankoVault/issues/390)) ([c635dbb](https://github.com/TimSchoenle/TankoVault/commit/c635dbb38cf77f9308d9b2e09aa22321aa517343))
* **dashboard:** read only the unread tail, and stop Postgres running on defaults ([#78](https://github.com/TimSchoenle/TankoVault/issues/78)) ([cebc25d](https://github.com/TimSchoenle/TankoVault/commit/cebc25d5ad42889806e81e994e73aa2bcc1ba147))
* **db:** halve chapter storage and bound the unchecked inputs ([#240](https://github.com/TimSchoenle/TankoVault/issues/240)) ([9efade0](https://github.com/TimSchoenle/TankoVault/commit/9efade0befacfe3a0191cebedd4e94118b8bae7d))
* **db:** keep the reading surfaces index-only and resolve early access once ([#212](https://github.com/TimSchoenle/TankoVault/issues/212)) ([782fe4a](https://github.com/TimSchoenle/TankoVault/commit/782fe4a0af8889f8c76659b3ab1718d55c30a18a))
* **db:** make the watchlist load in one page's worth of work, and count one source per provider ([#125](https://github.com/TimSchoenle/TankoVault/issues/125)) ([d3011bd](https://github.com/TimSchoenle/TankoVault/commit/d3011bdad8a4e814e750b0d859074007282bbe80))
* **dedupe:** batch the sweep's writes and split its cadence ([#201](https://github.com/TimSchoenle/TankoVault/issues/201)) ([a17b94a](https://github.com/TimSchoenle/TankoVault/commit/a17b94a1cab47aa1816fcebf7b06727828dcaa9e))
* improve slow SQL peformance ([c0c05d5](https://github.com/TimSchoenle/TankoVault/commit/c0c05d5d4d802c34d662b6300bf002f799239f9f))
* take the console rollups off the request path, stop scoring trigram candidates row by row, and fix a batch-aborting chapter upsert ([#69](https://github.com/TimSchoenle/TankoVault/issues/69)) ([231d644](https://github.com/TimSchoenle/TankoVault/commit/231d6442b46d2c4ac96833700f9c2e243afa0505))


### Documentation

* add raw frontend design document ([488146a](https://github.com/TimSchoenle/TankoVault/commit/488146a67d2266fdd251c729e223391708c8ce4b))
* add simple readme ([ca02fc1](https://github.com/TimSchoenle/TankoVault/commit/ca02fc1b46a13b1e2ee3048630ee8640c1a98e0e))
* bring the README onto the estate README standard ([#277](https://github.com/TimSchoenle/TankoVault/issues/277)) ([736cd02](https://github.com/TimSchoenle/TankoVault/commit/736cd024df5ad4979efad36e77ef8e64517c1cd6))
* bring the workspace onto the doc-comment standard ([#283](https://github.com/TimSchoenle/TankoVault/issues/283)) ([aa021d1](https://github.com/TimSchoenle/TankoVault/commit/aa021d142c74138fa8885adb977bd1facdac3da1))
* **console:** plan the operator console v2 overhaul ([#102](https://github.com/TimSchoenle/TankoVault/issues/102)) ([f42aa3e](https://github.com/TimSchoenle/TankoVault/commit/f42aa3eec0974004b54d799981e1b2e3533bcb25))
* **Frontend:** add detailed implementation plan ([9d48e28](https://github.com/TimSchoenle/TankoVault/commit/9d48e28e251d4a85bf0bf41be578565c30c06a18))
* reduce AI gates ([d1835ae](https://github.com/TimSchoenle/TankoVault/commit/d1835aeb2c3dcc8dac6ab9e8eb76717d6de25c7d))
* simplify comments ([1a0ac95](https://github.com/TimSchoenle/TankoVault/commit/1a0ac956f7f88e385b0d81fa6792e7f7ae80eb68))


### Code Refactoring

* add metric endpoints to all services ([dc3e245](https://github.com/TimSchoenle/TankoVault/commit/dc3e245bbb37abb0eb995a3ab14a95ae982789f9))
* add paswword pepper ([4dd4077](https://github.com/TimSchoenle/TankoVault/commit/4dd40778b0a8de5312ff65aef63a060a95baaec6))
* add secrecy to harden security ([35d661c](https://github.com/TimSchoenle/TankoVault/commit/35d661c6e4c4e4d5c204cd6f7fdf1cb96a8a5c39))
* audit based cleanup ([#7](https://github.com/TimSchoenle/TankoVault/issues/7)) ([701a7cb](https://github.com/TimSchoenle/TankoVault/commit/701a7cb71d756684fb6c3385d6125a39d807c429))
* **config:** replace the in-tree config system with terrace-config ([#158](https://github.com/TimSchoenle/TankoVault/issues/158)) ([97905fb](https://github.com/TimSchoenle/TankoVault/commit/97905fb8269d05fe08343167ea0428eb06f70b7c))
* correctly include authors, descriptions and tags ([16c322b](https://github.com/TimSchoenle/TankoVault/commit/16c322b1e2f9f6a09d935507e9afb578588776d0))
* enable sql compiletime verification ([f972873](https://github.com/TimSchoenle/TankoVault/commit/f972873c105005bb6be35bc900ee227c75af8ba8))
* **Frontend:** add propper i18n message support ([f7a138d](https://github.com/TimSchoenle/TankoVault/commit/f7a138d189ad03a494c0568ccddda64ae1c0f260))
* **frontend:** build the csp with csp-shell ([#166](https://github.com/TimSchoenle/TankoVault/issues/166)) ([db6dc3f](https://github.com/TimSchoenle/TankoVault/commit/db6dc3f3c48e47d76f4a2cd979a99b007da54ee5))
* **Frontend:** correctly indicate chapter parts ([bb3a776](https://github.com/TimSchoenle/TankoVault/commit/bb3a776cc823385ac69b5bcd8965647ae3e8ae22))
* **frontend:** extract the design system into a skinnable component kit ([#178](https://github.com/TimSchoenle/TankoVault/issues/178)) ([5511c9c](https://github.com/TimSchoenle/TankoVault/commit/5511c9c125d35a106a52b7d5f1f39aaf1998674f))
* **Frontend:** implement most frontend changes ([affed5e](https://github.com/TimSchoenle/TankoVault/commit/affed5eccab8e5e9b1187205ad7313ec4facb8b5))
* **Frontend:** modularize components ([88da866](https://github.com/TimSchoenle/TankoVault/commit/88da8664f80438c3fcc883e2ee753ee54c30d6d8))
* **Frontend:** rework watchlist ([6081695](https://github.com/TimSchoenle/TankoVault/commit/6081695bdc108213f48c423340125e19a96d03b1))
* implement a fair priority queue ([6389680](https://github.com/TimSchoenle/TankoVault/commit/6389680f4a9935192ed41741c67cb92e8e19eeca))
* improve adapter error handeling ([1fa3048](https://github.com/TimSchoenle/TankoVault/commit/1fa3048ea175d3fb908c26063fc45876fcfeb2ab))
* improve anilist metadata sync ([4cb132f](https://github.com/TimSchoenle/TankoVault/commit/4cb132fc1713c44a1f95e3802123cb44ea33a6ce))
* improve anilist sync behaviour ([60e340b](https://github.com/TimSchoenle/TankoVault/commit/60e340bfde475e804b643a0f2f68eb4bd2401be4))
* improve anilist sync matcher ([06590c7](https://github.com/TimSchoenle/TankoVault/commit/06590c7e356ff1bb3f73fb6b150593907e56606b))
* improve continue reading section ([fcb1632](https://github.com/TimSchoenle/TankoVault/commit/fcb16326ba162e1c004734909732dcd07c01624e))
* improve merge dedupe feature ([a562d42](https://github.com/TimSchoenle/TankoVault/commit/a562d42eeed6824af90dd15979a0866153c00002))
* migrate all rust based docker builds to use scratch runtimes ([33d4649](https://github.com/TimSchoenle/TankoVault/commit/33d46492a6061ea62953b4a591dd0f6c558b0cc8))
* migrate away from nginx to minimal axum server ([01ed204](https://github.com/TimSchoenle/TankoVault/commit/01ed204ae1ed1c74b489bc9717d1938760ce6044))
* migrate to postgres 19 ([851d275](https://github.com/TimSchoenle/TankoVault/commit/851d27530480635439067fc6336916e25814e572))
* migrate to propper OpenAPI definitions and generation ([#4](https://github.com/TimSchoenle/TankoVault/issues/4)) ([081f407](https://github.com/TimSchoenle/TankoVault/commit/081f407b068f75a574d435609b3ba14138195acd))
* re-design chapter overview and console view ([9bae1b6](https://github.com/TimSchoenle/TankoVault/commit/9bae1b6bca9ec70e280d01f077c22896e63d0935))
* rework frontend ([62820c1](https://github.com/TimSchoenle/TankoVault/commit/62820c19c3ddcc2c07ea49b160907679309f3493))
* split the six largest source files into cohesive modules ([#89](https://github.com/TimSchoenle/TankoVault/issues/89)) ([53b11b2](https://github.com/TimSchoenle/TankoVault/commit/53b11b2a1d1b42073678a7cc077702f57a339196))
* standardize backend ([#6](https://github.com/TimSchoenle/TankoVault/issues/6)) ([fcbb9eb](https://github.com/TimSchoenle/TankoVault/commit/fcbb9eb145faecba718c453af1448e72d3825024))


### Tests

* add more access integration checks ([8df8a2c](https://github.com/TimSchoenle/TankoVault/commit/8df8a2cc40a23d49f44df94e06c476eef4dfea8f))
* add sql runtime cost tests ([9b66ce1](https://github.com/TimSchoenle/TankoVault/commit/9b66ce1d554e2511c1c84e7c2f3fac645ef0d953))
* **domain:** narrow the non-empty-key property to characters folding keeps ([#143](https://github.com/TimSchoenle/TankoVault/issues/143)) ([6b2e9e4](https://github.com/TimSchoenle/TankoVault/commit/6b2e9e4e5cd7430e80354226eae089faf2c93ab1))


### CI

* add docker cst rules ([a6c7638](https://github.com/TimSchoenle/TankoVault/commit/a6c76384c7960b8aee5815f9a16a6574027c4bef))
* add release logics ([8ecfe0a](https://github.com/TimSchoenle/TankoVault/commit/8ecfe0ab5b5c2a464a888350fee328bfe55dd6f4))
* **build:** warm both compile chains under one cache lineage ([#195](https://github.com/TimSchoenle/TankoVault/issues/195)) ([c50e397](https://github.com/TimSchoenle/TankoVault/commit/c50e397854f1093f44b109c20f013c1327f84cb4))
* cut the release critical path and fix keyless signing ([#82](https://github.com/TimSchoenle/TankoVault/issues/82)) ([dd79d2a](https://github.com/TimSchoenle/TankoVault/commit/dd79d2a2b7973277ceb368060cd6f67d64086c91))
* fix failing container structure tests ([30b857e](https://github.com/TimSchoenle/TankoVault/commit/30b857efdbfc2a39e37e980b983562620db2fe71))
* fix GHCR publish ([a442379](https://github.com/TimSchoenle/TankoVault/commit/a442379ec15a5647741d122c91ad4f00932ca784))
* fold every auto-fix workflow into one job and one commit ([#80](https://github.com/TimSchoenle/TankoVault/issues/80)) ([52516ec](https://github.com/TimSchoenle/TankoVault/commit/52516ec927bda41542f1f3c66470eaacbc80e374))
* improve ([35b4c75](https://github.com/TimSchoenle/TankoVault/commit/35b4c756d6cc917b803e7f40cc93f75977feec35))
* improve container caching & build times ([d988948](https://github.com/TimSchoenle/TankoVault/commit/d98894801d04571f83b543d7a18133ec6c88e5cd))
* move the layer cache to GHCR and group the Rust caches ([#59](https://github.com/TimSchoenle/TankoVault/issues/59)) ([36d6972](https://github.com/TimSchoenle/TankoVault/commit/36d6972ff1194498fc20ef0ff779af371d3dc661))
* pin SOURCE_DATE_EPOCH to a constant so the build cache hits ([#115](https://github.com/TimSchoenle/TankoVault/issues/115)) ([682585b](https://github.com/TimSchoenle/TankoVault/commit/682585b87102a8d221d3658c9ca1e4aa7ac13a54))
* propose the chart bump after a release publishes ([#54](https://github.com/TimSchoenle/TankoVault/issues/54)) ([e33bbc1](https://github.com/TimSchoenle/TankoVault/commit/e33bbc10a9f0129d9bad1e21a14b910da590166c))
* **release:** read only cache tags the release warm-up wrote ([#152](https://github.com/TimSchoenle/TankoVault/issues/152)) ([61fa968](https://github.com/TimSchoenle/TankoVault/commit/61fa968cf3d1e76c9d2a57f00f1d92756dfdc29d))
* **release:** upload sentry debug information and tag the release ([#276](https://github.com/TimSchoenle/TankoVault/issues/276)) ([bd30977](https://github.com/TimSchoenle/TankoVault/commit/bd30977912983f9f76f046081a3b14d870733ca3))
* remove dependabot ([129b04a](https://github.com/TimSchoenle/TankoVault/commit/129b04ae9d6b6dd9368ec2ac3ec13223253bf0b0))
* remove latest docker target ([7e7696d](https://github.com/TimSchoenle/TankoVault/commit/7e7696d3e69af122533923ceec018ee9de555e74))
* stop auto-fix rebuilding the world, and bound every apt-get ([#84](https://github.com/TimSchoenle/TankoVault/issues/84)) ([eb68989](https://github.com/TimSchoenle/TankoVault/commit/eb68989832dc2cf4ff81e08b8fa9dd26203e7b51))
* stop SOURCE_DATE_EPOCH invalidating every build cache key ([#110](https://github.com/TimSchoenle/TankoVault/issues/110)) ([fa369db](https://github.com/TimSchoenle/TankoVault/commit/fa369db9f656110d3d3bc3eb8e9ed25209399e49))
* strip the newline that made every cosign signature fail ([#86](https://github.com/TimSchoenle/TankoVault/issues/86)) ([bcc4a7d](https://github.com/TimSchoenle/TankoVault/commit/bcc4a7d0d9d0e2e1268a0eabf7940305a6c9b2af))


### Build System

* add license ([c1db408](https://github.com/TimSchoenle/TankoVault/commit/c1db4086f2affbf56e20540ce13ec125257135ae))
* check out generated artefacts as LF, and make rustfmt emit it ([#111](https://github.com/TimSchoenle/TankoVault/issues/111)) ([e695adb](https://github.com/TimSchoenle/TankoVault/commit/e695adbbebb2a1342c88286ab429baf5053fd3d0))
* fix missing libstdc dependency in docker builds ([e3a260f](https://github.com/TimSchoenle/TankoVault/commit/e3a260f7fd1f73ff2e044c3eb031b9a9e16bd144))
* improve docker caching ([6895b2f](https://github.com/TimSchoenle/TankoVault/commit/6895b2fe0d5e3ed13e63aef041ef6946c85c3eda))
* improve docker container release setup ([c9f0c68](https://github.com/TimSchoenle/TankoVault/commit/c9f0c68ccc08f6729cb9e73a1a68db3d7440d288))
* merge all standalone docker build ([cd385a9](https://github.com/TimSchoenle/TankoVault/commit/cd385a997a9770cddeb03642a4eb9ae273d53c6c))
* ship with third party licenses ([d5ce20b](https://github.com/TimSchoenle/TankoVault/commit/d5ce20b6db95434b76a672a4957ae7dc4cfb38de))
* update flaresolverr image to v3.5.0 ([998ec3b](https://github.com/TimSchoenle/TankoVault/commit/998ec3bb698250558f536d639a408e38eff95e27))


### Miscellaneous

* add .gitattributes ([b085111](https://github.com/TimSchoenle/TankoVault/commit/b0851111a7d3de9c4e4f438d681cbb689ee464d4))
* clean up the repository — retire finished docs, drop unused dependencies ([#202](https://github.com/TimSchoenle/TankoVault/issues/202)) ([c73b2a5](https://github.com/TimSchoenle/TankoVault/commit/c73b2a58b49b8daf782962244b80285028e9b6f3))
* cleanup ([8008e67](https://github.com/TimSchoenle/TankoVault/commit/8008e679126fc2c3794f257ffd82a5823b2b264d))
* **deps:** pin dependencies ([#18](https://github.com/TimSchoenle/TankoVault/issues/18)) ([bb6b42b](https://github.com/TimSchoenle/TankoVault/commit/bb6b42b87a449953d68955f079cf27a9a2e3da1e))
* **deps:** update actions/download-artifact action to v8 ([#40](https://github.com/TimSchoenle/TankoVault/issues/40)) ([70c0d6a](https://github.com/TimSchoenle/TankoVault/commit/70c0d6a6ff3d0e376ea1fb1a3406f6c7bee61812))
* **deps:** update actions/download-artifact action to v8 ([#56](https://github.com/TimSchoenle/TankoVault/issues/56)) ([17e3482](https://github.com/TimSchoenle/TankoVault/commit/17e3482bc07c57b3d74c373e95fda7d51a464ed9))
* **deps:** update actions/download-artifact digest to 018cc2c ([#39](https://github.com/TimSchoenle/TankoVault/issues/39)) ([6c0b2e7](https://github.com/TimSchoenle/TankoVault/commit/6c0b2e7247c4cd3f2fca4a6926fc1a5fc6627282))
* **deps:** update all non-major action updates ([c9b32ce](https://github.com/TimSchoenle/TankoVault/commit/c9b32cee9fcf2b03629cc41a7ee73edd05c4558b))
* **deps:** update all non-major action updates ([c1bdba6](https://github.com/TimSchoenle/TankoVault/commit/c1bdba654c45f9b0050c28b6f8a7e651455ec353))
* **deps:** update all non-major action updates ([#169](https://github.com/TimSchoenle/TankoVault/issues/169)) ([c1bdba6](https://github.com/TimSchoenle/TankoVault/commit/c1bdba654c45f9b0050c28b6f8a7e651455ec353))
* **deps:** update all non-major action updates ([#334](https://github.com/TimSchoenle/TankoVault/issues/334)) ([c9b32ce](https://github.com/TimSchoenle/TankoVault/commit/c9b32cee9fcf2b03629cc41a7ee73edd05c4558b))
* **deps:** update all non-major action updates (minor) ([#245](https://github.com/TimSchoenle/TankoVault/issues/245)) ([274eb0d](https://github.com/TimSchoenle/TankoVault/commit/274eb0df4d341e84565265f163686a67ced398f5))
* **deps:** update all non-major action updates (patch) ([#97](https://github.com/TimSchoenle/TankoVault/issues/97)) ([fb5cd40](https://github.com/TimSchoenle/TankoVault/commit/fb5cd402039ee7dc17a00a6b7ac899c0692d2788))
* **deps:** update anchore/sbom-action action to v0.24.1 ([#318](https://github.com/TimSchoenle/TankoVault/issues/318)) ([18ff869](https://github.com/TimSchoenle/TankoVault/commit/18ff869007160196b7d802b56d474b94d85245a1))
* **deps:** update anchore/sbom-action action to v0.24.2 ([#323](https://github.com/TimSchoenle/TankoVault/issues/323)) ([546f7ef](https://github.com/TimSchoenle/TankoVault/commit/546f7efbc1a426d67ecb2ebd749634cfc34186a1))
* **deps:** update cargo non-major (patch) ([#19](https://github.com/TimSchoenle/TankoVault/issues/19)) ([e3128c8](https://github.com/TimSchoenle/TankoVault/commit/e3128c86d2f72f75197fae9877bff76550b5ea81))
* **deps:** update cargo non-major (patch) ([#99](https://github.com/TimSchoenle/TankoVault/issues/99)) ([e5a643c](https://github.com/TimSchoenle/TankoVault/commit/e5a643c6b808fa1217eec99c1695f2e8dd0acd7b))
* **deps:** update cargo non-major to v0.3.34 ([#224](https://github.com/TimSchoenle/TankoVault/issues/224)) ([7e2715e](https://github.com/TimSchoenle/TankoVault/commit/7e2715efbffdd3b1ece07f1f4029a54d156cb752))
* **deps:** update debian docker tag to v13 ([#27](https://github.com/TimSchoenle/TankoVault/issues/27)) ([22d9e48](https://github.com/TimSchoenle/TankoVault/commit/22d9e4890a890d32e3cdfb8986bad47f96f5d0f1))
* **deps:** update debian:13-slim docker digest to 3a39a05 ([#96](https://github.com/TimSchoenle/TankoVault/issues/96)) ([9575583](https://github.com/TimSchoenle/TankoVault/commit/9575583ea5a1a3c8b15e7f5212a6fd087fe5e60a))
* **deps:** update debian:13-slim docker digest to d7e1218 ([#305](https://github.com/TimSchoenle/TankoVault/issues/305)) ([0abecf6](https://github.com/TimSchoenle/TankoVault/commit/0abecf60db54037b77871d236facf7cc5ad7dce3))
* **deps:** update dependency node to v24 ([#28](https://github.com/TimSchoenle/TankoVault/issues/28)) ([00aecba](https://github.com/TimSchoenle/TankoVault/commit/00aecbabdfae7cb19a9afa7e94a4155c3f92e162))
* **deps:** update dependency oras-project/oras to v1.3.4 ([#319](https://github.com/TimSchoenle/TankoVault/issues/319)) ([f027bb6](https://github.com/TimSchoenle/TankoVault/commit/f027bb64850913e857239bccd534f230af292eaf))
* **deps:** update docker/dockerfile:1 docker digest to ecfaec9 ([#229](https://github.com/TimSchoenle/TankoVault/issues/229)) ([ad117fb](https://github.com/TimSchoenle/TankoVault/commit/ad117fb619486877bc6b847859fb12a34e869480))
* **deps:** update docker/setup-buildx-action action to v4.3.0 ([#272](https://github.com/TimSchoenle/TankoVault/issues/272)) ([0ce073b](https://github.com/TimSchoenle/TankoVault/commit/0ce073b097bc7ab2a93c8bb53576b2c5c0d8f205))
* **deps:** update grafana/grafana docker tag to v11.6.16 ([#21](https://github.com/TimSchoenle/TankoVault/issues/21)) ([a48b4c0](https://github.com/TimSchoenle/TankoVault/commit/a48b4c019a04045be9fd4f31f4968046a69bb499))
* **deps:** update grafana/grafana docker tag to v13 ([#29](https://github.com/TimSchoenle/TankoVault/issues/29)) ([f1d963e](https://github.com/TimSchoenle/TankoVault/commit/f1d963ef8d3ae201c60f50bc2e0950ce7e796b7e))
* **deps:** update nats:2-alpine docker digest to ad7a43e ([#316](https://github.com/TimSchoenle/TankoVault/issues/316)) ([d78ee38](https://github.com/TimSchoenle/TankoVault/commit/d78ee3827d07314762b26b33055a684187499553))
* **deps:** update nats:2-alpine docker digest to d4ac358 ([#231](https://github.com/TimSchoenle/TankoVault/issues/231)) ([e1ba363](https://github.com/TimSchoenle/TankoVault/commit/e1ba363f2b5ab661517b78b07a24a90716948507))
* **deps:** update natsio/prometheus-nats-exporter docker tag to v0.20.1 ([#23](https://github.com/TimSchoenle/TankoVault/issues/23)) ([e6fe21b](https://github.com/TimSchoenle/TankoVault/commit/e6fe21b6f9acb734a52a5a967b66afdbac69bc60))
* **deps:** update oasdiff/oasdiff-action action to v0.1.13 ([#247](https://github.com/TimSchoenle/TankoVault/issues/247)) ([ed2021f](https://github.com/TimSchoenle/TankoVault/commit/ed2021f641315bf32135ef65f74206c567c218ba))
* **deps:** update oasdiff/oasdiff-action action to v0.1.15 ([#364](https://github.com/TimSchoenle/TankoVault/issues/364)) ([790118d](https://github.com/TimSchoenle/TankoVault/commit/790118d512545af2b40a3111095cb0e1b083f0ad))
* **deps:** update postgres docker tag to v18 ([#37](https://github.com/TimSchoenle/TankoVault/issues/37)) ([f22cba0](https://github.com/TimSchoenle/TankoVault/commit/f22cba01285a20ad28d97ff801ef15e48fb53752))
* **deps:** update prom/blackbox-exporter docker tag to v0.28.0 ([#24](https://github.com/TimSchoenle/TankoVault/issues/24)) ([63544c3](https://github.com/TimSchoenle/TankoVault/commit/63544c3ea540e2850a09bb735a39e6f11bcff0e1))
* **deps:** update prom/prometheus docker tag to v3.13.1 ([#25](https://github.com/TimSchoenle/TankoVault/issues/25)) ([69aaa5a](https://github.com/TimSchoenle/TankoVault/commit/69aaa5af4fa06f69581b768c16b69432cf551a9e))
* **deps:** update prom/prometheus docker tag to v3.13.2 ([#35](https://github.com/TimSchoenle/TankoVault/issues/35)) ([f547d13](https://github.com/TimSchoenle/TankoVault/commit/f547d130cf623286ab31c3a6ca29ed8c55d4b220))
* **deps:** update prom/prometheus docker tag to v3.5.5 ([#22](https://github.com/TimSchoenle/TankoVault/issues/22)) ([9f074a9](https://github.com/TimSchoenle/TankoVault/commit/9f074a9ad24f23aea90ee2d55782e39817265f61))
* **deps:** update redis docker tag to v8 ([#34](https://github.com/TimSchoenle/TankoVault/issues/34)) ([ed20e85](https://github.com/TimSchoenle/TankoVault/commit/ed20e855839778ad559b8815f69e993e958c517d))
* **deps:** update redis:8-alpine docker digest to 978f0e0 ([#77](https://github.com/TimSchoenle/TankoVault/issues/77)) ([432e966](https://github.com/TimSchoenle/TankoVault/commit/432e96633c913a62bc76dc48e316c0296436bcca))
* **deps:** update redis:8-alpine docker digest to becdda6 ([#279](https://github.com/TimSchoenle/TankoVault/issues/279)) ([bd2a814](https://github.com/TimSchoenle/TankoVault/commit/bd2a8140ea5135bbc9199399730c954828155441))
* **deps:** update rust crate data-encoding to v2.11.1 ([#141](https://github.com/TimSchoenle/TankoVault/issues/141)) ([2049224](https://github.com/TimSchoenle/TankoVault/commit/2049224420294085a5473afd2528afb03f4a2a94))
* **deps:** update rust crate dioxus to v0.7.10 ([#36](https://github.com/TimSchoenle/TankoVault/issues/36)) ([7b3cca0](https://github.com/TimSchoenle/TankoVault/commit/7b3cca07c7e33f1bcece1cba3e825cb1e838d328))
* **deps:** update rust crate keyring to v4.2.0 ([#327](https://github.com/TimSchoenle/TankoVault/issues/327)) ([39868e6](https://github.com/TimSchoenle/TankoVault/commit/39868e64d25778d42cd2d5087a0739ca7a8a3b26))
* **deps:** update rust crate open to v5.4.3 ([#345](https://github.com/TimSchoenle/TankoVault/issues/345)) ([e759b73](https://github.com/TimSchoenle/TankoVault/commit/e759b737a2451671fbf8d5196122548523eba2e5))
* **deps:** update rust crate open to v5.4.4 ([#380](https://github.com/TimSchoenle/TankoVault/issues/380)) ([13417cd](https://github.com/TimSchoenle/TankoVault/commit/13417cdda3aa8ce897657bdfc246240ea181b77d))
* **deps:** update rust crate reqwest to v0.13.5 ([#376](https://github.com/TimSchoenle/TankoVault/issues/376)) ([568ca1d](https://github.com/TimSchoenle/TankoVault/commit/568ca1dc7ab5ac5e88d11cebba195ba32205e02e))
* **deps:** update rust crate rustls to v0.23.44 ([#371](https://github.com/TimSchoenle/TankoVault/issues/371)) ([fd40e7d](https://github.com/TimSchoenle/TankoVault/commit/fd40e7d524fa441ce2e1a77586c7811343658c4b))
* **deps:** update rust crate sentry to v0.49.2 ([#307](https://github.com/TimSchoenle/TankoVault/issues/307)) ([86319d6](https://github.com/TimSchoenle/TankoVault/commit/86319d644a32215ae714ca5e9ce78f9641913b1c))
* **deps:** update rust crate syn to v3 ([#30](https://github.com/TimSchoenle/TankoVault/issues/30)) ([4d84e74](https://github.com/TimSchoenle/TankoVault/commit/4d84e7462f0bb0a6da6bdbdd1449185a59f59e14))
* **deps:** update rust crate syn to v3.0.3 ([#33](https://github.com/TimSchoenle/TankoVault/issues/33)) ([6ba513c](https://github.com/TimSchoenle/TankoVault/commit/6ba513c090799963457eda7a38c623d2d1602d94))
* **deps:** update rust crate syn to v3.0.5 ([#362](https://github.com/TimSchoenle/TankoVault/issues/362)) ([af63726](https://github.com/TimSchoenle/TankoVault/commit/af63726313587635920e84a1606948dd2113915b))
* **deps:** update rust crate terrace-config to v0.12.0 ([#382](https://github.com/TimSchoenle/TankoVault/issues/382)) ([8875e4c](https://github.com/TimSchoenle/TankoVault/commit/8875e4ca15b7bdee71ee4ee47ddaaf2456bcfcd7))
* **deps:** update rust crate terrace-config to v0.9.1 ([#309](https://github.com/TimSchoenle/TankoVault/issues/309)) ([0040ea3](https://github.com/TimSchoenle/TankoVault/commit/0040ea3fbfeedf5dc0ddd1d9448d367f3e78dc43))
* **deps:** update rust crate tokio-rustls to v0.26.5 ([#355](https://github.com/TimSchoenle/TankoVault/issues/355)) ([f1c4237](https://github.com/TimSchoenle/TankoVault/commit/f1c423751af1915f2aa1f6512163b1cdc00f280c))
* **deps:** update rust crate tower-http to v0.7.1 ([#336](https://github.com/TimSchoenle/TankoVault/issues/336)) ([37f5675](https://github.com/TimSchoenle/TankoVault/commit/37f567565f10f24be771a337f9ee14a613e3ce06))
* **deps:** update rust crate uuid to v1.26.0 ([#310](https://github.com/TimSchoenle/TankoVault/issues/310)) ([a657615](https://github.com/TimSchoenle/TankoVault/commit/a657615918b90a659b60da78291350c087dfcdf5))
* **deps:** update rust crate uuid to v1.26.1 ([#379](https://github.com/TimSchoenle/TankoVault/issues/379)) ([3d68e48](https://github.com/TimSchoenle/TankoVault/commit/3d68e48f1b00134072864f81838bce01e535a268))
* **deps:** update rust crate wreq to v6.0.0-rc.31 ([#268](https://github.com/TimSchoenle/TankoVault/issues/268)) ([7044bf1](https://github.com/TimSchoenle/TankoVault/commit/7044bf12c65dcbc38e2928e0586c98bcca77e1af))
* **deps:** update rust crate x509-parser to 0.18 ([#252](https://github.com/TimSchoenle/TankoVault/issues/252)) ([ca89bd7](https://github.com/TimSchoenle/TankoVault/commit/ca89bd7b1a22e31ca7393360a1674eba0861fff8))
* **deps:** update taiki-e/install-action action to v2.85.10 ([#181](https://github.com/TimSchoenle/TankoVault/issues/181)) ([489abde](https://github.com/TimSchoenle/TankoVault/commit/489abde134be80248059051e8a85c90c2ef70f6d))
* **deps:** update taiki-e/install-action action to v2.85.11 ([#209](https://github.com/TimSchoenle/TankoVault/issues/209)) ([44d6627](https://github.com/TimSchoenle/TankoVault/commit/44d6627c87aab0969929f7f324b87c7957dd8794))
* **deps:** update taiki-e/install-action action to v2.85.12 ([#230](https://github.com/TimSchoenle/TankoVault/issues/230)) ([9f9ea99](https://github.com/TimSchoenle/TankoVault/commit/9f9ea99f039c984f27f276ab60160b1fdd7e1b5a))
* **deps:** update taiki-e/install-action action to v2.85.13 ([#233](https://github.com/TimSchoenle/TankoVault/issues/233)) ([dc387cc](https://github.com/TimSchoenle/TankoVault/commit/dc387cc26ef43219209f3c82a86d7626a697b446))
* **deps:** update taiki-e/install-action action to v2.85.6 ([#71](https://github.com/TimSchoenle/TankoVault/issues/71)) ([e86c2f0](https://github.com/TimSchoenle/TankoVault/commit/e86c2f05e4183484b0b9c23665616180d388214d))
* **deps:** update taiki-e/install-action action to v2.85.7 ([#79](https://github.com/TimSchoenle/TankoVault/issues/79)) ([5edef72](https://github.com/TimSchoenle/TankoVault/commit/5edef72b0a18238519cc134e04a4c8b48d70a3ca))
* **deps:** update taiki-e/install-action action to v2.86.2 ([#261](https://github.com/TimSchoenle/TankoVault/issues/261)) ([4979a58](https://github.com/TimSchoenle/TankoVault/commit/4979a58f81784d31f326b0e8cbe02075450dad8a))
* **deps:** update taiki-e/install-action action to v2.86.4 ([#274](https://github.com/TimSchoenle/TankoVault/issues/274)) ([1b28ed9](https://github.com/TimSchoenle/TankoVault/commit/1b28ed9ac03a01610efa9070f8c2893c8c41a673))
* **deps:** update taiki-e/install-action action to v2.86.5 ([#286](https://github.com/TimSchoenle/TankoVault/issues/286)) ([7571982](https://github.com/TimSchoenle/TankoVault/commit/75719823ed5589ebc26752368422bb9546e1c70e))
* **deps:** update taiki-e/install-action action to v2.86.6 ([#288](https://github.com/TimSchoenle/TankoVault/issues/288)) ([3bb7890](https://github.com/TimSchoenle/TankoVault/commit/3bb7890c952e57e2da44071ae8dfb92959ddf0aa))
* **deps:** update taiki-e/install-action action to v2.86.7 ([#303](https://github.com/TimSchoenle/TankoVault/issues/303)) ([2369ddd](https://github.com/TimSchoenle/TankoVault/commit/2369dddce7d53bf04bf54fa42615c39a1e313aa9))
* **deps:** update taiki-e/install-action action to v2.86.8 ([#308](https://github.com/TimSchoenle/TankoVault/issues/308)) ([cff20a1](https://github.com/TimSchoenle/TankoVault/commit/cff20a10b24ccbbf28cbd15a3e6412c0d4b943fb))
* **deps:** update taiki-e/install-action action to v2.87.0 ([#315](https://github.com/TimSchoenle/TankoVault/issues/315)) ([f7edd65](https://github.com/TimSchoenle/TankoVault/commit/f7edd65c880707af51f3813466dde7b9825b89c3))
* **deps:** update taiki-e/install-action action to v2.87.1 ([#324](https://github.com/TimSchoenle/TankoVault/issues/324)) ([b83e70b](https://github.com/TimSchoenle/TankoVault/commit/b83e70b086c4664bdc1615e7e27912dd41e61d19))
* **deps:** update taiki-e/install-action action to v2.87.10 ([#384](https://github.com/TimSchoenle/TankoVault/issues/384)) ([e63e848](https://github.com/TimSchoenle/TankoVault/commit/e63e848051a06081f28156181d93a725c17c8bc5))
* **deps:** update taiki-e/install-action action to v2.87.11 ([#393](https://github.com/TimSchoenle/TankoVault/issues/393)) ([192896d](https://github.com/TimSchoenle/TankoVault/commit/192896dab70aadeca06ef8908a3978c6d49ff685))
* **deps:** update taiki-e/install-action action to v2.87.2 ([#331](https://github.com/TimSchoenle/TankoVault/issues/331)) ([d71aca3](https://github.com/TimSchoenle/TankoVault/commit/d71aca3fa20beb8393c44c3f7e0662f8d40057ed))
* **deps:** update taiki-e/install-action action to v2.87.3 ([#340](https://github.com/TimSchoenle/TankoVault/issues/340)) ([bef3432](https://github.com/TimSchoenle/TankoVault/commit/bef3432d765f2481d63378dc54f2cf67fff32aae))
* **deps:** update taiki-e/install-action action to v2.87.4 ([#341](https://github.com/TimSchoenle/TankoVault/issues/341)) ([afd2022](https://github.com/TimSchoenle/TankoVault/commit/afd202294c264019af2f1fcee228b438e74d3407))
* **deps:** update taiki-e/install-action action to v2.87.5 ([#363](https://github.com/TimSchoenle/TankoVault/issues/363)) ([1c73b33](https://github.com/TimSchoenle/TankoVault/commit/1c73b33d68721d2843894c8f7fcff37235d2af51))
* **deps:** update taiki-e/install-action action to v2.87.6 ([#365](https://github.com/TimSchoenle/TankoVault/issues/365)) ([b72a54e](https://github.com/TimSchoenle/TankoVault/commit/b72a54ecac8cd5677f1aae64a555029c469180c4))
* **deps:** update taiki-e/install-action action to v2.87.7 ([#366](https://github.com/TimSchoenle/TankoVault/issues/366)) ([3b0b003](https://github.com/TimSchoenle/TankoVault/commit/3b0b0034c37ddf47cf3850d634d826604383ef9c))
* **deps:** update taiki-e/install-action action to v2.87.8 ([#372](https://github.com/TimSchoenle/TankoVault/issues/372)) ([fa9d57a](https://github.com/TimSchoenle/TankoVault/commit/fa9d57ad91aaac85d1b22b36a8fac119fe856a06))
* **deps:** update taiki-e/install-action action to v2.87.9 ([#378](https://github.com/TimSchoenle/TankoVault/issues/378)) ([0b4215b](https://github.com/TimSchoenle/TankoVault/commit/0b4215b17700cb6b0ed1347c7dcd500b1c7eddff))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.17 ([#48](https://github.com/TimSchoenle/TankoVault/issues/48)) ([610b2c6](https://github.com/TimSchoenle/TankoVault/commit/610b2c694d8fb7635ced01cad69898bffee72559))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.18 ([#119](https://github.com/TimSchoenle/TankoVault/issues/119)) ([bcbbf8c](https://github.com/TimSchoenle/TankoVault/commit/bcbbf8c7febb38dd80b04e3ae59d220f673d8dd1))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.19 ([#203](https://github.com/TimSchoenle/TankoVault/issues/203)) ([f00f5c0](https://github.com/TimSchoenle/TankoVault/commit/f00f5c079ee57f5620795cbf1b602b6474e40d24))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.20 ([#226](https://github.com/TimSchoenle/TankoVault/issues/226)) ([ec8e271](https://github.com/TimSchoenle/TankoVault/commit/ec8e271e8b2b64a6af4eb425187b112f5adb6c6f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.21 ([#263](https://github.com/TimSchoenle/TankoVault/issues/263)) ([40f7f95](https://github.com/TimSchoenle/TankoVault/commit/40f7f9577f857dbae7f534c3505682fbbe8c521f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.22 ([#342](https://github.com/TimSchoenle/TankoVault/issues/342)) ([a244c1d](https://github.com/TimSchoenle/TankoVault/commit/a244c1df6397434325cbacb7b7c9b9810a4fc55b))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.23 ([#356](https://github.com/TimSchoenle/TankoVault/issues/356)) ([b437348](https://github.com/TimSchoenle/TankoVault/commit/b43734874bdd190111d328fb92ae0546da2bae66))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.28 ([#53](https://github.com/TimSchoenle/TankoVault/issues/53)) ([a4d2b8b](https://github.com/TimSchoenle/TankoVault/commit/a4d2b8b0c2739d7c238e8a881f9f68f2285b1b7f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.29 ([#104](https://github.com/TimSchoenle/TankoVault/issues/104)) ([8ee2b70](https://github.com/TimSchoenle/TankoVault/commit/8ee2b7032605c4e0a4a5a7126be98387e508d6e9))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.30 ([#204](https://github.com/TimSchoenle/TankoVault/issues/204)) ([6a894fc](https://github.com/TimSchoenle/TankoVault/commit/6a894fc1ac87b84d3d06b91904dd86db37a42b44))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.31 ([#228](https://github.com/TimSchoenle/TankoVault/issues/228)) ([1eb5c9a](https://github.com/TimSchoenle/TankoVault/commit/1eb5c9a1b121f13e89fc85dc3a5008c61201f1e4))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.32 ([#264](https://github.com/TimSchoenle/TankoVault/issues/264)) ([92bbad0](https://github.com/TimSchoenle/TankoVault/commit/92bbad0e306aec1985dae680868ed5bd13318d01))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.33 ([#317](https://github.com/TimSchoenle/TankoVault/issues/317)) ([b5635c0](https://github.com/TimSchoenle/TankoVault/commit/b5635c039975e610c62f7a2f217ecc8002270758))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.34 ([#343](https://github.com/TimSchoenle/TankoVault/issues/343)) ([7487470](https://github.com/TimSchoenle/TankoVault/commit/748747020233a95331ec896283c34a5d41ad92d8))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.35 ([#357](https://github.com/TimSchoenle/TankoVault/issues/357)) ([154d3eb](https://github.com/TimSchoenle/TankoVault/commit/154d3eb86ac5a8693edfd929f923f2722b63b810))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.36 ([#385](https://github.com/TimSchoenle/TankoVault/issues/385)) ([3e15169](https://github.com/TimSchoenle/TankoVault/commit/3e15169f40dc323903b9adbdd71fc4eb96f555e3))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.0 ([#64](https://github.com/TimSchoenle/TankoVault/issues/64)) ([dbacb87](https://github.com/TimSchoenle/TankoVault/commit/dbacb87069021fb5f97b324007a8cfbe6a00bca6))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.1 ([#218](https://github.com/TimSchoenle/TankoVault/issues/218)) ([c033a86](https://github.com/TimSchoenle/TankoVault/commit/c033a868af42e5bd18664f5bfe9e29eab79228a2))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.2 ([#248](https://github.com/TimSchoenle/TankoVault/issues/248)) ([a026060](https://github.com/TimSchoenle/TankoVault/commit/a026060067b3c05d99610ad9de6121d262f87426))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.3 ([#287](https://github.com/TimSchoenle/TankoVault/issues/287)) ([1a0555b](https://github.com/TimSchoenle/TankoVault/commit/1a0555be68d24c94824f3f9e6e56a11c3396dea7))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.4.0 ([#320](https://github.com/TimSchoenle/TankoVault/issues/320)) ([b2ee1c8](https://github.com/TimSchoenle/TankoVault/commit/b2ee1c80bc7dc1424f42fd9733e4d0753197b222))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.4.1 ([#344](https://github.com/TimSchoenle/TankoVault/issues/344)) ([2093e86](https://github.com/TimSchoenle/TankoVault/commit/2093e864d422e3911d656ac820125089d715f028))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.0 ([#360](https://github.com/TimSchoenle/TankoVault/issues/360)) ([e372c9a](https://github.com/TimSchoenle/TankoVault/commit/e372c9a991944eab14a3ddcf920257128ca3bf82))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.1 ([#367](https://github.com/TimSchoenle/TankoVault/issues/367)) ([3fa510b](https://github.com/TimSchoenle/TankoVault/commit/3fa510b8d1ea93523b6e1404cd50bd5b69839168))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.1.2 ([#314](https://github.com/TimSchoenle/TankoVault/issues/314)) ([949b608](https://github.com/TimSchoenle/TankoVault/commit/949b608733f56fc39f9f9649ef0d3b02800a9dbf))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.1.3 ([#346](https://github.com/TimSchoenle/TankoVault/issues/346)) ([b86cc5d](https://github.com/TimSchoenle/TankoVault/commit/b86cc5dbf0ed59de0b4bea99ebfe93eb38d02151))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.0 ([#361](https://github.com/TimSchoenle/TankoVault/issues/361)) ([775c597](https://github.com/TimSchoenle/TankoVault/commit/775c597b8e5fff3398117376164e10353e578676))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.1 ([#368](https://github.com/TimSchoenle/TankoVault/issues/368)) ([b88c699](https://github.com/TimSchoenle/TankoVault/commit/b88c699734870ecf004cd27ae24c6992f047b230))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.4 ([#312](https://github.com/TimSchoenle/TankoVault/issues/312)) ([9b135f6](https://github.com/TimSchoenle/TankoVault/commit/9b135f62e26da44c118e4fb222a4702b92369a1c))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.5 ([#325](https://github.com/TimSchoenle/TankoVault/issues/325)) ([3da5ea4](https://github.com/TimSchoenle/TankoVault/commit/3da5ea4cea7d2089e58f9df19f1bfbd647628db7))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.6 ([#358](https://github.com/TimSchoenle/TankoVault/issues/358)) ([869d5d0](https://github.com/TimSchoenle/TankoVault/commit/869d5d070e030a39563741a11f2d9aa447a00704))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.7 ([#369](https://github.com/TimSchoenle/TankoVault/issues/369)) ([806589f](https://github.com/TimSchoenle/TankoVault/commit/806589f07b251cef9301e6c7b93d5433ac0d2c88))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.8 ([#373](https://github.com/TimSchoenle/TankoVault/issues/373)) ([ce6d280](https://github.com/TimSchoenle/TankoVault/commit/ce6d280d7ecb28a2f5ec7c9f028b272fa16fada7))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.9 ([#387](https://github.com/TimSchoenle/TankoVault/issues/387)) ([9029b1d](https://github.com/TimSchoenle/TankoVault/commit/9029b1d881f63e96893ab2f558e4f120c33f1668))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.1 ([#105](https://github.com/TimSchoenle/TankoVault/issues/105)) ([107d4e0](https://github.com/TimSchoenle/TankoVault/commit/107d4e01ac36001b78755ac69761042320a7e6a0))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.10 ([#388](https://github.com/TimSchoenle/TankoVault/issues/388)) ([9bbcdd4](https://github.com/TimSchoenle/TankoVault/commit/9bbcdd4a16234cd3e508b3c97f98f0c441c9c279))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.2 ([#227](https://github.com/TimSchoenle/TankoVault/issues/227)) ([4816f65](https://github.com/TimSchoenle/TankoVault/commit/4816f651fa52b394511a1e17c8aadd7db0f4d2f3))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.3 ([#236](https://github.com/TimSchoenle/TankoVault/issues/236)) ([dd8a3f3](https://github.com/TimSchoenle/TankoVault/commit/dd8a3f39dccb42144dbf55908e8e6295535fde2c))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.4 ([#311](https://github.com/TimSchoenle/TankoVault/issues/311)) ([77028c5](https://github.com/TimSchoenle/TankoVault/commit/77028c507f842750b44a3ab077fb843666ddfea6))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.5 ([#326](https://github.com/TimSchoenle/TankoVault/issues/326)) ([6962e33](https://github.com/TimSchoenle/TankoVault/commit/6962e336a93bc4809e96fd86c55b060a2c07557c))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.6 ([#347](https://github.com/TimSchoenle/TankoVault/issues/347)) ([560a5cc](https://github.com/TimSchoenle/TankoVault/commit/560a5cc6777893dd859839a8924520f82f42715d))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.7 ([#359](https://github.com/TimSchoenle/TankoVault/issues/359)) ([0b1e673](https://github.com/TimSchoenle/TankoVault/commit/0b1e6734c8218eed59b62aea10fd96bdfe255870))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.8 ([#370](https://github.com/TimSchoenle/TankoVault/issues/370)) ([fae292e](https://github.com/TimSchoenle/TankoVault/commit/fae292e69cabf02e24a500377d011c51a21f69b1))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.9 ([#374](https://github.com/TimSchoenle/TankoVault/issues/374)) ([4b75855](https://github.com/TimSchoenle/TankoVault/commit/4b75855dfdb36b98233c4dab208e229513ed2db5))
* **deps:** update timschoenle/actions/actions/rust/auto-format to vactions-rust-auto-format-v1.1.9 ([#63](https://github.com/TimSchoenle/TankoVault/issues/63)) ([c20efd0](https://github.com/TimSchoenle/TankoVault/commit/c20efd0e1101a684d283058201f95a892fbeccf6))
* **deps:** update zizmorcore/zizmor-action action to v0.6.2 ([#75](https://github.com/TimSchoenle/TankoVault/issues/75)) ([e3b2b77](https://github.com/TimSchoenle/TankoVault/commit/e3b2b77e5d3fa100ba6fdb0bbdb9b06bb8e264da))
* **deps:** update zizmorcore/zizmor-action action to v0.6.4 ([#377](https://github.com/TimSchoenle/TankoVault/issues/377)) ([9b19704](https://github.com/TimSchoenle/TankoVault/commit/9b197046aebe30b39ba37ef10591d0c8068b6c08))
* lockfile update ([8f6efc6](https://github.com/TimSchoenle/TankoVault/commit/8f6efc62fe8dae73f5ca57f7c2d4ea5ec658c4d0))
* release main ([#103](https://github.com/TimSchoenle/TankoVault/issues/103)) ([bb4518b](https://github.com/TimSchoenle/TankoVault/commit/bb4518bb60db18c2a11764a81a5f72ea8a7a0ada))
* release main ([#107](https://github.com/TimSchoenle/TankoVault/issues/107)) ([7721695](https://github.com/TimSchoenle/TankoVault/commit/772169547d2d2144004fe4789412e4dedb20c03b))
* release main ([#109](https://github.com/TimSchoenle/TankoVault/issues/109)) ([35b9634](https://github.com/TimSchoenle/TankoVault/commit/35b9634c1fd236bfff03e2da032175962049b9ff))
* release main ([#112](https://github.com/TimSchoenle/TankoVault/issues/112)) ([db34ad8](https://github.com/TimSchoenle/TankoVault/commit/db34ad8d43be3202103f26ab5f5c3ea8a3106194))
* release main ([#116](https://github.com/TimSchoenle/TankoVault/issues/116)) ([c2af744](https://github.com/TimSchoenle/TankoVault/commit/c2af744c923d467620713ef509c7179fd78a30df))
* release main ([#126](https://github.com/TimSchoenle/TankoVault/issues/126)) ([8547cc8](https://github.com/TimSchoenle/TankoVault/commit/8547cc86b99c9468e1303cbbd022d60e48ad1fdb))
* release main ([#130](https://github.com/TimSchoenle/TankoVault/issues/130)) ([61bc55b](https://github.com/TimSchoenle/TankoVault/commit/61bc55b8887985ac53e156ec111d11b2ea35a477))
* release main ([#134](https://github.com/TimSchoenle/TankoVault/issues/134)) ([5412a17](https://github.com/TimSchoenle/TankoVault/commit/5412a175b0f3632a5fe21d4f07f1d6044f0fcc40))
* release main ([#138](https://github.com/TimSchoenle/TankoVault/issues/138)) ([d2bce60](https://github.com/TimSchoenle/TankoVault/commit/d2bce6089602bc610152f5648ec82f4a3533644b))
* release main ([#144](https://github.com/TimSchoenle/TankoVault/issues/144)) ([ac2d49e](https://github.com/TimSchoenle/TankoVault/commit/ac2d49ee5de9cbb47b20e3d5b78c61e3d974f35e))
* release main ([#151](https://github.com/TimSchoenle/TankoVault/issues/151)) ([1130f40](https://github.com/TimSchoenle/TankoVault/commit/1130f40b5361c0256244e1e7e2d7f49430ff3ec0))
* release main ([#156](https://github.com/TimSchoenle/TankoVault/issues/156)) ([1de5a11](https://github.com/TimSchoenle/TankoVault/commit/1de5a11c09e3368764096535ff8540f8c5fde799))
* release main ([#160](https://github.com/TimSchoenle/TankoVault/issues/160)) ([ddea89f](https://github.com/TimSchoenle/TankoVault/commit/ddea89fcd929448ac243cb64aa2925fe4c065de7))
* release main ([#163](https://github.com/TimSchoenle/TankoVault/issues/163)) ([ed9d8ae](https://github.com/TimSchoenle/TankoVault/commit/ed9d8aeeb6bfade0d0fbab356000333bf098a5aa))
* release main ([#167](https://github.com/TimSchoenle/TankoVault/issues/167)) ([203d4c1](https://github.com/TimSchoenle/TankoVault/commit/203d4c17844df15e42221b622921a7b2042f14bf))
* release main ([#170](https://github.com/TimSchoenle/TankoVault/issues/170)) ([d47df0e](https://github.com/TimSchoenle/TankoVault/commit/d47df0edd6d59b79f2bf087369f7c88b84d2680f))
* release main ([#174](https://github.com/TimSchoenle/TankoVault/issues/174)) ([3c1b09b](https://github.com/TimSchoenle/TankoVault/commit/3c1b09b6d652c344103cdf6e5a0b034d1f3dfea5))
* release main ([#177](https://github.com/TimSchoenle/TankoVault/issues/177)) ([5ad3b32](https://github.com/TimSchoenle/TankoVault/commit/5ad3b323cf4de3c453695dcecc5e5a098aea8a14))
* release main ([#179](https://github.com/TimSchoenle/TankoVault/issues/179)) ([ccd784b](https://github.com/TimSchoenle/TankoVault/commit/ccd784b6fb6701b37b6208d5887f9fe123ee8cf6))
* release main ([#182](https://github.com/TimSchoenle/TankoVault/issues/182)) ([924e2ce](https://github.com/TimSchoenle/TankoVault/commit/924e2ce5eab9818a6c03af5e12cd53c4fd3b5e84))
* release main ([#185](https://github.com/TimSchoenle/TankoVault/issues/185)) ([8d666b8](https://github.com/TimSchoenle/TankoVault/commit/8d666b8282df333e8b738303061f25e2161338fb))
* release main ([#189](https://github.com/TimSchoenle/TankoVault/issues/189)) ([fc55345](https://github.com/TimSchoenle/TankoVault/commit/fc553457a67827dba5df2614ceb0682426dfcef0))
* release main ([#193](https://github.com/TimSchoenle/TankoVault/issues/193)) ([3d1bb89](https://github.com/TimSchoenle/TankoVault/commit/3d1bb8954629a55cd4652e45efb8531a06d12ef4))
* release main ([#196](https://github.com/TimSchoenle/TankoVault/issues/196)) ([2c1b770](https://github.com/TimSchoenle/TankoVault/commit/2c1b7703160173362bfbaec8554eb129258de9f9))
* release main ([#200](https://github.com/TimSchoenle/TankoVault/issues/200)) ([7eca067](https://github.com/TimSchoenle/TankoVault/commit/7eca0673e28a20a9650485afa2721c20b405fe52))
* release main ([#205](https://github.com/TimSchoenle/TankoVault/issues/205)) ([00820f8](https://github.com/TimSchoenle/TankoVault/commit/00820f84fe8999e3a96523fb0073cca2d2ae0b59))
* release main ([#210](https://github.com/TimSchoenle/TankoVault/issues/210)) ([b30e649](https://github.com/TimSchoenle/TankoVault/commit/b30e64910cc425800e16a5bfaa49aaa5864d8a94))
* release main ([#211](https://github.com/TimSchoenle/TankoVault/issues/211)) ([3b1f507](https://github.com/TimSchoenle/TankoVault/commit/3b1f5074b4a03fd683e3de4559d29a23e625eb4a))
* release main ([#214](https://github.com/TimSchoenle/TankoVault/issues/214)) ([9e7f987](https://github.com/TimSchoenle/TankoVault/commit/9e7f9875d58514e495dffc800618070a3f98d35b))
* release main ([#216](https://github.com/TimSchoenle/TankoVault/issues/216)) ([2784d39](https://github.com/TimSchoenle/TankoVault/commit/2784d391bbf0856ecc14da0734ada1c5de59f687))
* release main ([#223](https://github.com/TimSchoenle/TankoVault/issues/223)) ([81d5619](https://github.com/TimSchoenle/TankoVault/commit/81d5619f0caa5ca1f66e9fdfa7b8a7675c0cf599))
* release main ([#225](https://github.com/TimSchoenle/TankoVault/issues/225)) ([e589ccf](https://github.com/TimSchoenle/TankoVault/commit/e589ccf098e3bc402f7bc941665881be720e4d07))
* release main ([#234](https://github.com/TimSchoenle/TankoVault/issues/234)) ([8d5f338](https://github.com/TimSchoenle/TankoVault/commit/8d5f33808f0d24ebea4b80896cd15e8c82ba813f))
* release main ([#241](https://github.com/TimSchoenle/TankoVault/issues/241)) ([56b38d1](https://github.com/TimSchoenle/TankoVault/commit/56b38d14bf2ab60b2e822d4955300218868866ac))
* release main ([#243](https://github.com/TimSchoenle/TankoVault/issues/243)) ([2f23508](https://github.com/TimSchoenle/TankoVault/commit/2f235083290522634d45f87a6de3e3029a065887))
* release main ([#246](https://github.com/TimSchoenle/TankoVault/issues/246)) ([8f206fc](https://github.com/TimSchoenle/TankoVault/commit/8f206fc06a4c27679454d360ddc65b124b70b25e))
* release main ([#256](https://github.com/TimSchoenle/TankoVault/issues/256)) ([c86015f](https://github.com/TimSchoenle/TankoVault/commit/c86015f5548fdb67154f71c8ba4578687e541c39))
* release main ([#258](https://github.com/TimSchoenle/TankoVault/issues/258)) ([6ed5bac](https://github.com/TimSchoenle/TankoVault/commit/6ed5bac9dc46ba6ac33fdd9dbf45b186b88b4a42))
* release main ([#262](https://github.com/TimSchoenle/TankoVault/issues/262)) ([18f4b1a](https://github.com/TimSchoenle/TankoVault/commit/18f4b1afc91ec14881a6d0f4167625c1362d6827))
* release main ([#265](https://github.com/TimSchoenle/TankoVault/issues/265)) ([a664aeb](https://github.com/TimSchoenle/TankoVault/commit/a664aeb96beb5cd327f2aee642b50fe339f548b6))
* release main ([#270](https://github.com/TimSchoenle/TankoVault/issues/270)) ([8c72b69](https://github.com/TimSchoenle/TankoVault/commit/8c72b69a8eb105fb61d819388c8701826f07285d))
* release main ([#271](https://github.com/TimSchoenle/TankoVault/issues/271)) ([26ba673](https://github.com/TimSchoenle/TankoVault/commit/26ba673cc05bba6c380cbb3cf854b28099821a39))
* release main ([#275](https://github.com/TimSchoenle/TankoVault/issues/275)) ([d37f21b](https://github.com/TimSchoenle/TankoVault/commit/d37f21b892623a155a10361dd2c65023a8fb47ba))
* release main ([#281](https://github.com/TimSchoenle/TankoVault/issues/281)) ([f3756f4](https://github.com/TimSchoenle/TankoVault/commit/f3756f41dcf7f907ef8de24fa9fe298f6bd85b90))
* release main ([#284](https://github.com/TimSchoenle/TankoVault/issues/284)) ([5b60b89](https://github.com/TimSchoenle/TankoVault/commit/5b60b89d04fcfeb657689d100499866d3a5f7e26))
* release main ([#296](https://github.com/TimSchoenle/TankoVault/issues/296)) ([ed9cbcc](https://github.com/TimSchoenle/TankoVault/commit/ed9cbcc1c5621887e299cc1812432aeb2e7bc0e5))
* release main ([#302](https://github.com/TimSchoenle/TankoVault/issues/302)) ([f0e485b](https://github.com/TimSchoenle/TankoVault/commit/f0e485b91a687c21d3fbdd2bf4ec05998128055e))
* release main ([#306](https://github.com/TimSchoenle/TankoVault/issues/306)) ([73f9463](https://github.com/TimSchoenle/TankoVault/commit/73f946309031af8b06e4263170460cf9abd21932))
* release main ([#330](https://github.com/TimSchoenle/TankoVault/issues/330)) ([be99550](https://github.com/TimSchoenle/TankoVault/commit/be995507824ec0d657ca83cea0aec264de99e349))
* release main ([#333](https://github.com/TimSchoenle/TankoVault/issues/333)) ([9594201](https://github.com/TimSchoenle/TankoVault/commit/9594201808b53adcd9fa3c88fe50da6713ffd474))
* release main ([#337](https://github.com/TimSchoenle/TankoVault/issues/337)) ([5314066](https://github.com/TimSchoenle/TankoVault/commit/53140665714b810fed2bf39481bebfb50aa1c5ba))
* release main ([#339](https://github.com/TimSchoenle/TankoVault/issues/339)) ([b987194](https://github.com/TimSchoenle/TankoVault/commit/b98719492b3a87036926b8df444e19dca77bd87c))
* release main ([#350](https://github.com/TimSchoenle/TankoVault/issues/350)) ([c8be5f9](https://github.com/TimSchoenle/TankoVault/commit/c8be5f933c34afe2d6071ddbc0f53e1ef314e359))
* release main ([#353](https://github.com/TimSchoenle/TankoVault/issues/353)) ([8d967d3](https://github.com/TimSchoenle/TankoVault/commit/8d967d3c9b6131be5c2cedb0bbd01be3668c43be))
* release main ([#354](https://github.com/TimSchoenle/TankoVault/issues/354)) ([d3b9ec0](https://github.com/TimSchoenle/TankoVault/commit/d3b9ec05cda64f08fbecdc59aac866d50bb5712d))
* release main ([#38](https://github.com/TimSchoenle/TankoVault/issues/38)) ([3711052](https://github.com/TimSchoenle/TankoVault/commit/3711052df841d796a4dfc31c05a46b3c530c4d77))
* release main ([#42](https://github.com/TimSchoenle/TankoVault/issues/42)) ([4c21da4](https://github.com/TimSchoenle/TankoVault/commit/4c21da4bc5b1bd97e6729190f7ca01dd3d831f06))
* release main ([#43](https://github.com/TimSchoenle/TankoVault/issues/43)) ([a882c11](https://github.com/TimSchoenle/TankoVault/commit/a882c11d661af5dfc92521789c6ae961e16d1ab5))
* release main ([#44](https://github.com/TimSchoenle/TankoVault/issues/44)) ([65a180a](https://github.com/TimSchoenle/TankoVault/commit/65a180abe510adefd6980385eb1925e54e23ecb5))
* release main ([#45](https://github.com/TimSchoenle/TankoVault/issues/45)) ([d979e34](https://github.com/TimSchoenle/TankoVault/commit/d979e342c7efbed9312d25be4fef278b0dfd2e35))
* release main ([#46](https://github.com/TimSchoenle/TankoVault/issues/46)) ([afde0fe](https://github.com/TimSchoenle/TankoVault/commit/afde0fe0c365d45e7315ecd1a3617577e89d922d))
* release main ([#47](https://github.com/TimSchoenle/TankoVault/issues/47)) ([2074cec](https://github.com/TimSchoenle/TankoVault/commit/2074cecf5210c81aa8116f12d5a3cd8dd8ea4ec9))
* release main ([#50](https://github.com/TimSchoenle/TankoVault/issues/50)) ([2507d29](https://github.com/TimSchoenle/TankoVault/commit/2507d29551fd75a7c1130de65ad6d6e349f111d7))
* release main ([#58](https://github.com/TimSchoenle/TankoVault/issues/58)) ([73c3535](https://github.com/TimSchoenle/TankoVault/commit/73c353569546c1c053af1886220497ebcfe31c1d))
* release main ([#65](https://github.com/TimSchoenle/TankoVault/issues/65)) ([d5688ec](https://github.com/TimSchoenle/TankoVault/commit/d5688ec3a45f2a8d58e2061bce1d39a9bdb9262a))
* release main ([#67](https://github.com/TimSchoenle/TankoVault/issues/67)) ([81598f2](https://github.com/TimSchoenle/TankoVault/commit/81598f2d7b89cb6c7b75e62fe40ddd82dc1417c7))
* release main ([#70](https://github.com/TimSchoenle/TankoVault/issues/70)) ([29cf8e0](https://github.com/TimSchoenle/TankoVault/commit/29cf8e04536abfaec9442ab1d99afe59d8f9c833))
* release main ([#74](https://github.com/TimSchoenle/TankoVault/issues/74)) ([5e68a6c](https://github.com/TimSchoenle/TankoVault/commit/5e68a6c145c6e8c52b9a82e0cbc12f8dd8762d65))
* release main ([#81](https://github.com/TimSchoenle/TankoVault/issues/81)) ([e5b6c8b](https://github.com/TimSchoenle/TankoVault/commit/e5b6c8b0bd69ed24b10393df80d2c09c14726995))
* release main ([#83](https://github.com/TimSchoenle/TankoVault/issues/83)) ([c180c75](https://github.com/TimSchoenle/TankoVault/commit/c180c756014d07448f22fee1e57b662c931de577))
* release main ([#85](https://github.com/TimSchoenle/TankoVault/issues/85)) ([2ba86b1](https://github.com/TimSchoenle/TankoVault/commit/2ba86b1cf59e7b65258aa5437e08f907182eca0b))
* release main ([#88](https://github.com/TimSchoenle/TankoVault/issues/88)) ([590aa21](https://github.com/TimSchoenle/TankoVault/commit/590aa21d713dea61bb4c6f71bd51e828b7cb3499))
* release main ([#90](https://github.com/TimSchoenle/TankoVault/issues/90)) ([41c5eb1](https://github.com/TimSchoenle/TankoVault/commit/41c5eb14ec38b29c0d112297c74d09e8338bc0a1))
* release main ([#93](https://github.com/TimSchoenle/TankoVault/issues/93)) ([c4925e1](https://github.com/TimSchoenle/TankoVault/commit/c4925e1db9f4bc22dcdda845d4dc17bc4355271a))
* release main ([#98](https://github.com/TimSchoenle/TankoVault/issues/98)) ([20de152](https://github.com/TimSchoenle/TankoVault/commit/20de1524be2b52d88c19ff81cf0210048293b3ef))
* update wreq to remove GPL-3.0 licence ([3fdee96](https://github.com/TimSchoenle/TankoVault/commit/3fdee96dd05154daefd2254cc0e43a047de84914))


### Dependencies

* **deps:** lock file maintenance ([#173](https://github.com/TimSchoenle/TankoVault/issues/173)) ([9b60a63](https://github.com/TimSchoenle/TankoVault/commit/9b60a6339bfd4ba4affab8e34cd990621155d3e0))
* **deps:** lock file maintenance ([#235](https://github.com/TimSchoenle/TankoVault/issues/235)) ([705abff](https://github.com/TimSchoenle/TankoVault/commit/705abffd4b2085e61d5ea86bcfe5c91bf8ba7b2f))
* **deps:** lock file maintenance ([#280](https://github.com/TimSchoenle/TankoVault/issues/280)) ([f6719eb](https://github.com/TimSchoenle/TankoVault/commit/f6719ebd6042d25706d34d604443e790b8e37896))
* **deps:** lock file maintenance ([#282](https://github.com/TimSchoenle/TankoVault/issues/282)) ([0da1105](https://github.com/TimSchoenle/TankoVault/commit/0da11054a6614cbf76d154fc7d191d9a341c7431))
* **deps:** lock file maintenance ([#32](https://github.com/TimSchoenle/TankoVault/issues/32)) ([0584614](https://github.com/TimSchoenle/TankoVault/commit/0584614a0e6c384b495615ca3fe1f75b78f384b6))
* **deps:** lock file maintenance ([#49](https://github.com/TimSchoenle/TankoVault/issues/49)) ([6ce45cf](https://github.com/TimSchoenle/TankoVault/commit/6ce45cf111880cbcca54b3b79e66f40ad4fed719))

## [8.11.0](https://github.com/TimSchoenle/TankoVault/compare/v8.10.1...v8.11.0) (2026-09-13)


### Features

* **adapters:** retire 31 low-quality built-in providers ([#386](https://github.com/TimSchoenle/TankoVault/issues/386)) ([d85b316](https://github.com/TimSchoenle/TankoVault/commit/d85b316708a004ed96d15e8c5f33175bdb257ea7))


### Bug Fixes

* **deps:** update rust crate progenitor-client to v0.15.0 ([#383](https://github.com/TimSchoenle/TankoVault/issues/383)) ([0046f51](https://github.com/TimSchoenle/TankoVault/commit/0046f511105640b019eff2bee626ad5e9b0d4dc5))
* **deps:** update rust crate windows-registry to 0.100 ([#352](https://github.com/TimSchoenle/TankoVault/issues/352)) ([a0a8bbc](https://github.com/TimSchoenle/TankoVault/commit/a0a8bbcdfc9507e51bfbe4ba66d02dc418acbc1f))


### Miscellaneous

* add .gitattributes ([b085111](https://github.com/TimSchoenle/TankoVault/commit/b0851111a7d3de9c4e4f438d681cbb689ee464d4))
* **deps:** update oasdiff/oasdiff-action action to v0.1.15 ([#364](https://github.com/TimSchoenle/TankoVault/issues/364)) ([790118d](https://github.com/TimSchoenle/TankoVault/commit/790118d512545af2b40a3111095cb0e1b083f0ad))
* **deps:** update rust crate open to v5.4.4 ([#380](https://github.com/TimSchoenle/TankoVault/issues/380)) ([13417cd](https://github.com/TimSchoenle/TankoVault/commit/13417cdda3aa8ce897657bdfc246240ea181b77d))
* **deps:** update rust crate reqwest to v0.13.5 ([#376](https://github.com/TimSchoenle/TankoVault/issues/376)) ([568ca1d](https://github.com/TimSchoenle/TankoVault/commit/568ca1dc7ab5ac5e88d11cebba195ba32205e02e))
* **deps:** update rust crate rustls to v0.23.44 ([#371](https://github.com/TimSchoenle/TankoVault/issues/371)) ([fd40e7d](https://github.com/TimSchoenle/TankoVault/commit/fd40e7d524fa441ce2e1a77586c7811343658c4b))
* **deps:** update rust crate syn to v3.0.5 ([#362](https://github.com/TimSchoenle/TankoVault/issues/362)) ([af63726](https://github.com/TimSchoenle/TankoVault/commit/af63726313587635920e84a1606948dd2113915b))
* **deps:** update rust crate terrace-config to v0.12.0 ([#382](https://github.com/TimSchoenle/TankoVault/issues/382)) ([8875e4c](https://github.com/TimSchoenle/TankoVault/commit/8875e4ca15b7bdee71ee4ee47ddaaf2456bcfcd7))
* **deps:** update rust crate tokio-rustls to v0.26.5 ([#355](https://github.com/TimSchoenle/TankoVault/issues/355)) ([f1c4237](https://github.com/TimSchoenle/TankoVault/commit/f1c423751af1915f2aa1f6512163b1cdc00f280c))
* **deps:** update rust crate uuid to v1.26.1 ([#379](https://github.com/TimSchoenle/TankoVault/issues/379)) ([3d68e48](https://github.com/TimSchoenle/TankoVault/commit/3d68e48f1b00134072864f81838bce01e535a268))
* **deps:** update taiki-e/install-action action to v2.87.10 ([#384](https://github.com/TimSchoenle/TankoVault/issues/384)) ([e63e848](https://github.com/TimSchoenle/TankoVault/commit/e63e848051a06081f28156181d93a725c17c8bc5))
* **deps:** update taiki-e/install-action action to v2.87.5 ([#363](https://github.com/TimSchoenle/TankoVault/issues/363)) ([1c73b33](https://github.com/TimSchoenle/TankoVault/commit/1c73b33d68721d2843894c8f7fcff37235d2af51))
* **deps:** update taiki-e/install-action action to v2.87.6 ([#365](https://github.com/TimSchoenle/TankoVault/issues/365)) ([b72a54e](https://github.com/TimSchoenle/TankoVault/commit/b72a54ecac8cd5677f1aae64a555029c469180c4))
* **deps:** update taiki-e/install-action action to v2.87.7 ([#366](https://github.com/TimSchoenle/TankoVault/issues/366)) ([3b0b003](https://github.com/TimSchoenle/TankoVault/commit/3b0b0034c37ddf47cf3850d634d826604383ef9c))
* **deps:** update taiki-e/install-action action to v2.87.8 ([#372](https://github.com/TimSchoenle/TankoVault/issues/372)) ([fa9d57a](https://github.com/TimSchoenle/TankoVault/commit/fa9d57ad91aaac85d1b22b36a8fac119fe856a06))
* **deps:** update taiki-e/install-action action to v2.87.9 ([#378](https://github.com/TimSchoenle/TankoVault/issues/378)) ([0b4215b](https://github.com/TimSchoenle/TankoVault/commit/0b4215b17700cb6b0ed1347c7dcd500b1c7eddff))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.23 ([#356](https://github.com/TimSchoenle/TankoVault/issues/356)) ([b437348](https://github.com/TimSchoenle/TankoVault/commit/b43734874bdd190111d328fb92ae0546da2bae66))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.35 ([#357](https://github.com/TimSchoenle/TankoVault/issues/357)) ([154d3eb](https://github.com/TimSchoenle/TankoVault/commit/154d3eb86ac5a8693edfd929f923f2722b63b810))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.36 ([#385](https://github.com/TimSchoenle/TankoVault/issues/385)) ([3e15169](https://github.com/TimSchoenle/TankoVault/commit/3e15169f40dc323903b9adbdd71fc4eb96f555e3))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.0 ([#360](https://github.com/TimSchoenle/TankoVault/issues/360)) ([e372c9a](https://github.com/TimSchoenle/TankoVault/commit/e372c9a991944eab14a3ddcf920257128ca3bf82))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.5.1 ([#367](https://github.com/TimSchoenle/TankoVault/issues/367)) ([3fa510b](https://github.com/TimSchoenle/TankoVault/commit/3fa510b8d1ea93523b6e1404cd50bd5b69839168))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.0 ([#361](https://github.com/TimSchoenle/TankoVault/issues/361)) ([775c597](https://github.com/TimSchoenle/TankoVault/commit/775c597b8e5fff3398117376164e10353e578676))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.2.1 ([#368](https://github.com/TimSchoenle/TankoVault/issues/368)) ([b88c699](https://github.com/TimSchoenle/TankoVault/commit/b88c699734870ecf004cd27ae24c6992f047b230))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.6 ([#358](https://github.com/TimSchoenle/TankoVault/issues/358)) ([869d5d0](https://github.com/TimSchoenle/TankoVault/commit/869d5d070e030a39563741a11f2d9aa447a00704))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.7 ([#369](https://github.com/TimSchoenle/TankoVault/issues/369)) ([806589f](https://github.com/TimSchoenle/TankoVault/commit/806589f07b251cef9301e6c7b93d5433ac0d2c88))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.8 ([#373](https://github.com/TimSchoenle/TankoVault/issues/373)) ([ce6d280](https://github.com/TimSchoenle/TankoVault/commit/ce6d280d7ecb28a2f5ec7c9f028b272fa16fada7))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.9 ([#387](https://github.com/TimSchoenle/TankoVault/issues/387)) ([9029b1d](https://github.com/TimSchoenle/TankoVault/commit/9029b1d881f63e96893ab2f558e4f120c33f1668))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.10 ([#388](https://github.com/TimSchoenle/TankoVault/issues/388)) ([9bbcdd4](https://github.com/TimSchoenle/TankoVault/commit/9bbcdd4a16234cd3e508b3c97f98f0c441c9c279))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.7 ([#359](https://github.com/TimSchoenle/TankoVault/issues/359)) ([0b1e673](https://github.com/TimSchoenle/TankoVault/commit/0b1e6734c8218eed59b62aea10fd96bdfe255870))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.8 ([#370](https://github.com/TimSchoenle/TankoVault/issues/370)) ([fae292e](https://github.com/TimSchoenle/TankoVault/commit/fae292e69cabf02e24a500377d011c51a21f69b1))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.9 ([#374](https://github.com/TimSchoenle/TankoVault/issues/374)) ([4b75855](https://github.com/TimSchoenle/TankoVault/commit/4b75855dfdb36b98233c4dab208e229513ed2db5))
* **deps:** update zizmorcore/zizmor-action action to v0.6.4 ([#377](https://github.com/TimSchoenle/TankoVault/issues/377)) ([9b19704](https://github.com/TimSchoenle/TankoVault/commit/9b197046aebe30b39ba37ef10591d0c8068b6c08))

## [8.10.1](https://github.com/TimSchoenle/TankoVault/compare/v8.10.0...v8.10.1) (2026-09-06)


### Bug Fixes

* correctly isolate config contracts on a per service level ([#351](https://github.com/TimSchoenle/TankoVault/issues/351)) ([22570cd](https://github.com/TimSchoenle/TankoVault/commit/22570cd3ece909b21b9f3f21a0e960945c7b774e))

## [8.10.0](https://github.com/TimSchoenle/TankoVault/compare/v8.9.3...v8.10.0) (2026-09-06)


### Features

* update terrace to 0.11.0 ([#349](https://github.com/TimSchoenle/TankoVault/issues/349)) ([455d661](https://github.com/TimSchoenle/TankoVault/commit/455d6610d091264e7487c32389e0e866fe2cdf9b))

## [8.9.3](https://github.com/TimSchoenle/TankoVault/compare/v8.9.2...v8.9.3) (2026-09-06)


### Bug Fixes

* **api:** serve every source's chapters in one request ([#348](https://github.com/TimSchoenle/TankoVault/issues/348)) ([060c489](https://github.com/TimSchoenle/TankoVault/commit/060c489b42baa00d3057cec5c0542dc4d56a0793))
* **deps:** update rust crate winsafe to 0.0.29 ([#338](https://github.com/TimSchoenle/TankoVault/issues/338)) ([dd67708](https://github.com/TimSchoenle/TankoVault/commit/dd67708e0076b5cf1294c0d2c558875f624bd20a))


### Miscellaneous

* **deps:** update rust crate open to v5.4.3 ([#345](https://github.com/TimSchoenle/TankoVault/issues/345)) ([e759b73](https://github.com/TimSchoenle/TankoVault/commit/e759b737a2451671fbf8d5196122548523eba2e5))
* **deps:** update taiki-e/install-action action to v2.87.3 ([#340](https://github.com/TimSchoenle/TankoVault/issues/340)) ([bef3432](https://github.com/TimSchoenle/TankoVault/commit/bef3432d765f2481d63378dc54f2cf67fff32aae))
* **deps:** update taiki-e/install-action action to v2.87.4 ([#341](https://github.com/TimSchoenle/TankoVault/issues/341)) ([afd2022](https://github.com/TimSchoenle/TankoVault/commit/afd202294c264019af2f1fcee228b438e74d3407))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.22 ([#342](https://github.com/TimSchoenle/TankoVault/issues/342)) ([a244c1d](https://github.com/TimSchoenle/TankoVault/commit/a244c1df6397434325cbacb7b7c9b9810a4fc55b))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.34 ([#343](https://github.com/TimSchoenle/TankoVault/issues/343)) ([7487470](https://github.com/TimSchoenle/TankoVault/commit/748747020233a95331ec896283c34a5d41ad92d8))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.4.1 ([#344](https://github.com/TimSchoenle/TankoVault/issues/344)) ([2093e86](https://github.com/TimSchoenle/TankoVault/commit/2093e864d422e3911d656ac820125089d715f028))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.1.3 ([#346](https://github.com/TimSchoenle/TankoVault/issues/346)) ([b86cc5d](https://github.com/TimSchoenle/TankoVault/commit/b86cc5dbf0ed59de0b4bea99ebfe93eb38d02151))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.6 ([#347](https://github.com/TimSchoenle/TankoVault/issues/347)) ([560a5cc](https://github.com/TimSchoenle/TankoVault/commit/560a5cc6777893dd859839a8924520f82f42715d))

## [8.9.2](https://github.com/TimSchoenle/TankoVault/compare/v8.9.1...v8.9.2) (2026-09-03)


### Bug Fixes

* **adapters:** drop prose novels from provider listings ([#335](https://github.com/TimSchoenle/TankoVault/issues/335)) ([113bd76](https://github.com/TimSchoenle/TankoVault/commit/113bd765eab34fc7f9a5493e3bdadc20b6b52ad1))


### Miscellaneous

* **deps:** update rust crate tower-http to v0.7.1 ([#336](https://github.com/TimSchoenle/TankoVault/issues/336)) ([37f5675](https://github.com/TimSchoenle/TankoVault/commit/37f567565f10f24be771a337f9ee14a613e3ce06))

## [8.9.1](https://github.com/TimSchoenle/TankoVault/compare/v8.9.0...v8.9.1) (2026-09-03)


### Miscellaneous

* **deps:** update all non-major action updates ([c9b32ce](https://github.com/TimSchoenle/TankoVault/commit/c9b32cee9fcf2b03629cc41a7ee73edd05c4558b))
* **deps:** update all non-major action updates ([#334](https://github.com/TimSchoenle/TankoVault/issues/334)) ([c9b32ce](https://github.com/TimSchoenle/TankoVault/commit/c9b32cee9fcf2b03629cc41a7ee73edd05c4558b))
* **deps:** update taiki-e/install-action action to v2.87.2 ([#331](https://github.com/TimSchoenle/TankoVault/issues/331)) ([d71aca3](https://github.com/TimSchoenle/TankoVault/commit/d71aca3fa20beb8393c44c3f7e0662f8d40057ed))

## [8.9.0](https://github.com/TimSchoenle/TankoVault/compare/v8.8.0...v8.9.0) (2026-09-02)


### Features

* **adapters:** remove the manhuarm source ([#332](https://github.com/TimSchoenle/TankoVault/issues/332)) ([4a7d1d0](https://github.com/TimSchoenle/TankoVault/commit/4a7d1d01053c95fb7d141d2eb8a1142d476d9b07))


### Bug Fixes

* **sync:** keep every series linked to one remote entry in step ([#329](https://github.com/TimSchoenle/TankoVault/issues/329)) ([43856e3](https://github.com/TimSchoenle/TankoVault/commit/43856e3f318151c798029e4c70ac9d2a8745f7c9))

## [8.8.0](https://github.com/TimSchoenle/TankoVault/compare/v8.7.1...v8.8.0) (2026-09-02)


### Features

* update terrace to 0.10.0 and opt in to new nested feature ([#328](https://github.com/TimSchoenle/TankoVault/issues/328)) ([8623ed6](https://github.com/TimSchoenle/TankoVault/commit/8623ed6e00d508d550eee52fe275042cc93bd55f))


### Miscellaneous

* **deps:** update anchore/sbom-action action to v0.24.1 ([#318](https://github.com/TimSchoenle/TankoVault/issues/318)) ([18ff869](https://github.com/TimSchoenle/TankoVault/commit/18ff869007160196b7d802b56d474b94d85245a1))
* **deps:** update anchore/sbom-action action to v0.24.2 ([#323](https://github.com/TimSchoenle/TankoVault/issues/323)) ([546f7ef](https://github.com/TimSchoenle/TankoVault/commit/546f7efbc1a426d67ecb2ebd749634cfc34186a1))
* **deps:** update debian:13-slim docker digest to d7e1218 ([#305](https://github.com/TimSchoenle/TankoVault/issues/305)) ([0abecf6](https://github.com/TimSchoenle/TankoVault/commit/0abecf60db54037b77871d236facf7cc5ad7dce3))
* **deps:** update dependency oras-project/oras to v1.3.4 ([#319](https://github.com/TimSchoenle/TankoVault/issues/319)) ([f027bb6](https://github.com/TimSchoenle/TankoVault/commit/f027bb64850913e857239bccd534f230af292eaf))
* **deps:** update nats:2-alpine docker digest to ad7a43e ([#316](https://github.com/TimSchoenle/TankoVault/issues/316)) ([d78ee38](https://github.com/TimSchoenle/TankoVault/commit/d78ee3827d07314762b26b33055a684187499553))
* **deps:** update rust crate keyring to v4.2.0 ([#327](https://github.com/TimSchoenle/TankoVault/issues/327)) ([39868e6](https://github.com/TimSchoenle/TankoVault/commit/39868e64d25778d42cd2d5087a0739ca7a8a3b26))
* **deps:** update rust crate sentry to v0.49.2 ([#307](https://github.com/TimSchoenle/TankoVault/issues/307)) ([86319d6](https://github.com/TimSchoenle/TankoVault/commit/86319d644a32215ae714ca5e9ce78f9641913b1c))
* **deps:** update rust crate terrace-config to v0.9.1 ([#309](https://github.com/TimSchoenle/TankoVault/issues/309)) ([0040ea3](https://github.com/TimSchoenle/TankoVault/commit/0040ea3fbfeedf5dc0ddd1d9448d367f3e78dc43))
* **deps:** update rust crate uuid to v1.26.0 ([#310](https://github.com/TimSchoenle/TankoVault/issues/310)) ([a657615](https://github.com/TimSchoenle/TankoVault/commit/a657615918b90a659b60da78291350c087dfcdf5))
* **deps:** update taiki-e/install-action action to v2.86.8 ([#308](https://github.com/TimSchoenle/TankoVault/issues/308)) ([cff20a1](https://github.com/TimSchoenle/TankoVault/commit/cff20a10b24ccbbf28cbd15a3e6412c0d4b943fb))
* **deps:** update taiki-e/install-action action to v2.87.0 ([#315](https://github.com/TimSchoenle/TankoVault/issues/315)) ([f7edd65](https://github.com/TimSchoenle/TankoVault/commit/f7edd65c880707af51f3813466dde7b9825b89c3))
* **deps:** update taiki-e/install-action action to v2.87.1 ([#324](https://github.com/TimSchoenle/TankoVault/issues/324)) ([b83e70b](https://github.com/TimSchoenle/TankoVault/commit/b83e70b086c4664bdc1615e7e27912dd41e61d19))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.33 ([#317](https://github.com/TimSchoenle/TankoVault/issues/317)) ([b5635c0](https://github.com/TimSchoenle/TankoVault/commit/b5635c039975e610c62f7a2f217ecc8002270758))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.4.0 ([#320](https://github.com/TimSchoenle/TankoVault/issues/320)) ([b2ee1c8](https://github.com/TimSchoenle/TankoVault/commit/b2ee1c80bc7dc1424f42fd9733e4d0753197b222))
* **deps:** update timschoenle/actions/actions/common/render-template to vactions-common-render-template-v1.1.2 ([#314](https://github.com/TimSchoenle/TankoVault/issues/314)) ([949b608](https://github.com/TimSchoenle/TankoVault/commit/949b608733f56fc39f9f9649ef0d3b02800a9dbf))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.4 ([#312](https://github.com/TimSchoenle/TankoVault/issues/312)) ([9b135f6](https://github.com/TimSchoenle/TankoVault/commit/9b135f62e26da44c118e4fb222a4702b92369a1c))
* **deps:** update timschoenle/actions/actions/common/render-template-and-commit to vactions-common-render-template-and-commit-v1.1.5 ([#325](https://github.com/TimSchoenle/TankoVault/issues/325)) ([3da5ea4](https://github.com/TimSchoenle/TankoVault/commit/3da5ea4cea7d2089e58f9df19f1bfbd647628db7))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.4 ([#311](https://github.com/TimSchoenle/TankoVault/issues/311)) ([77028c5](https://github.com/TimSchoenle/TankoVault/commit/77028c507f842750b44a3ab077fb843666ddfea6))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.5 ([#326](https://github.com/TimSchoenle/TankoVault/issues/326)) ([6962e33](https://github.com/TimSchoenle/TankoVault/commit/6962e336a93bc4809e96fd86c55b060a2c07557c))

## [8.7.1](https://github.com/TimSchoenle/TankoVault/compare/v8.7.0...v8.7.1) (2026-08-27)


### Bug Fixes

* **db:** disentangle the survivor when an operator unmerges ([#301](https://github.com/TimSchoenle/TankoVault/issues/301)) ([a7314a9](https://github.com/TimSchoenle/TankoVault/commit/a7314a97a9e7fa8afb613658709e27adebf45d89))


### Miscellaneous

* **deps:** update taiki-e/install-action action to v2.86.7 ([#303](https://github.com/TimSchoenle/TankoVault/issues/303)) ([2369ddd](https://github.com/TimSchoenle/TankoVault/commit/2369dddce7d53bf04bf54fa42615c39a1e313aa9))

## [8.7.0](https://github.com/TimSchoenle/TankoVault/compare/v8.6.0...v8.7.0) (2026-08-27)


### Features

* **adapters:** add 58 provider presets, verified end to end ([#300](https://github.com/TimSchoenle/TankoVault/issues/300)) ([ec916b0](https://github.com/TimSchoenle/TankoVault/commit/ec916b0887585e12e8fe797c1ba894887ea87310))
* **frontend:** show what a release changed when the desktop client updates ([#297](https://github.com/TimSchoenle/TankoVault/issues/297)) ([a944257](https://github.com/TimSchoenle/TankoVault/commit/a9442578c365ac9ab00d0feddfd2d268475d0ed9))


### Bug Fixes

* **api:** count a merged series once on Home and in Discover ([#295](https://github.com/TimSchoenle/TankoVault/issues/295)) ([f239ba4](https://github.com/TimSchoenle/TankoVault/commit/f239ba4a0045c7a9e3b4444d71728333a2d8f8a5))
* **db:** stop the merge journal failing on a decision that carries an undo ([#298](https://github.com/TimSchoenle/TankoVault/issues/298)) ([051c5dd](https://github.com/TimSchoenle/TankoVault/commit/051c5dd76d87d3b9f760c27b48300a27fdf25e76))
* **fetch:** decode every gzip member, not just the first ([#299](https://github.com/TimSchoenle/TankoVault/issues/299)) ([b3be476](https://github.com/TimSchoenle/TankoVault/commit/b3be476e8cad9b777d6a92b5ac00ea9267885dfb))
* **service:** stop a declared 5xx from filing a sentry issue ([#294](https://github.com/TimSchoenle/TankoVault/issues/294)) ([c0b5ba8](https://github.com/TimSchoenle/TankoVault/commit/c0b5ba8588bd1ee544a18549768115055dd0ca0d))

## [8.6.0](https://github.com/TimSchoenle/TankoVault/compare/v8.5.2...v8.6.0) (2026-08-26)


### Features

* **api:** track a series when a chapter is marked read ([#289](https://github.com/TimSchoenle/TankoVault/issues/289)) ([1f4f5dc](https://github.com/TimSchoenle/TankoVault/commit/1f4f5dc77cf662973c55b49c619afbaa4251e46c))
* **frontend:** close the design audit's improvement backlog ([#290](https://github.com/TimSchoenle/TankoVault/issues/290)) ([1be25f3](https://github.com/TimSchoenle/TankoVault/commit/1be25f37d1ea85e950552d51b7e1de568b112ae7))
* **frontend:** render the third-party notices as a screen ([#285](https://github.com/TimSchoenle/TankoVault/issues/285)) ([42b4078](https://github.com/TimSchoenle/TankoVault/commit/42b4078501f3c1b795df38e94eb74e4feb71b7b6))
* reverse a merge from its own console section, act on a series from Tracking ([#291](https://github.com/TimSchoenle/TankoVault/issues/291)) ([3acd61b](https://github.com/TimSchoenle/TankoVault/commit/3acd61b0e4980f9470bc06ba57fa8e66a639291c))


### Bug Fixes

* **adapters:** read the coin badge as a chapter lock on rokaricomics ([#292](https://github.com/TimSchoenle/TankoVault/issues/292)) ([dd93805](https://github.com/TimSchoenle/TankoVault/commit/dd938056c3111fe6153edfff47b96f775e51b8a2))
* **adapters:** read the table-shaped mangathemesia info block ([#293](https://github.com/TimSchoenle/TankoVault/issues/293)) ([299c12b](https://github.com/TimSchoenle/TankoVault/commit/299c12bfc0f3389a9ee1a0b1603a48c962897a00))


### Documentation

* bring the workspace onto the doc-comment standard ([#283](https://github.com/TimSchoenle/TankoVault/issues/283)) ([aa021d1](https://github.com/TimSchoenle/TankoVault/commit/aa021d142c74138fa8885adb977bd1facdac3da1))


### Miscellaneous

* **deps:** update taiki-e/install-action action to v2.86.5 ([#286](https://github.com/TimSchoenle/TankoVault/issues/286)) ([7571982](https://github.com/TimSchoenle/TankoVault/commit/75719823ed5589ebc26752368422bb9546e1c70e))
* **deps:** update taiki-e/install-action action to v2.86.6 ([#288](https://github.com/TimSchoenle/TankoVault/issues/288)) ([3bb7890](https://github.com/TimSchoenle/TankoVault/commit/3bb7890c952e57e2da44071ae8dfb92959ddf0aa))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.3 ([#287](https://github.com/TimSchoenle/TankoVault/issues/287)) ([1a0555b](https://github.com/TimSchoenle/TankoVault/commit/1a0555be68d24c94824f3f9e6e56a11c3396dea7))


### Dependencies

* **deps:** lock file maintenance ([#282](https://github.com/TimSchoenle/TankoVault/issues/282)) ([0da1105](https://github.com/TimSchoenle/TankoVault/commit/0da11054a6614cbf76d154fc7d191d9a341c7431))

## [8.5.2](https://github.com/TimSchoenle/TankoVault/compare/v8.5.1...v8.5.2) (2026-08-24)


### Dependencies

* **deps:** lock file maintenance ([#280](https://github.com/TimSchoenle/TankoVault/issues/280)) ([f6719eb](https://github.com/TimSchoenle/TankoVault/commit/f6719ebd6042d25706d34d604443e790b8e37896))

## [8.5.1](https://github.com/TimSchoenle/TankoVault/compare/v8.5.0...v8.5.1) (2026-08-23)


### Documentation

* bring the README onto the estate README standard ([#277](https://github.com/TimSchoenle/TankoVault/issues/277)) ([736cd02](https://github.com/TimSchoenle/TankoVault/commit/736cd024df5ad4979efad36e77ef8e64517c1cd6))


### CI

* **release:** upload sentry debug information and tag the release ([#276](https://github.com/TimSchoenle/TankoVault/issues/276)) ([bd30977](https://github.com/TimSchoenle/TankoVault/commit/bd30977912983f9f76f046081a3b14d870733ca3))


### Miscellaneous

* **deps:** update redis:8-alpine docker digest to becdda6 ([#279](https://github.com/TimSchoenle/TankoVault/issues/279)) ([bd2a814](https://github.com/TimSchoenle/TankoVault/commit/bd2a8140ea5135bbc9199399730c954828155441))
* **deps:** update taiki-e/install-action action to v2.86.4 ([#274](https://github.com/TimSchoenle/TankoVault/issues/274)) ([1b28ed9](https://github.com/TimSchoenle/TankoVault/commit/1b28ed9ac03a01610efa9070f8c2893c8c41a673))

## [8.5.0](https://github.com/TimSchoenle/TankoVault/compare/v8.4.0...v8.5.0) (2026-08-23)


### Features

* **service:** add optional per-service Sentry error reporting and tracing ([#273](https://github.com/TimSchoenle/TankoVault/issues/273)) ([8a7a72d](https://github.com/TimSchoenle/TankoVault/commit/8a7a72d025eef57c4217b17f58fbb02ceb0bfd48))


### Miscellaneous

* **deps:** update docker/setup-buildx-action action to v4.3.0 ([#272](https://github.com/TimSchoenle/TankoVault/issues/272)) ([0ce073b](https://github.com/TimSchoenle/TankoVault/commit/0ce073b097bc7ab2a93c8bb53576b2c5c0d8f205))
* **deps:** update rust crate wreq to v6.0.0-rc.31 ([#268](https://github.com/TimSchoenle/TankoVault/issues/268)) ([7044bf1](https://github.com/TimSchoenle/TankoVault/commit/7044bf12c65dcbc38e2928e0586c98bcca77e1af))
* **deps:** update taiki-e/install-action action to v2.86.2 ([#261](https://github.com/TimSchoenle/TankoVault/issues/261)) ([4979a58](https://github.com/TimSchoenle/TankoVault/commit/4979a58f81784d31f326b0e8cbe02075450dad8a))

## [8.4.0](https://github.com/TimSchoenle/TankoVault/compare/v8.3.1...v8.4.0) (2026-08-22)


### Features

* **console:** run the whole-catalogue sweep to the end ([#269](https://github.com/TimSchoenle/TankoVault/issues/269)) ([ba8483b](https://github.com/TimSchoenle/TankoVault/commit/ba8483bc38eeb1865a243e6005f08dfa41ebbdf5))

## [8.3.1](https://github.com/TimSchoenle/TankoVault/compare/v8.3.0...v8.3.1) (2026-08-21)


### Bug Fixes

* keep a merged-away series from failing the full catalogue sweep ([#266](https://github.com/TimSchoenle/TankoVault/issues/266)) ([6382ed6](https://github.com/TimSchoenle/TankoVault/commit/6382ed62b16c12b8473b2d6cf225dd274b6c019f))


### Miscellaneous

* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.21 ([#263](https://github.com/TimSchoenle/TankoVault/issues/263)) ([40f7f95](https://github.com/TimSchoenle/TankoVault/commit/40f7f9577f857dbae7f534c3505682fbbe8c521f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.32 ([#264](https://github.com/TimSchoenle/TankoVault/issues/264)) ([92bbad0](https://github.com/TimSchoenle/TankoVault/commit/92bbad0e306aec1985dae680868ed5bd13318d01))

## [8.3.0](https://github.com/TimSchoenle/TankoVault/compare/v8.2.0...v8.3.0) (2026-08-20)


### Features

* **console:** sweep the whole catalogue from the merge panel ([#260](https://github.com/TimSchoenle/TankoVault/issues/260)) ([471ffbc](https://github.com/TimSchoenle/TankoVault/commit/471ffbcfd1ad1c09e89996e77b54d5ebe7b20713))


### Miscellaneous

* **deps:** update oasdiff/oasdiff-action action to v0.1.13 ([#247](https://github.com/TimSchoenle/TankoVault/issues/247)) ([ed2021f](https://github.com/TimSchoenle/TankoVault/commit/ed2021f641315bf32135ef65f74206c567c218ba))
* **deps:** update rust crate x509-parser to 0.18 ([#252](https://github.com/TimSchoenle/TankoVault/issues/252)) ([ca89bd7](https://github.com/TimSchoenle/TankoVault/commit/ca89bd7b1a22e31ca7393360a1674eba0861fff8))

## [8.2.0](https://github.com/TimSchoenle/TankoVault/compare/v8.1.1...v8.2.0) (2026-08-20)


### Features

* **config:** take terrace-config v0.9.0, and split the writer from the gate ([#257](https://github.com/TimSchoenle/TankoVault/issues/257)) ([8876523](https://github.com/TimSchoenle/TankoVault/commit/8876523045852d93b7aab140d5df42dd898d3211))
* **console:** tune the automatic-merge policy from the merge panel ([#259](https://github.com/TimSchoenle/TankoVault/issues/259)) ([7bac0d2](https://github.com/TimSchoenle/TankoVault/commit/7bac0d22d832ff206cb94fa4fcf74b36311b1150))

## [8.1.1](https://github.com/TimSchoenle/TankoVault/compare/v8.1.0...v8.1.1) (2026-08-19)


### Bug Fixes

* **ci:** name the registry in every Docker Hub image reference ([#255](https://github.com/TimSchoenle/TankoVault/issues/255)) ([9c17961](https://github.com/TimSchoenle/TankoVault/commit/9c1796167e18815051a8875a1cd9a237050cdd50))

## [8.1.0](https://github.com/TimSchoenle/TankoVault/compare/v8.0.1...v8.1.0) (2026-08-19)


### Features

* **config:** update terrace-config to 0.5.0 and generate the README ([#244](https://github.com/TimSchoenle/TankoVault/issues/244)) ([da04d40](https://github.com/TimSchoenle/TankoVault/commit/da04d4093f48d00c41eaa03116f1c071353627fd))
* **deploy:** publish a configuration contract from every service image ([#251](https://github.com/TimSchoenle/TankoVault/issues/251)) ([fcb1ebe](https://github.com/TimSchoenle/TankoVault/commit/fcb1ebed0091e7a3e8da1e3454bfb0053c6f32e9))


### Bug Fixes

* **ci:** attach the contract by name and poll for its referrer ([#254](https://github.com/TimSchoenle/TankoVault/issues/254)) ([d3a775e](https://github.com/TimSchoenle/TankoVault/commit/d3a775eac73f85bd11d4ebf33121078c5a4472c7))


### Miscellaneous

* **deps:** update all non-major action updates (minor) ([#245](https://github.com/TimSchoenle/TankoVault/issues/245)) ([274eb0d](https://github.com/TimSchoenle/TankoVault/commit/274eb0df4d341e84565265f163686a67ced398f5))
* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.2 ([#248](https://github.com/TimSchoenle/TankoVault/issues/248)) ([a026060](https://github.com/TimSchoenle/TankoVault/commit/a026060067b3c05d99610ad9de6121d262f87426))

## [8.0.1](https://github.com/TimSchoenle/TankoVault/compare/v8.0.0...v8.0.1) (2026-08-17)


### Bug Fixes

* **frontend:** key feed rows by the identity they are grouped on ([#242](https://github.com/TimSchoenle/TankoVault/issues/242)) ([039f989](https://github.com/TimSchoenle/TankoVault/commit/039f98931f97eb9fe6eb4ac198cd505b16779509))

## [8.0.0](https://github.com/TimSchoenle/TankoVault/compare/v7.3.0...v8.0.0) (2026-08-17)


### ⚠ BREAKING CHANGES

* **db:** halve chapter storage and bound the unchecked inputs ([#240](https://github.com/TimSchoenle/TankoVault/issues/240))

### Performance Improvements

* **db:** halve chapter storage and bound the unchecked inputs ([#240](https://github.com/TimSchoenle/TankoVault/issues/240)) ([9efade0](https://github.com/TimSchoenle/TankoVault/commit/9efade0befacfe3a0191cebedd4e94118b8bae7d))

## [7.3.0](https://github.com/TimSchoenle/TankoVault/compare/v7.2.2...v7.3.0) (2026-08-17)


### Features

* **desktop:** log to disk and write a crash report on panic ([#238](https://github.com/TimSchoenle/TankoVault/issues/238)) ([9953063](https://github.com/TimSchoenle/TankoVault/commit/9953063a17dc7f2eb6eee842d0717757d86cbb81))


### Bug Fixes

* **adapters:** read asura early access from is_premium and the window ([#239](https://github.com/TimSchoenle/TankoVault/issues/239)) ([826b4dd](https://github.com/TimSchoenle/TankoVault/commit/826b4ddc66880af9a320df6cb89918aba2a2928a))
* **adapters:** unbreak witchscans and the keyoapp family ([#237](https://github.com/TimSchoenle/TankoVault/issues/237)) ([6bced46](https://github.com/TimSchoenle/TankoVault/commit/6bced46058845ccd9e43ff858870c4808d754d06))


### Miscellaneous

* **deps:** update taiki-e/install-action action to v2.85.13 ([#233](https://github.com/TimSchoenle/TankoVault/issues/233)) ([dc387cc](https://github.com/TimSchoenle/TankoVault/commit/dc387cc26ef43219209f3c82a86d7626a697b446))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.3 ([#236](https://github.com/TimSchoenle/TankoVault/issues/236)) ([dd8a3f3](https://github.com/TimSchoenle/TankoVault/commit/dd8a3f39dccb42144dbf55908e8e6295535fde2c))


### Dependencies

* **deps:** lock file maintenance ([#235](https://github.com/TimSchoenle/TankoVault/issues/235)) ([705abff](https://github.com/TimSchoenle/TankoVault/commit/705abffd4b2085e61d5ea86bcfe5c91bf8ba7b2f))

## [7.2.2](https://github.com/TimSchoenle/TankoVault/compare/v7.2.1...v7.2.2) (2026-08-16)


### Miscellaneous

* **deps:** update cargo non-major to v0.3.34 ([#224](https://github.com/TimSchoenle/TankoVault/issues/224)) ([7e2715e](https://github.com/TimSchoenle/TankoVault/commit/7e2715efbffdd3b1ece07f1f4029a54d156cb752))
* **deps:** update docker/dockerfile:1 docker digest to ecfaec9 ([#229](https://github.com/TimSchoenle/TankoVault/issues/229)) ([ad117fb](https://github.com/TimSchoenle/TankoVault/commit/ad117fb619486877bc6b847859fb12a34e869480))
* **deps:** update nats:2-alpine docker digest to d4ac358 ([#231](https://github.com/TimSchoenle/TankoVault/issues/231)) ([e1ba363](https://github.com/TimSchoenle/TankoVault/commit/e1ba363f2b5ab661517b78b07a24a90716948507))
* **deps:** update taiki-e/install-action action to v2.85.12 ([#230](https://github.com/TimSchoenle/TankoVault/issues/230)) ([9f9ea99](https://github.com/TimSchoenle/TankoVault/commit/9f9ea99f039c984f27f276ab60160b1fdd7e1b5a))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.20 ([#226](https://github.com/TimSchoenle/TankoVault/issues/226)) ([ec8e271](https://github.com/TimSchoenle/TankoVault/commit/ec8e271e8b2b64a6af4eb425187b112f5adb6c6f))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.31 ([#228](https://github.com/TimSchoenle/TankoVault/issues/228)) ([1eb5c9a](https://github.com/TimSchoenle/TankoVault/commit/1eb5c9a1b121f13e89fc85dc3a5008c61201f1e4))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.2 ([#227](https://github.com/TimSchoenle/TankoVault/issues/227)) ([4816f65](https://github.com/TimSchoenle/TankoVault/commit/4816f651fa52b394511a1e17c8aadd7db0f4d2f3))

## [7.2.1](https://github.com/TimSchoenle/TankoVault/compare/v7.2.0...v7.2.1) (2026-08-14)


### Bug Fixes

* **frontend:** send every step-up-guarded call through the gate ([#222](https://github.com/TimSchoenle/TankoVault/issues/222)) ([f9bc1b9](https://github.com/TimSchoenle/TankoVault/commit/f9bc1b9d283f68d1949c251453dd9ccaf5cc4234))

## [7.2.0](https://github.com/TimSchoenle/TankoVault/compare/v7.1.3...v7.2.0) (2026-08-13)


### Features

* **scan:** tell a provider's refusal from its answer, and stop re-asking a broken one ([#219](https://github.com/TimSchoenle/TankoVault/issues/219)) ([d57a68d](https://github.com/TimSchoenle/TankoVault/commit/d57a68d8a3742cbdd154bcc1186cb6eaad6acee3))


### Bug Fixes

* **control-plane:** invalidate taste profiles for what an incremental build re-extracts ([#220](https://github.com/TimSchoenle/TankoVault/issues/220)) ([d6184b0](https://github.com/TimSchoenle/TankoVault/commit/d6184b0ee4e1c9b1aef14d55f5913ca75d9d151f))
* **db:** refuse blocked terms as credits, not only as tags ([#217](https://github.com/TimSchoenle/TankoVault/issues/217)) ([bcce6fe](https://github.com/TimSchoenle/TankoVault/commit/bcce6fe25e117f3088418826ed9c1b63d57eb96c))
* **frontend:** hold a single desktop instance so a duplicate launch cannot sign the reader out ([#215](https://github.com/TimSchoenle/TankoVault/issues/215)) ([45d6f46](https://github.com/TimSchoenle/TankoVault/commit/45d6f469686ead47ae1969af84fc1f097aaf2c6d))
* **frontend:** take the tray's events from the event loop, not its channels ([#221](https://github.com/TimSchoenle/TankoVault/issues/221)) ([a5ac916](https://github.com/TimSchoenle/TankoVault/commit/a5ac91604c95ded3d8d4622b0c3f8a9eab6174c1))


### Miscellaneous

* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.1 ([#218](https://github.com/TimSchoenle/TankoVault/issues/218)) ([c033a86](https://github.com/TimSchoenle/TankoVault/commit/c033a868af42e5bd18664f5bfe9e29eab79228a2))

## [7.1.3](https://github.com/TimSchoenle/TankoVault/compare/v7.1.2...v7.1.3) (2026-08-12)


### Bug Fixes

* **solver:** stop reading the cloudflare js-detections beacon as a challenge ([#213](https://github.com/TimSchoenle/TankoVault/issues/213)) ([9f82d23](https://github.com/TimSchoenle/TankoVault/commit/9f82d2318fa2d85065da99ef6560125aa62757a6))

## [7.1.2](https://github.com/TimSchoenle/TankoVault/compare/v7.1.1...v7.1.2) (2026-08-12)


### Performance Improvements

* **db:** keep the reading surfaces index-only and resolve early access once ([#212](https://github.com/TimSchoenle/TankoVault/issues/212)) ([782fe4a](https://github.com/TimSchoenle/TankoVault/commit/782fe4a0af8889f8c76659b3ab1718d55c30a18a))


### Miscellaneous

* **deps:** update taiki-e/install-action action to v2.85.11 ([#209](https://github.com/TimSchoenle/TankoVault/issues/209)) ([44d6627](https://github.com/TimSchoenle/TankoVault/commit/44d6627c87aab0969929f7f324b87c7957dd8794))

## [7.1.1](https://github.com/TimSchoenle/TankoVault/compare/v7.1.0...v7.1.1) (2026-08-12)


### Bug Fixes

* keep whole catalogues, novels and locked chapters out of the reading surfaces ([#208](https://github.com/TimSchoenle/TankoVault/issues/208)) ([f469885](https://github.com/TimSchoenle/TankoVault/commit/f4698859cb04ae5cda4c36a35125be9d6f140af6))

## [7.1.0](https://github.com/TimSchoenle/TankoVault/compare/v7.0.0...v7.1.0) (2026-08-11)


### Features

* **adapters:** drop the comick preset and its adapter ([#206](https://github.com/TimSchoenle/TankoVault/issues/206)) ([3040a2f](https://github.com/TimSchoenle/TankoVault/commit/3040a2f32b860ab0552ea651ff146ff87cadee62))
* **adapters:** onboard thirty sources, and fix the family defaults that silently truncated scans ([#207](https://github.com/TimSchoenle/TankoVault/issues/207)) ([f4b5863](https://github.com/TimSchoenle/TankoVault/commit/f4b5863f76b5bbdbc8144d0cbb9dfff1010ece0e))


### Miscellaneous

* clean up the repository — retire finished docs, drop unused dependencies ([#202](https://github.com/TimSchoenle/TankoVault/issues/202)) ([c73b2a5](https://github.com/TimSchoenle/TankoVault/commit/c73b2a58b49b8daf782962244b80285028e9b6f3))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.19 ([#203](https://github.com/TimSchoenle/TankoVault/issues/203)) ([f00f5c0](https://github.com/TimSchoenle/TankoVault/commit/f00f5c079ee57f5620795cbf1b602b6474e40d24))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.30 ([#204](https://github.com/TimSchoenle/TankoVault/issues/204)) ([6a894fc](https://github.com/TimSchoenle/TankoVault/commit/6a894fc1ac87b84d3d06b91904dd86db37a42b44))

## [7.0.0](https://github.com/TimSchoenle/TankoVault/compare/v6.0.1...v7.0.0) (2026-08-11)


### ⚠ BREAKING CHANGES

* **api-client:** read the nullable schema fields the API actually sends ([#198](https://github.com/TimSchoenle/TankoVault/issues/198))

### Features

* **client:** let the server name the update channel it supports ([#199](https://github.com/TimSchoenle/TankoVault/issues/199)) ([8a1a104](https://github.com/TimSchoenle/TankoVault/commit/8a1a1048ec01f8b477565ee7430ab994a1d35720))


### Bug Fixes

* **api-client:** read the nullable schema fields the API actually sends ([#198](https://github.com/TimSchoenle/TankoVault/issues/198)) ([2a9c00f](https://github.com/TimSchoenle/TankoVault/commit/2a9c00f3dbfb54360193e001d7abeee50abb8926))


### Performance Improvements

* **dedupe:** batch the sweep's writes and split its cadence ([#201](https://github.com/TimSchoenle/TankoVault/issues/201)) ([a17b94a](https://github.com/TimSchoenle/TankoVault/commit/a17b94a1cab47aa1816fcebf7b06727828dcaa9e))

## [6.0.1](https://github.com/TimSchoenle/TankoVault/compare/v6.0.0...v6.0.1) (2026-08-11)


### Bug Fixes

* **domain:** publish the adapter token the API actually sends ([#197](https://github.com/TimSchoenle/TankoVault/issues/197)) ([f0467ff](https://github.com/TimSchoenle/TankoVault/commit/f0467ff1320b883b3f93e906717e34a112686ae3))


### CI

* **build:** warm both compile chains under one cache lineage ([#195](https://github.com/TimSchoenle/TankoVault/issues/195)) ([c50e397](https://github.com/TimSchoenle/TankoVault/commit/c50e397854f1093f44b109c20f013c1327f84cb4))

## [6.0.0](https://github.com/TimSchoenle/TankoVault/compare/v5.0.0...v6.0.0) (2026-08-11)


### ⚠ BREAKING CHANGES

* **providers:** keep built-in presets in step with the build, and let operators break away ([#194](https://github.com/TimSchoenle/TankoVault/issues/194))

### Features

* **providers:** keep built-in presets in step with the build, and let operators break away ([#194](https://github.com/TimSchoenle/TankoVault/issues/194)) ([b536e25](https://github.com/TimSchoenle/TankoVault/commit/b536e2501771baa0d35f2fd4c8b595c3c98da411))


### Bug Fixes

* **service:** accept the private key encodings the mount actually carries ([#192](https://github.com/TimSchoenle/TankoVault/issues/192)) ([f7c25b8](https://github.com/TimSchoenle/TankoVault/commit/f7c25b819b4d8cf9bf7eeb01dc38524b607620ea))

## [5.0.0](https://github.com/TimSchoenle/TankoVault/compare/v4.0.1...v5.0.0) (2026-08-10)


### ⚠ BREAKING CHANGES

* **adapters:** onboard fifteen sources, model paid early access, and fix the catalogue caps that truncated scans ([#186](https://github.com/TimSchoenle/TankoVault/issues/186))
* **config:** move branding and copyright into a [branding] config block ([#190](https://github.com/TimSchoenle/TankoVault/issues/190))

### Features

* **adapters:** onboard fifteen sources, model paid early access, and fix the catalogue caps that truncated scans ([#186](https://github.com/TimSchoenle/TankoVault/issues/186)) ([bdd5326](https://github.com/TimSchoenle/TankoVault/commit/bdd5326dd6eb802d8e795f7cf6cca1a4cbd39ca0))
* **api:** lock the whole deployment behind an account with accounts.required ([#188](https://github.com/TimSchoenle/TankoVault/issues/188)) ([9e393f2](https://github.com/TimSchoenle/TankoVault/commit/9e393f2b5b6cc79049dceb08fa132365c0626605))
* **config:** move branding and copyright into a [branding] config block ([#190](https://github.com/TimSchoenle/TankoVault/issues/190)) ([ac48306](https://github.com/TimSchoenle/TankoVault/commit/ac483061c65f0a80287914d270dbc4868a1ac1bc))


### Bug Fixes

* **service:** give the health probes a plaintext listener under mutual TLS ([#191](https://github.com/TimSchoenle/TankoVault/issues/191)) ([a5bd7a4](https://github.com/TimSchoenle/TankoVault/commit/a5bd7a470b2e1ed2ae0b252f2fff1ffe9aeaaae8))

## [4.0.1](https://github.com/TimSchoenle/TankoVault/compare/v4.0.0...v4.0.1) (2026-08-10)


### Bug Fixes

* **frontend:** follow the series id, take typed input, and page every list by scrolling ([#184](https://github.com/TimSchoenle/TankoVault/issues/184)) ([f0ea9dd](https://github.com/TimSchoenle/TankoVault/commit/f0ea9ddce717d88e34ab1fb65afec2374b666aa0))
* **service:** install a rustls crypto provider before anything builds a TLS config ([#187](https://github.com/TimSchoenle/TankoVault/issues/187)) ([5bc894c](https://github.com/TimSchoenle/TankoVault/commit/5bc894c77f12da2390e75e0dd2f1e1f10ded763b))

## [4.0.0](https://github.com/TimSchoenle/TankoVault/compare/v3.9.0...v4.0.0) (2026-08-10)


### ⚠ BREAKING CHANGES

* **internal:** give every inter-service caller its own identity and type the sync contract ([#183](https://github.com/TimSchoenle/TankoVault/issues/183))

### Features

* **internal:** give every inter-service caller its own identity and type the sync contract ([#183](https://github.com/TimSchoenle/TankoVault/issues/183)) ([84f69f0](https://github.com/TimSchoenle/TankoVault/commit/84f69f08215173357f2e52a206597fe6643c8bb4))


### Miscellaneous

* **deps:** update taiki-e/install-action action to v2.85.10 ([#181](https://github.com/TimSchoenle/TankoVault/issues/181)) ([489abde](https://github.com/TimSchoenle/TankoVault/commit/489abde134be80248059051e8a85c90c2ef70f6d))

## [3.9.0](https://github.com/TimSchoenle/TankoVault/compare/v3.8.0...v3.9.0) (2026-08-10)


### Features

* **frontend:** fix the console's filters and rework search, discovery and the shelf ([#180](https://github.com/TimSchoenle/TankoVault/issues/180)) ([4c9eb55](https://github.com/TimSchoenle/TankoVault/commit/4c9eb5559932599da7a42701f5df1f8934b7bc90))


### Code Refactoring

* **frontend:** extract the design system into a skinnable component kit ([#178](https://github.com/TimSchoenle/TankoVault/issues/178)) ([5511c9c](https://github.com/TimSchoenle/TankoVault/commit/5511c9c125d35a106a52b7d5f1f39aaf1998674f))

## [3.8.0](https://github.com/TimSchoenle/TankoVault/compare/v3.7.0...v3.8.0) (2026-08-10)


### Features

* **auth:** make the step-up prompt a modal that resumes what it interrupted ([#176](https://github.com/TimSchoenle/TankoVault/issues/176)) ([9d78962](https://github.com/TimSchoenle/TankoVault/commit/9d789621ed77909655f74e4a6eda0b4d29bca77f))


### Bug Fixes

* **scan:** unwedge the worker queue and repair dispatch that has drifted from the database ([#175](https://github.com/TimSchoenle/TankoVault/issues/175)) ([0dd2ddf](https://github.com/TimSchoenle/TankoVault/commit/0dd2ddf38425eebbdd261d2791fa6c01b97a2e6c))

## [3.7.0](https://github.com/TimSchoenle/TankoVault/compare/v3.6.2...v3.7.0) (2026-08-10)


### Features

* **scan:** report the stage a run is in and why it is taking that long ([#172](https://github.com/TimSchoenle/TankoVault/issues/172)) ([ecda051](https://github.com/TimSchoenle/TankoVault/commit/ecda0514eb5b5d5a651060caf69db0d6cab06595))


### Dependencies

* **deps:** lock file maintenance ([#173](https://github.com/TimSchoenle/TankoVault/issues/173)) ([9b60a63](https://github.com/TimSchoenle/TankoVault/commit/9b60a6339bfd4ba4affab8e34cd990621155d3e0))

## [3.6.2](https://github.com/TimSchoenle/TankoVault/compare/v3.6.1...v3.6.2) (2026-08-09)


### Bug Fixes

* **frontend:** stop a 304 pairing a stale shell with a fresh policy ([#171](https://github.com/TimSchoenle/TankoVault/issues/171)) ([894ee80](https://github.com/TimSchoenle/TankoVault/commit/894ee80842b9ca6949889309171ad1df754a4745))


### Miscellaneous

* **deps:** update all non-major action updates ([c1bdba6](https://github.com/TimSchoenle/TankoVault/commit/c1bdba654c45f9b0050c28b6f8a7e651455ec353))
* **deps:** update all non-major action updates ([#169](https://github.com/TimSchoenle/TankoVault/issues/169)) ([c1bdba6](https://github.com/TimSchoenle/TankoVault/commit/c1bdba654c45f9b0050c28b6f8a7e651455ec353))

## [3.6.1](https://github.com/TimSchoenle/TankoVault/compare/v3.6.0...v3.6.1) (2026-08-09)


### Bug Fixes

* **control-plane:** coalesce scan runs so one provider cannot clog the queue ([#168](https://github.com/TimSchoenle/TankoVault/issues/168)) ([871276b](https://github.com/TimSchoenle/TankoVault/commit/871276b79c5195f58c5d7e3c6ea2ae8fd761be5b))


### Code Refactoring

* **frontend:** build the csp with csp-shell ([#166](https://github.com/TimSchoenle/TankoVault/issues/166)) ([db6dc3f](https://github.com/TimSchoenle/TankoVault/commit/db6dc3f3c48e47d76f4a2cd979a99b007da54ee5))

## [3.6.0](https://github.com/TimSchoenle/TankoVault/compare/v3.5.1...v3.6.0) (2026-08-09)


### Features

* **console:** make the scan queue's filters real and show what a run is doing ([#164](https://github.com/TimSchoenle/TankoVault/issues/164)) ([e303f1b](https://github.com/TimSchoenle/TankoVault/commit/e303f1b09a5d6bd38afcff99c180c7d77a48063e))


### Bug Fixes

* **deps:** update rust crate testcontainers to 0.28.0 ([#162](https://github.com/TimSchoenle/TankoVault/issues/162)) ([15641ee](https://github.com/TimSchoenle/TankoVault/commit/15641ee913b4dea4b4c1d18963347ac40786a8d0))

## [3.5.1](https://github.com/TimSchoenle/TankoVault/compare/v3.5.0...v3.5.1) (2026-08-08)


### Bug Fixes

* **console:** ask for the second factor instead of reporting a permission error ([#157](https://github.com/TimSchoenle/TankoVault/issues/157)) ([bdf940e](https://github.com/TimSchoenle/TankoVault/commit/bdf940eea6833f58d137a52f60bda8d19d862ce1))


### Code Refactoring

* **config:** replace the in-tree config system with terrace-config ([#158](https://github.com/TimSchoenle/TankoVault/issues/158)) ([97905fb](https://github.com/TimSchoenle/TankoVault/commit/97905fb8269d05fe08343167ea0428eb06f70b7c))

## [3.5.0](https://github.com/TimSchoenle/TankoVault/compare/v3.4.0...v3.5.0) (2026-08-08)


### Features

* **api:** give the super user a stored grant for every capability at startup ([#155](https://github.com/TimSchoenle/TankoVault/issues/155)) ([b998d24](https://github.com/TimSchoenle/TankoVault/commit/b998d2402c73560593057632396f3aabc844fe52))

## [3.4.0](https://github.com/TimSchoenle/TankoVault/compare/v3.3.0...v3.4.0) (2026-08-08)


### Features

* **api:** reconcile the deployment's super user at startup ([#154](https://github.com/TimSchoenle/TankoVault/issues/154)) ([806ff30](https://github.com/TimSchoenle/TankoVault/commit/806ff30f4e18a42393b26f737b3e8db7ff9a3aeb))
* **frontend:** keep the desktop client in the tray, and reopen it after an update ([#150](https://github.com/TimSchoenle/TankoVault/issues/150)) ([69e5ad9](https://github.com/TimSchoenle/TankoVault/commit/69e5ad9fc17a175f036254eedff4e6def3821ddd))


### Bug Fixes

* **frontend:** stop the browser jumping to the top when a screen re-addresses itself ([#153](https://github.com/TimSchoenle/TankoVault/issues/153)) ([282890e](https://github.com/TimSchoenle/TankoVault/commit/282890e214cf755131e105315f7b5ccd51ed9708))


### CI

* **release:** read only cache tags the release warm-up wrote ([#152](https://github.com/TimSchoenle/TankoVault/issues/152)) ([61fa968](https://github.com/TimSchoenle/TankoVault/commit/61fa968cf3d1e76c9d2a57f00f1d92756dfdc29d))

## [3.3.0](https://github.com/TimSchoenle/TankoVault/compare/v3.2.0...v3.3.0) (2026-08-08)


### Features

* **console:** catalogue maintenance — bulk delete, purge, and three console fixes ([#146](https://github.com/TimSchoenle/TankoVault/issues/146)) ([e01bd9d](https://github.com/TimSchoenle/TankoVault/commit/e01bd9db537130697b3364d62ac1436969e24066))
* **frontend:** accept a security key at the confirm-it-is-you prompt ([#148](https://github.com/TimSchoenle/TankoVault/issues/148)) ([8a94d8d](https://github.com/TimSchoenle/TankoVault/commit/8a94d8d0bb6f2f7da6e3e4f44a25a57051d715f5))
* **frontend:** admit cloudflare's edge-injected scripts behind two csp flags ([#149](https://github.com/TimSchoenle/TankoVault/issues/149)) ([f7e06c2](https://github.com/TimSchoenle/TankoVault/commit/f7e06c2af3083d40d4238ef7e8fae4f2403331e3))


### Bug Fixes

* **frontend:** hold the desktop UI back until the window is fitted ([#142](https://github.com/TimSchoenle/TankoVault/issues/142)) ([5adb4d7](https://github.com/TimSchoenle/TankoVault/commit/5adb4d7123e23ef72891eac5637eb0a9c0a8717c))
* **frontend:** size the desktop window from the layout and the OS work area ([#145](https://github.com/TimSchoenle/TankoVault/issues/145)) ([4f6abe1](https://github.com/TimSchoenle/TankoVault/commit/4f6abe1dd3c989ff8ac54ee455c683adc4e015d8))
* **xtask:** exempt git-ignored paths from build-inputs-are-classified ([#147](https://github.com/TimSchoenle/TankoVault/issues/147)) ([4457323](https://github.com/TimSchoenle/TankoVault/commit/4457323397d76e1f7e21e8d9c87458c6debee166))


### Tests

* **domain:** narrow the non-empty-key property to characters folding keeps ([#143](https://github.com/TimSchoenle/TankoVault/issues/143)) ([6b2e9e4](https://github.com/TimSchoenle/TankoVault/commit/6b2e9e4e5cd7430e80354226eae089faf2c93ab1))

## [3.2.0](https://github.com/TimSchoenle/TankoVault/compare/v3.1.0...v3.2.0) (2026-08-08)


### Features

* add 2fa ([#139](https://github.com/TimSchoenle/TankoVault/issues/139)) ([288ace0](https://github.com/TimSchoenle/TankoVault/commit/288ace009fef068d7188d263406d0c95a52cfceb))


### Bug Fixes

* **ci:** split release-please's tagging pass from its pull-request pass ([#140](https://github.com/TimSchoenle/TankoVault/issues/140)) ([785ce01](https://github.com/TimSchoenle/TankoVault/commit/785ce01d2c4df3f9d48ab42ffd8ca2757bf1d0d7))


### Miscellaneous

* **deps:** update rust crate data-encoding to v2.11.1 ([#141](https://github.com/TimSchoenle/TankoVault/issues/141)) ([2049224](https://github.com/TimSchoenle/TankoVault/commit/2049224420294085a5473afd2528afb03f4a2a94))

## [3.1.0](https://github.com/TimSchoenle/TankoVault/compare/v3.0.0...v3.1.0) (2026-08-07)


### Features

* **domain,api:** give the installer's first account a super user grant ([#135](https://github.com/TimSchoenle/TankoVault/issues/135)) ([8416fd4](https://github.com/TimSchoenle/TankoVault/commit/8416fd418bd3d5dcffb303e5c2ea6b9b7663efdd))
* **frontend:** installer options, an in-app autostart switch, and a theme-aware scrollbar ([#136](https://github.com/TimSchoenle/TankoVault/issues/136)) ([76a09e1](https://github.com/TimSchoenle/TankoVault/commit/76a09e1df7b939cd0252d7799e2ba6e6ae8a7c52))
* **frontend:** page discover on a scroll sentinel and address the position ([#137](https://github.com/TimSchoenle/TankoVault/issues/137)) ([ccd7182](https://github.com/TimSchoenle/TankoVault/commit/ccd7182a53d325d9296a442cd5dacfdfe463d64b))


### Bug Fixes

* **deps:** update rust crate sha2 to 0.11 ([#100](https://github.com/TimSchoenle/TankoVault/issues/100)) ([47417a4](https://github.com/TimSchoenle/TankoVault/commit/47417a400b9db7e84b0dd7b05afa0795dde56a8c))

## [3.0.0](https://github.com/TimSchoenle/TankoVault/compare/v2.1.0...v3.0.0) (2026-08-07)


### ⚠ BREAKING CHANGES

* **catalogue,recsys:** gate adult content behind a deployment flag and a per-reader opt-in ([#129](https://github.com/TimSchoenle/TankoVault/issues/129))

### Features

* **api,frontend:** let readers choose which source a series opens on ([#127](https://github.com/TimSchoenle/TankoVault/issues/127)) ([d0e6dd5](https://github.com/TimSchoenle/TankoVault/commit/d0e6dd59de3ac855e63d7363056ea844051483cd))
* **catalogue,recsys:** gate adult content behind a deployment flag and a per-reader opt-in ([#129](https://github.com/TimSchoenle/TankoVault/issues/129)) ([2feeb24](https://github.com/TimSchoenle/TankoVault/commit/2feeb24db5d64d4da24caa0b9324889cd42aff45))
* **frontend:** update the desktop client from the github releases ([#132](https://github.com/TimSchoenle/TankoVault/issues/132)) ([9d22618](https://github.com/TimSchoenle/TankoVault/commit/9d22618aedca620a804a0bf9083a797faf6935bf))


### Bug Fixes

* **ci:** retry the release's by-digest push past GHCR's throttled token ([#133](https://github.com/TimSchoenle/TankoVault/issues/133)) ([4fed264](https://github.com/TimSchoenle/TankoVault/commit/4fed264923e44c34e903ac5aea2bbc736db6f6f5))
* **matching:** stop an alias hit attaching a source to the wrong series ([#131](https://github.com/TimSchoenle/TankoVault/issues/131)) ([6da14d5](https://github.com/TimSchoenle/TankoVault/commit/6da14d53447c6173a4f690e29c20d17f3d25bfa5))

## [2.1.0](https://github.com/TimSchoenle/TankoVault/compare/v2.0.0...v2.1.0) (2026-08-07)


### Features

* **frontend:** keep the desktop refresh credential in the OS keyring ([#121](https://github.com/TimSchoenle/TankoVault/issues/121)) ([3c895ed](https://github.com/TimSchoenle/TankoVault/commit/3c895ed83d1f187b3d7acafa588c600e53414e09))


### Bug Fixes

* **ci:** make the desktop release actually ship ([#124](https://github.com/TimSchoenle/TankoVault/issues/124)) ([906a49f](https://github.com/TimSchoenle/TankoVault/commit/906a49f71d6e16d257ad2b27a4675945c6617cde))
* **ci:** retry the release's registry calls past GHCR throttling ([#128](https://github.com/TimSchoenle/TankoVault/issues/128)) ([7f27c14](https://github.com/TimSchoenle/TankoVault/commit/7f27c145c45f1d47f1251529e14e2369be0f1e28))
* **frontend:** size result grids to the window so a page fills whole rows ([#122](https://github.com/TimSchoenle/TankoVault/issues/122)) ([79e13f9](https://github.com/TimSchoenle/TankoVault/commit/79e13f9793849a7faa56b3afcc10618f81e1d1f2))


### Performance Improvements

* **db:** make the watchlist load in one page's worth of work, and count one source per provider ([#125](https://github.com/TimSchoenle/TankoVault/issues/125)) ([d3011bd](https://github.com/TimSchoenle/TankoVault/commit/d3011bdad8a4e814e750b0d859074007282bbe80))

## [2.0.0](https://github.com/TimSchoenle/TankoVault/compare/v1.5.2...v2.0.0) (2026-08-07)


### ⚠ BREAKING CHANGES

* **notifications:** readable rows, grouping, and preferences that gate delivery ([#117](https://github.com/TimSchoenle/TankoVault/issues/117))

### Features

* **frontend:** build and publish a native desktop client ([#113](https://github.com/TimSchoenle/TankoVault/issues/113)) ([a213bc0](https://github.com/TimSchoenle/TankoVault/commit/a213bc092c5c9c551246bc0b0e33c087d0c1dd8a))
* **matching,sync:** journal every automatic merge and sync decision, and make both revertible ([#120](https://github.com/TimSchoenle/TankoVault/issues/120)) ([789c828](https://github.com/TimSchoenle/TankoVault/commit/789c828a9400e7ceee8560c0b376323817d53ab4))
* **notifications:** readable rows, grouping, and preferences that gate delivery ([#117](https://github.com/TimSchoenle/TankoVault/issues/117)) ([c07ace7](https://github.com/TimSchoenle/TankoVault/commit/c07ace7842074eea5409041a126211c2d9753438))


### Bug Fixes

* **db:** clear the dense indices in their own statement ([#118](https://github.com/TimSchoenle/TankoVault/issues/118)) ([6d47743](https://github.com/TimSchoenle/TankoVault/commit/6d477435a9a85193ef368e85dc6bbe668a7d3f7e))


### CI

* pin SOURCE_DATE_EPOCH to a constant so the build cache hits ([#115](https://github.com/TimSchoenle/TankoVault/issues/115)) ([682585b](https://github.com/TimSchoenle/TankoVault/commit/682585b87102a8d221d3658c9ca1e4aa7ac13a54))


### Miscellaneous

* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.18 ([#119](https://github.com/TimSchoenle/TankoVault/issues/119)) ([bcbbf8c](https://github.com/TimSchoenle/TankoVault/commit/bcbbf8c7febb38dd80b04e3ae59d220f673d8dd1))

## [1.5.2](https://github.com/TimSchoenle/TankoVault/compare/v1.5.1...v1.5.2) (2026-08-07)


### Bug Fixes

* **adapters:** read kunmanga's latest feed from the updates slider ([#114](https://github.com/TimSchoenle/TankoVault/issues/114)) ([3efc407](https://github.com/TimSchoenle/TankoVault/commit/3efc407b51836fdd0b04b3e480c4ed7dc602d47d))


### CI

* stop SOURCE_DATE_EPOCH invalidating every build cache key ([#110](https://github.com/TimSchoenle/TankoVault/issues/110)) ([fa369db](https://github.com/TimSchoenle/TankoVault/commit/fa369db9f656110d3d3bc3eb8e9ed25209399e49))


### Build System

* check out generated artefacts as LF, and make rustfmt emit it ([#111](https://github.com/TimSchoenle/TankoVault/issues/111)) ([e695adb](https://github.com/TimSchoenle/TankoVault/commit/e695adbbebb2a1342c88286ab429baf5053fd3d0))

## [1.5.1](https://github.com/TimSchoenle/TankoVault/compare/v1.5.0...v1.5.1) (2026-08-06)


### Bug Fixes

* **recsys:** stop a dead build holding the claim forever ([#108](https://github.com/TimSchoenle/TankoVault/issues/108)) ([31b6b62](https://github.com/TimSchoenle/TankoVault/commit/31b6b6268356f38796edf0b8abcf9990df9bffa5))

## [1.5.0](https://github.com/TimSchoenle/TankoVault/compare/v1.4.3...v1.5.0) (2026-08-06)


### Features

* **console:** operator console v2 — phases 1–3 ([#106](https://github.com/TimSchoenle/TankoVault/issues/106)) ([b433660](https://github.com/TimSchoenle/TankoVault/commit/b43366091155401d5f3f1a6daee869b19fcea412))


### Miscellaneous

* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.29 ([#104](https://github.com/TimSchoenle/TankoVault/issues/104)) ([8ee2b70](https://github.com/TimSchoenle/TankoVault/commit/8ee2b7032605c4e0a4a5a7126be98387e508d6e9))
* **deps:** update timschoenle/actions/actions/helm/update-chart-version to vactions-helm-update-chart-version-v1.6.1 ([#105](https://github.com/TimSchoenle/TankoVault/issues/105)) ([107d4e0](https://github.com/TimSchoenle/TankoVault/commit/107d4e01ac36001b78755ac69761042320a7e6a0))

## [1.4.3](https://github.com/TimSchoenle/TankoVault/compare/v1.4.2...v1.4.3) (2026-08-06)


### Documentation

* **console:** plan the operator console v2 overhaul ([#102](https://github.com/TimSchoenle/TankoVault/issues/102)) ([f42aa3e](https://github.com/TimSchoenle/TankoVault/commit/f42aa3eec0974004b54d799981e1b2e3533bcb25))

## [1.4.2](https://github.com/TimSchoenle/TankoVault/compare/v1.4.1...v1.4.2) (2026-08-06)


### Miscellaneous

* **deps:** update all non-major action updates (patch) ([#97](https://github.com/TimSchoenle/TankoVault/issues/97)) ([fb5cd40](https://github.com/TimSchoenle/TankoVault/commit/fb5cd402039ee7dc17a00a6b7ac899c0692d2788))
* **deps:** update cargo non-major (patch) ([#99](https://github.com/TimSchoenle/TankoVault/issues/99)) ([e5a643c](https://github.com/TimSchoenle/TankoVault/commit/e5a643c6b808fa1217eec99c1695f2e8dd0acd7b))
* **deps:** update debian:13-slim docker digest to 3a39a05 ([#96](https://github.com/TimSchoenle/TankoVault/issues/96)) ([9575583](https://github.com/TimSchoenle/TankoVault/commit/9575583ea5a1a3c8b15e7f5212a6fd087fe5e60a))

## [1.4.1](https://github.com/TimSchoenle/TankoVault/compare/v1.4.0...v1.4.1) (2026-08-05)


### Bug Fixes

* **recsys:** stop the taste profile 500ing on a reader with a long series ([#92](https://github.com/TimSchoenle/TankoVault/issues/92)) ([bedb6a2](https://github.com/TimSchoenle/TankoVault/commit/bedb6a2d78aac5cf7f95cd30fb825a142e26c0d1))

## [1.4.0](https://github.com/TimSchoenle/TankoVault/compare/v1.3.3...v1.4.0) (2026-08-05)


### Features

* **recsys:** wire every published recommendation surface into the SPA ([#91](https://github.com/TimSchoenle/TankoVault/issues/91)) ([f2e6ab7](https://github.com/TimSchoenle/TankoVault/commit/f2e6ab7559409d80a3e7c31d22de247ba52ee0ee))


### Code Refactoring

* split the six largest source files into cohesive modules ([#89](https://github.com/TimSchoenle/TankoVault/issues/89)) ([53b11b2](https://github.com/TimSchoenle/TankoVault/commit/53b11b2a1d1b42073678a7cc077702f57a339196))

## [1.3.3](https://github.com/TimSchoenle/TankoVault/compare/v1.3.2...v1.3.3) (2026-08-05)


### Bug Fixes

* **metadata:** make the priority config govern both writers, not one ([#87](https://github.com/TimSchoenle/TankoVault/issues/87)) ([8c0d9a3](https://github.com/TimSchoenle/TankoVault/commit/8c0d9a3db0e369bf50d3ce2924c13c82d95d53c1))

## [1.3.2](https://github.com/TimSchoenle/TankoVault/compare/v1.3.1...v1.3.2) (2026-08-05)


### CI

* stop auto-fix rebuilding the world, and bound every apt-get ([#84](https://github.com/TimSchoenle/TankoVault/issues/84)) ([eb68989](https://github.com/TimSchoenle/TankoVault/commit/eb68989832dc2cf4ff81e08b8fa9dd26203e7b51))
* strip the newline that made every cosign signature fail ([#86](https://github.com/TimSchoenle/TankoVault/issues/86)) ([bcc4a7d](https://github.com/TimSchoenle/TankoVault/commit/bcc4a7d0d9d0e2e1268a0eabf7940305a6c9b2af))

## [1.3.1](https://github.com/TimSchoenle/TankoVault/compare/v1.3.0...v1.3.1) (2026-08-05)


### CI

* cut the release critical path and fix keyless signing ([#82](https://github.com/TimSchoenle/TankoVault/issues/82)) ([dd79d2a](https://github.com/TimSchoenle/TankoVault/commit/dd79d2a2b7973277ceb368060cd6f67d64086c91))

## [1.3.0](https://github.com/TimSchoenle/TankoVault/compare/v1.2.2...v1.3.0) (2026-08-05)


### Features

* **recsys:** the suggestion-system design, pgvector, and a guard on merges ([#72](https://github.com/TimSchoenle/TankoVault/issues/72)) ([5d8eaf4](https://github.com/TimSchoenle/TankoVault/commit/5d8eaf400d4b8663e483b5d020937cd5d051b846))


### Performance Improvements

* **dashboard:** read only the unread tail, and stop Postgres running on defaults ([#78](https://github.com/TimSchoenle/TankoVault/issues/78)) ([cebc25d](https://github.com/TimSchoenle/TankoVault/commit/cebc25d5ad42889806e81e994e73aa2bcc1ba147))


### CI

* fold every auto-fix workflow into one job and one commit ([#80](https://github.com/TimSchoenle/TankoVault/issues/80)) ([52516ec](https://github.com/TimSchoenle/TankoVault/commit/52516ec927bda41542f1f3c66470eaacbc80e374))


### Miscellaneous

* **deps:** update redis:8-alpine docker digest to 978f0e0 ([#77](https://github.com/TimSchoenle/TankoVault/issues/77)) ([432e966](https://github.com/TimSchoenle/TankoVault/commit/432e96633c913a62bc76dc48e316c0296436bcca))
* **deps:** update taiki-e/install-action action to v2.85.7 ([#79](https://github.com/TimSchoenle/TankoVault/issues/79)) ([5edef72](https://github.com/TimSchoenle/TankoVault/commit/5edef72b0a18238519cc134e04a4c8b48d70a3ca))
* **deps:** update zizmorcore/zizmor-action action to v0.6.2 ([#75](https://github.com/TimSchoenle/TankoVault/issues/75)) ([e3b2b77](https://github.com/TimSchoenle/TankoVault/commit/e3b2b77e5d3fa100ba6fdb0bbdb9b06bb8e264da))

## [1.2.2](https://github.com/TimSchoenle/TankoVault/compare/v1.2.1...v1.2.2) (2026-08-04)


### Bug Fixes

* **ci:** sync the 1.2.1 generated artefacts and stop the release PR losing its own fixups ([#73](https://github.com/TimSchoenle/TankoVault/issues/73)) ([82322ab](https://github.com/TimSchoenle/TankoVault/commit/82322ab65538a7d9833162cc379d3737504a3dd7))

## [1.2.1](https://github.com/TimSchoenle/TankoVault/compare/v1.2.0...v1.2.1) (2026-08-04)


### Performance Improvements

* take the console rollups off the request path, stop scoring trigram candidates row by row, and fix a batch-aborting chapter upsert ([#69](https://github.com/TimSchoenle/TankoVault/issues/69)) ([231d644](https://github.com/TimSchoenle/TankoVault/commit/231d6442b46d2c4ac96833700f9c2e243afa0505))


### Miscellaneous

* **deps:** update taiki-e/install-action action to v2.85.6 ([#71](https://github.com/TimSchoenle/TankoVault/issues/71)) ([e86c2f0](https://github.com/TimSchoenle/TankoVault/commit/e86c2f05e4183484b0b9c23665616180d388214d))

## [1.2.0](https://github.com/TimSchoenle/TankoVault/compare/v1.1.1...v1.2.0) (2026-08-04)


### Features

* layout at scale, a bottom tab bar, and operator-published legal documents ([#68](https://github.com/TimSchoenle/TankoVault/issues/68)) ([43837ad](https://github.com/TimSchoenle/TankoVault/commit/43837ad749a3530d9b77b495b417cd885649ce3d))
* **observability:** a described metric catalogue, 23 new metrics, and a gate on both ([#66](https://github.com/TimSchoenle/TankoVault/issues/66)) ([7838410](https://github.com/TimSchoenle/TankoVault/commit/7838410bb62986d6102db312847b1fe6a0229b87))

## [1.1.1](https://github.com/TimSchoenle/TankoVault/compare/v1.1.0...v1.1.1) (2026-08-04)


### Bug Fixes

* **frontend:** per-page titles, background fill past the fold, no AniList pill — and page the notifications inbox ([#62](https://github.com/TimSchoenle/TankoVault/issues/62)) ([ec32688](https://github.com/TimSchoenle/TankoVault/commit/ec326889d9542d99231f515b348c7d51f0123a90))


### Miscellaneous

* **deps:** update timschoenle/actions/actions/common/commit-changes to vactions-common-commit-changes-v1.3.0 ([#64](https://github.com/TimSchoenle/TankoVault/issues/64)) ([dbacb87](https://github.com/TimSchoenle/TankoVault/commit/dbacb87069021fb5f97b324007a8cfbe6a00bca6))
* **deps:** update timschoenle/actions/actions/rust/auto-format to vactions-rust-auto-format-v1.1.9 ([#63](https://github.com/TimSchoenle/TankoVault/issues/63)) ([c20efd0](https://github.com/TimSchoenle/TankoVault/commit/c20efd0e1101a684d283058201f95a892fbeccf6))

## [1.1.0](https://github.com/TimSchoenle/TankoVault/compare/v1.0.0...v1.1.0) (2026-08-04)


### Features

* **ci:** publish only the images a release changed ([#61](https://github.com/TimSchoenle/TankoVault/issues/61)) ([4f3d4df](https://github.com/TimSchoenle/TankoVault/commit/4f3d4dffb61d2e807bbfd9634e9f691731ae2b38))


### Bug Fixes

* restore a green CI on main after the 1.0.0 release ([#57](https://github.com/TimSchoenle/TankoVault/issues/57)) ([f74446e](https://github.com/TimSchoenle/TankoVault/commit/f74446e843b7b2d9ae6fb89a2024a4d5683eebaa))
* VACUUM the plan fixture so GIN costs stop racing autovacuum ([#60](https://github.com/TimSchoenle/TankoVault/issues/60)) ([cc3c6ae](https://github.com/TimSchoenle/TankoVault/commit/cc3c6ae1fa5f96c360df6b4d3c6549c1c935d1fd))


### CI

* move the layer cache to GHCR and group the Rust caches ([#59](https://github.com/TimSchoenle/TankoVault/issues/59)) ([36d6972](https://github.com/TimSchoenle/TankoVault/commit/36d6972ff1194498fc20ef0ff779af371d3dc661))

## [1.0.0](https://github.com/TimSchoenle/TankoVault/compare/v0.4.1...v1.0.0) (2026-08-03)


### ⚠ BREAKING CHANGES

* replace FlareSolverr with TRAWL as the solver back-end ([#55](https://github.com/TimSchoenle/TankoVault/issues/55))

### Features

* replace FlareSolverr with TRAWL as the solver back-end ([#55](https://github.com/TimSchoenle/TankoVault/issues/55)) ([646cd03](https://github.com/TimSchoenle/TankoVault/commit/646cd03309639ec19f43ebd1a601cf9e1a6fa98f))


### Performance Improvements

* improve slow SQL peformance ([c0c05d5](https://github.com/TimSchoenle/TankoVault/commit/c0c05d5d4d802c34d662b6300bf002f799239f9f))


### Tests

* add sql runtime cost tests ([9b66ce1](https://github.com/TimSchoenle/TankoVault/commit/9b66ce1d554e2511c1c84e7c2f3fac645ef0d953))


### CI

* propose the chart bump after a release publishes ([#54](https://github.com/TimSchoenle/TankoVault/issues/54)) ([e33bbc1](https://github.com/TimSchoenle/TankoVault/commit/e33bbc10a9f0129d9bad1e21a14b910da590166c))


### Miscellaneous

* **deps:** update actions/download-artifact action to v8 ([#40](https://github.com/TimSchoenle/TankoVault/issues/40)) ([70c0d6a](https://github.com/TimSchoenle/TankoVault/commit/70c0d6a6ff3d0e376ea1fb1a3406f6c7bee61812))
* **deps:** update actions/download-artifact action to v8 ([#56](https://github.com/TimSchoenle/TankoVault/issues/56)) ([17e3482](https://github.com/TimSchoenle/TankoVault/commit/17e3482bc07c57b3d74c373e95fda7d51a464ed9))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-auto-approve-renovate.yaml to vworkflows-maintenance-auto-approve-renovate-v1.4.17 ([#48](https://github.com/TimSchoenle/TankoVault/issues/48)) ([610b2c6](https://github.com/TimSchoenle/TankoVault/commit/610b2c694d8fb7635ced01cad69898bffee72559))
* **deps:** update timschoenle/actions/.github/workflows/maintenance-timed-auto-pr-approve.yaml to vworkflows-maintenance-timed-auto-pr-approve-v1.2.28 ([#53](https://github.com/TimSchoenle/TankoVault/issues/53)) ([a4d2b8b](https://github.com/TimSchoenle/TankoVault/commit/a4d2b8b0c2739d7c238e8a881f9f68f2285b1b7f))


### Dependencies

* **deps:** lock file maintenance ([#49](https://github.com/TimSchoenle/TankoVault/issues/49)) ([6ce45cf](https://github.com/TimSchoenle/TankoVault/commit/6ce45cf111880cbcca54b3b79e66f40ad4fed719))

## [0.4.1](https://github.com/TimSchoenle/TankoVault/compare/v0.4.0...v0.4.1) (2026-08-02)


### Bug Fixes

* config symlink handling and test ([085f8d7](https://github.com/TimSchoenle/TankoVault/commit/085f8d7222f14e51bf1418ae971997d148bcdcfc))


### Miscellaneous

* cleanup ([8008e67](https://github.com/TimSchoenle/TankoVault/commit/8008e679126fc2c3794f257ffd82a5823b2b264d))

## [0.4.0](https://github.com/TimSchoenle/TankoVault/compare/v0.3.2...v0.4.0) (2026-08-02)


### Features

* add chapter adapter outlier detection ([9cc7560](https://github.com/TimSchoenle/TankoVault/commit/9cc7560395ab2f1f9cdd78c2832aec8603e868dc))


### CI

* fix GHCR publish ([a442379](https://github.com/TimSchoenle/TankoVault/commit/a442379ec15a5647741d122c91ad4f00932ca784))
* improve container caching & build times ([d988948](https://github.com/TimSchoenle/TankoVault/commit/d98894801d04571f83b543d7a18133ec6c88e5cd))

## [0.3.2](https://github.com/TimSchoenle/TankoVault/compare/v0.3.1...v0.3.2) (2026-08-02)


### Bug Fixes

* dockerhub release ([9a774dc](https://github.com/TimSchoenle/TankoVault/commit/9a774dc24c556e3a0502d2640527b4db3fa83047))

## [0.3.1](https://github.com/TimSchoenle/TankoVault/compare/v0.3.0...v0.3.1) (2026-08-02)


### Bug Fixes

* GHCR release ([c126e22](https://github.com/TimSchoenle/TankoVault/commit/c126e22e4ff445187e50a1a5ff3f6f9017b5253c))

## [0.3.0](https://github.com/TimSchoenle/TankoVault/compare/v0.2.1...v0.3.0) (2026-08-02)


### Features

* add file-backed configuration layers ([31cd512](https://github.com/TimSchoenle/TankoVault/commit/31cd5127731720c7ffeb85f5ab9669a2ba16b5fd))


### CI

* fix failing container structure tests ([30b857e](https://github.com/TimSchoenle/TankoVault/commit/30b857efdbfc2a39e37e980b983562620db2fe71))


### Build System

* add license ([c1db408](https://github.com/TimSchoenle/TankoVault/commit/c1db4086f2affbf56e20540ce13ec125257135ae))
* ship with third party licenses ([d5ce20b](https://github.com/TimSchoenle/TankoVault/commit/d5ce20b6db95434b76a672a4957ae7dc4cfb38de))

## [0.2.1](https://github.com/TimSchoenle/TankoVault/compare/v0.2.0...v0.2.1) (2026-08-02)


### Bug Fixes

* release please not triggering release ([6abbebf](https://github.com/TimSchoenle/TankoVault/commit/6abbebfc089294a569521ffd11ac82dc30ac11b3))


### CI

* remove latest docker target ([7e7696d](https://github.com/TimSchoenle/TankoVault/commit/7e7696d3e69af122533923ceec018ee9de555e74))


### Miscellaneous

* lockfile update ([8f6efc6](https://github.com/TimSchoenle/TankoVault/commit/8f6efc62fe8dae73f5ca57f7c2d4ea5ec658c4d0))

## [0.2.0](https://github.com/TimSchoenle/TankoVault/compare/v0.1.0...v0.2.0) (2026-08-02)


### Features

* add anilist meta enrincher ([#3](https://github.com/TimSchoenle/TankoVault/issues/3)) ([39346df](https://github.com/TimSchoenle/TankoVault/commit/39346df2fdc24882c4636efd9c687d04e4092dff))
* add independent read history tracking feature ([#2](https://github.com/TimSchoenle/TankoVault/issues/2)) ([002f9a6](https://github.com/TimSchoenle/TankoVault/commit/002f9a642c4c670ee20cc8c0a403520a97ac2c4e))
* add passkey support ([7dbd7c7](https://github.com/TimSchoenle/TankoVault/commit/7dbd7c7f86f0e8a7ce0b7ac05f7e91e6221efe32))
* add prototype ([09a7c06](https://github.com/TimSchoenle/TankoVault/commit/09a7c0665cb196d8ee166d2b3ad1fcb9262c04c0))
* **Email:** add proper email features ([#5](https://github.com/TimSchoenle/TankoVault/issues/5)) ([c0c0dce](https://github.com/TimSchoenle/TankoVault/commit/c0c0dced3e3c1b6d40eb9ae7133919bdfa0211e1))
* **Frontend:** improve anilink syncing ([e4e5719](https://github.com/TimSchoenle/TankoVault/commit/e4e5719fa9a48c1c5e58a923fe23b83eb1a157c6))
* **Frontend:** start implementing anilist sync feature ([b6e35a1](https://github.com/TimSchoenle/TankoVault/commit/b6e35a130e2bd1d50f452440ccdc07edfcb01be2))
* improve crawler through wreq ([c879cd0](https://github.com/TimSchoenle/TankoVault/commit/c879cd04ba1c68140bb7253580c279f4261f1b91))
* smart merge duplicated entries from the same adapter ([e68fef5](https://github.com/TimSchoenle/TankoVault/commit/e68fef5307948367b96d6519ff3953cc9e1b888f))


### Bug Fixes

* **Adapter:** kunmanga missing entries ([f3750e8](https://github.com/TimSchoenle/TankoVault/commit/f3750e84371f9fc5edd944d14fbc7550e4391623))
* **Adapters:** mandara full scan detection ([f75adfa](https://github.com/TimSchoenle/TankoVault/commit/f75adfa445264ad7b46242c7dc89f3f06aaafda1))
* **Auth:** invalid season token invalidation ([b409dbb](https://github.com/TimSchoenle/TankoVault/commit/b409dbbf001ba7fdda1464d05e49fa4e207ece96))
* ci failures ([4aaecbb](https://github.com/TimSchoenle/TankoVault/commit/4aaecbb9ae6a346fda4da61053145c99ff5c779e))
* correctly calculate new chapters ([72908dd](https://github.com/TimSchoenle/TankoVault/commit/72908ddb8d0fbe6bf1e71ccdd417f38f7785ee0c))
* **deps:** update cargo non-major (minor) ([#26](https://github.com/TimSchoenle/TankoVault/issues/26)) ([bcaae5c](https://github.com/TimSchoenle/TankoVault/commit/bcaae5c6dae3ba75224eaf015056a296f082ce62))
* **deps:** update rust crate jsonwebtoken to v11 ([#31](https://github.com/TimSchoenle/TankoVault/issues/31)) ([0e2f22b](https://github.com/TimSchoenle/TankoVault/commit/0e2f22b8c857942d5041a29b9a10aec951248e70))
* display re-name not working ([20f02bb](https://github.com/TimSchoenle/TankoVault/commit/20f02bb36abe4f8871cb077e78d17939446c7270))
* **Frontend:** chapter tracking bar not updating ([6290c9e](https://github.com/TimSchoenle/TankoVault/commit/6290c9ebe568beb1fbb0c92173ebbd0d1a221ff0))
* **Frontend:** fix load behaviour on first load ([e841063](https://github.com/TimSchoenle/TankoVault/commit/e84106380a21f0cf923f163bbc662a574677c1ed))
* **Frontend:** passkey login ([722fbc1](https://github.com/TimSchoenle/TankoVault/commit/722fbc143dc854206a6d68954110e1250b2e0455))
* **Frontend:** refresh access tokens ([68a9762](https://github.com/TimSchoenle/TankoVault/commit/68a9762bc2523679f91d419419ea017e73c0a6af))
* **Frontend:** wasm filename ([d25ba71](https://github.com/TimSchoenle/TankoVault/commit/d25ba7145402803c86415b8c3187fbf83e2a8911))
* merge system ([15b7053](https://github.com/TimSchoenle/TankoVault/commit/15b70535ba5fd29325c353ac1eb976dc25f7f798))
* new dependencies ([0571768](https://github.com/TimSchoenle/TankoVault/commit/05717689980379e4c6a35c8d00fb06a7ae4c1188))
* security flags ([#41](https://github.com/TimSchoenle/TankoVault/issues/41)) ([e0c7bfc](https://github.com/TimSchoenle/TankoVault/commit/e0c7bfc7d3b842051ddafde89a5527dfc31c6575))
* source scanners not finding all entries ([ace94eb](https://github.com/TimSchoenle/TankoVault/commit/ace94eb882cc28f671f026fb2d79aeac31093b83))
* sync operations on sup parts ([d0be8a7](https://github.com/TimSchoenle/TankoVault/commit/d0be8a72075f315005fccd0869869446433c7a36))
* **Sync:** anilist same source duplication issue ([cd800c8](https://github.com/TimSchoenle/TankoVault/commit/cd800c852c70382df6cd759c8566dbf55bf3ee1d))
* **Sync:** correctly mark whole chapters when marking parts ([b031eb1](https://github.com/TimSchoenle/TankoVault/commit/b031eb17e84c701e8c4558ced1528d7c91f7726f))
* weaken frontend nginx CSP to fix wasm frontend ([3d798e6](https://github.com/TimSchoenle/TankoVault/commit/3d798e69553951f113d6186bb25f90e68504f6ef))
* **Worker:** increase max page default value ([abd56bb](https://github.com/TimSchoenle/TankoVault/commit/abd56bbd422b4169a6275fe3f87f69e93fcb6493))


### Documentation

* add raw frontend design document ([488146a](https://github.com/TimSchoenle/TankoVault/commit/488146a67d2266fdd251c729e223391708c8ce4b))
* add simple readme ([ca02fc1](https://github.com/TimSchoenle/TankoVault/commit/ca02fc1b46a13b1e2ee3048630ee8640c1a98e0e))
* **Frontend:** add detailed implementation plan ([9d48e28](https://github.com/TimSchoenle/TankoVault/commit/9d48e28e251d4a85bf0bf41be578565c30c06a18))
* reduce AI gates ([d1835ae](https://github.com/TimSchoenle/TankoVault/commit/d1835aeb2c3dcc8dac6ab9e8eb76717d6de25c7d))
* simplify comments ([1a0ac95](https://github.com/TimSchoenle/TankoVault/commit/1a0ac956f7f88e385b0d81fa6792e7f7ae80eb68))


### Code Refactoring

* add metric endpoints to all services ([dc3e245](https://github.com/TimSchoenle/TankoVault/commit/dc3e245bbb37abb0eb995a3ab14a95ae982789f9))
* add paswword pepper ([4dd4077](https://github.com/TimSchoenle/TankoVault/commit/4dd40778b0a8de5312ff65aef63a060a95baaec6))
* add secrecy to harden security ([35d661c](https://github.com/TimSchoenle/TankoVault/commit/35d661c6e4c4e4d5c204cd6f7fdf1cb96a8a5c39))
* audit based cleanup ([#7](https://github.com/TimSchoenle/TankoVault/issues/7)) ([701a7cb](https://github.com/TimSchoenle/TankoVault/commit/701a7cb71d756684fb6c3385d6125a39d807c429))
* correctly include authors, descriptions and tags ([16c322b](https://github.com/TimSchoenle/TankoVault/commit/16c322b1e2f9f6a09d935507e9afb578588776d0))
* enable sql compiletime verification ([f972873](https://github.com/TimSchoenle/TankoVault/commit/f972873c105005bb6be35bc900ee227c75af8ba8))
* **Frontend:** add propper i18n message support ([f7a138d](https://github.com/TimSchoenle/TankoVault/commit/f7a138d189ad03a494c0568ccddda64ae1c0f260))
* **Frontend:** correctly indicate chapter parts ([bb3a776](https://github.com/TimSchoenle/TankoVault/commit/bb3a776cc823385ac69b5bcd8965647ae3e8ae22))
* **Frontend:** implement most frontend changes ([affed5e](https://github.com/TimSchoenle/TankoVault/commit/affed5eccab8e5e9b1187205ad7313ec4facb8b5))
* **Frontend:** modularize components ([88da866](https://github.com/TimSchoenle/TankoVault/commit/88da8664f80438c3fcc883e2ee753ee54c30d6d8))
* **Frontend:** rework watchlist ([6081695](https://github.com/TimSchoenle/TankoVault/commit/6081695bdc108213f48c423340125e19a96d03b1))
* implement a fair priority queue ([6389680](https://github.com/TimSchoenle/TankoVault/commit/6389680f4a9935192ed41741c67cb92e8e19eeca))
* improve adapter error handeling ([1fa3048](https://github.com/TimSchoenle/TankoVault/commit/1fa3048ea175d3fb908c26063fc45876fcfeb2ab))
* improve anilist metadata sync ([4cb132f](https://github.com/TimSchoenle/TankoVault/commit/4cb132fc1713c44a1f95e3802123cb44ea33a6ce))
* improve anilist sync behaviour ([60e340b](https://github.com/TimSchoenle/TankoVault/commit/60e340bfde475e804b643a0f2f68eb4bd2401be4))
* improve anilist sync matcher ([06590c7](https://github.com/TimSchoenle/TankoVault/commit/06590c7e356ff1bb3f73fb6b150593907e56606b))
* improve continue reading section ([fcb1632](https://github.com/TimSchoenle/TankoVault/commit/fcb16326ba162e1c004734909732dcd07c01624e))
* improve merge dedupe feature ([a562d42](https://github.com/TimSchoenle/TankoVault/commit/a562d42eeed6824af90dd15979a0866153c00002))
* migrate all rust based docker builds to use scratch runtimes ([33d4649](https://github.com/TimSchoenle/TankoVault/commit/33d46492a6061ea62953b4a591dd0f6c558b0cc8))
* migrate away from nginx to minimal axum server ([01ed204](https://github.com/TimSchoenle/TankoVault/commit/01ed204ae1ed1c74b489bc9717d1938760ce6044))
* migrate to postgres 19 ([851d275](https://github.com/TimSchoenle/TankoVault/commit/851d27530480635439067fc6336916e25814e572))
* migrate to propper OpenAPI definitions and generation ([#4](https://github.com/TimSchoenle/TankoVault/issues/4)) ([081f407](https://github.com/TimSchoenle/TankoVault/commit/081f407b068f75a574d435609b3ba14138195acd))
* re-design chapter overview and console view ([9bae1b6](https://github.com/TimSchoenle/TankoVault/commit/9bae1b6bca9ec70e280d01f077c22896e63d0935))
* rework frontend ([62820c1](https://github.com/TimSchoenle/TankoVault/commit/62820c19c3ddcc2c07ea49b160907679309f3493))
* standardize backend ([#6](https://github.com/TimSchoenle/TankoVault/issues/6)) ([fcbb9eb](https://github.com/TimSchoenle/TankoVault/commit/fcbb9eb145faecba718c453af1448e72d3825024))


### Tests

* add more access integration checks ([8df8a2c](https://github.com/TimSchoenle/TankoVault/commit/8df8a2cc40a23d49f44df94e06c476eef4dfea8f))


### CI

* add docker cst rules ([a6c7638](https://github.com/TimSchoenle/TankoVault/commit/a6c76384c7960b8aee5815f9a16a6574027c4bef))
* add release logics ([8ecfe0a](https://github.com/TimSchoenle/TankoVault/commit/8ecfe0ab5b5c2a464a888350fee328bfe55dd6f4))
* improve ([35b4c75](https://github.com/TimSchoenle/TankoVault/commit/35b4c756d6cc917b803e7f40cc93f75977feec35))
* remove dependabot ([129b04a](https://github.com/TimSchoenle/TankoVault/commit/129b04ae9d6b6dd9368ec2ac3ec13223253bf0b0))


### Build System

* fix missing libstdc dependency in docker builds ([e3a260f](https://github.com/TimSchoenle/TankoVault/commit/e3a260f7fd1f73ff2e044c3eb031b9a9e16bd144))
* improve docker caching ([6895b2f](https://github.com/TimSchoenle/TankoVault/commit/6895b2fe0d5e3ed13e63aef041ef6946c85c3eda))
* improve docker container release setup ([c9f0c68](https://github.com/TimSchoenle/TankoVault/commit/c9f0c68ccc08f6729cb9e73a1a68db3d7440d288))
* merge all standalone docker build ([cd385a9](https://github.com/TimSchoenle/TankoVault/commit/cd385a997a9770cddeb03642a4eb9ae273d53c6c))
* update flaresolverr image to v3.5.0 ([998ec3b](https://github.com/TimSchoenle/TankoVault/commit/998ec3bb698250558f536d639a408e38eff95e27))


### Miscellaneous

* **deps:** pin dependencies ([#18](https://github.com/TimSchoenle/TankoVault/issues/18)) ([bb6b42b](https://github.com/TimSchoenle/TankoVault/commit/bb6b42b87a449953d68955f079cf27a9a2e3da1e))
* **deps:** update actions/download-artifact digest to 018cc2c ([#39](https://github.com/TimSchoenle/TankoVault/issues/39)) ([6c0b2e7](https://github.com/TimSchoenle/TankoVault/commit/6c0b2e7247c4cd3f2fca4a6926fc1a5fc6627282))
* **deps:** update cargo non-major (patch) ([#19](https://github.com/TimSchoenle/TankoVault/issues/19)) ([e3128c8](https://github.com/TimSchoenle/TankoVault/commit/e3128c86d2f72f75197fae9877bff76550b5ea81))
* **deps:** update debian docker tag to v13 ([#27](https://github.com/TimSchoenle/TankoVault/issues/27)) ([22d9e48](https://github.com/TimSchoenle/TankoVault/commit/22d9e4890a890d32e3cdfb8986bad47f96f5d0f1))
* **deps:** update dependency node to v24 ([#28](https://github.com/TimSchoenle/TankoVault/issues/28)) ([00aecba](https://github.com/TimSchoenle/TankoVault/commit/00aecbabdfae7cb19a9afa7e94a4155c3f92e162))
* **deps:** update grafana/grafana docker tag to v11.6.16 ([#21](https://github.com/TimSchoenle/TankoVault/issues/21)) ([a48b4c0](https://github.com/TimSchoenle/TankoVault/commit/a48b4c019a04045be9fd4f31f4968046a69bb499))
* **deps:** update grafana/grafana docker tag to v13 ([#29](https://github.com/TimSchoenle/TankoVault/issues/29)) ([f1d963e](https://github.com/TimSchoenle/TankoVault/commit/f1d963ef8d3ae201c60f50bc2e0950ce7e796b7e))
* **deps:** update natsio/prometheus-nats-exporter docker tag to v0.20.1 ([#23](https://github.com/TimSchoenle/TankoVault/issues/23)) ([e6fe21b](https://github.com/TimSchoenle/TankoVault/commit/e6fe21b6f9acb734a52a5a967b66afdbac69bc60))
* **deps:** update postgres docker tag to v18 ([#37](https://github.com/TimSchoenle/TankoVault/issues/37)) ([f22cba0](https://github.com/TimSchoenle/TankoVault/commit/f22cba01285a20ad28d97ff801ef15e48fb53752))
* **deps:** update prom/blackbox-exporter docker tag to v0.28.0 ([#24](https://github.com/TimSchoenle/TankoVault/issues/24)) ([63544c3](https://github.com/TimSchoenle/TankoVault/commit/63544c3ea540e2850a09bb735a39e6f11bcff0e1))
* **deps:** update prom/prometheus docker tag to v3.13.1 ([#25](https://github.com/TimSchoenle/TankoVault/issues/25)) ([69aaa5a](https://github.com/TimSchoenle/TankoVault/commit/69aaa5af4fa06f69581b768c16b69432cf551a9e))
* **deps:** update prom/prometheus docker tag to v3.13.2 ([#35](https://github.com/TimSchoenle/TankoVault/issues/35)) ([f547d13](https://github.com/TimSchoenle/TankoVault/commit/f547d130cf623286ab31c3a6ca29ed8c55d4b220))
* **deps:** update prom/prometheus docker tag to v3.5.5 ([#22](https://github.com/TimSchoenle/TankoVault/issues/22)) ([9f074a9](https://github.com/TimSchoenle/TankoVault/commit/9f074a9ad24f23aea90ee2d55782e39817265f61))
* **deps:** update redis docker tag to v8 ([#34](https://github.com/TimSchoenle/TankoVault/issues/34)) ([ed20e85](https://github.com/TimSchoenle/TankoVault/commit/ed20e855839778ad559b8815f69e993e958c517d))
* **deps:** update rust crate dioxus to v0.7.10 ([#36](https://github.com/TimSchoenle/TankoVault/issues/36)) ([7b3cca0](https://github.com/TimSchoenle/TankoVault/commit/7b3cca07c7e33f1bcece1cba3e825cb1e838d328))
* **deps:** update rust crate syn to v3 ([#30](https://github.com/TimSchoenle/TankoVault/issues/30)) ([4d84e74](https://github.com/TimSchoenle/TankoVault/commit/4d84e7462f0bb0a6da6bdbdd1449185a59f59e14))
* **deps:** update rust crate syn to v3.0.3 ([#33](https://github.com/TimSchoenle/TankoVault/issues/33)) ([6ba513c](https://github.com/TimSchoenle/TankoVault/commit/6ba513c090799963457eda7a38c623d2d1602d94))
* update wreq to remove GPL-3.0 licence ([3fdee96](https://github.com/TimSchoenle/TankoVault/commit/3fdee96dd05154daefd2254cc0e43a047de84914))


### Dependencies

* **deps:** lock file maintenance ([#32](https://github.com/TimSchoenle/TankoVault/issues/32)) ([0584614](https://github.com/TimSchoenle/TankoVault/commit/0584614a0e6c384b495615ca3fe1f75b78f384b6))

## [Unreleased]

### Security

- Refresh cookies use the `__Host-` prefix and are `Secure` by default; the local-HTTP opt-out
  keeps the old name and path, so flipping it signs everyone out once.
- `GET /v1/me/stream` takes a single-use 30-second ticket instead of an access token in the
  query string, and re-checks account suspension on every reconnect. Live notifications had in
  fact **never worked** — the client sent `?token=` while the handler read `?access_token=`.
- The internal tier (`sync`, `control-plane`, `render`, `challenge-solver`) requires
  `X-Internal-Token`, and only `frontend` publishes a host port.
- Account enumeration closed on login, password reset and confirmation resend; email changes
  require the current password and revoke every session.
- **Every lookup by email or username was case-sensitive** despite the columns being `citext` —
  a total, silent lockout for anyone whose casing differed. Fixed at all four comparison sites.

### Added

- **A full release pipeline, driven by release-please.** Conventional commits maintain a release
  pull request; merging it tags the repository and publishes all nine service images as
  `linux/amd64` + `linux/arm64` manifest lists to **Docker Hub and GHCR**, each signed with
  cosign keyless and carrying an SPDX SBOM attestation. Replaces the tag-triggered, GHCR-only,
  amd64-only `release.yml`, which is deleted — keeping both would have double-built every
  release, since release-please pushes the tag the old workflow triggered on.
  [`docs/RELEASING.md`](docs/RELEASING.md) covers the flow, the required secrets and the two
  decisions that are still a human's.
  - `release-type: simple`, not `rust`, and the reason is written down in three places because
    it is the thing most likely to be "corrected": the Rust strategy rewrites `[package]
    version` in the root manifest and every member, but this workspace is a *virtual* manifest
    whose 26 members all inherit `version.workspace = true`. `rust` would rewrite 26 members
    into literal versions and leave the actual source of truth at `0.1.0`.
  - `update-lockfile.yaml` syncs `Cargo.lock` on every pull request and is load-bearing rather
    than a convenience: the version bump changes every member's recorded version, and a stale
    lockfile fails every `--locked` build in the repository — which would leave the release PR
    permanently red on a problem it created itself.
  - Publishing stays behind `ALLOW_IMAGE_PUBLISH`. The blocker is no longer a dependency licence
    (`OP-6` is resolved) but the absent `LICENSE` file. *(Both resolved since; the gate is gone.)*
- **Passkeys (`WebAuthn`), end to end.** A passkey is a first-class credential alongside the
  password: register one from Account → Security, then sign in with no identifier and no
  password at all (discoverable credentials, `UserVerificationPolicy::Required`, so it is two
  factors in one gesture). Keys can be named, renamed and revoked, and show when they were last
  used. Behind `accounts.passkeys`, which gates the sign-in ceremony and the management surface
  together — leaving one half reachable would mean a live credential its owner cannot revoke.
  Needs `TANKOVAULT_AUTH__WEBAUTHN_ORIGIN` (falls back to `TANKOVAULT_EMAIL__BASE_URL`); an
  unconfigured deployment answers `503` rather than `404`, so a missing setting cannot be
  mistaken for a feature that is not in this build.
  - Built on `webauthn-rs` 0.6 rather than the stable 0.5 line, because 0.5 links `openssl-sys`
    and the `scratch` runtime images ship no OpenSSL — a link failure that would surface at
    exec time in production, not at build time in CI.
  - Ceremony state lives in Postgres and is consumed by a `DELETE ... RETURNING`, so a challenge
    cannot be replayed and a `finish` cannot land on a replica that never saw the `start`.
  - Adding a key requires the current password. An access token lasts fifteen minutes; a passkey
    is permanent, and without the check anyone holding a token briefly could install a credential
    that survives every later password change and session revocation.
- `xtask ci` runs every offline gate CI runs, in CI's order.
- `xtask coverage-ratchet` fails the build when line coverage drops below
  `.github/coverage-floor.txt`.
- `deploy/observability/`: 31 recording rules, 25 alerts and a provisioned dashboard, behind a
  compose overlay so a plain `up` is unchanged.
- `docs/CONFIGURATION.md` — the env-var reference, ~70 keys.
- Reversible migrations, container healthchecks, resource limits, and a read-only root
  filesystem on every tier including `render`.

### Fixed

- Reading progress has two frontiers (whole and part). Five implementations of "has this user
  read this chapter?" disagreed, so part releases counted as unread in three places, a dashboard
  card could not be cleared, and the notifier announced chapters the reader had finished.
- Marking a part release read left the whole-chapter frontier behind, so reading `46.1` reported
  everything up to `45` as unread and kept pushing the stale number to AniList — which has no
  concept of parts and can only be told a whole chapter. Marking a part now also advances the
  whole frontier to the last chapter before the one the part belongs to.
- `parse_number` returned `f64::INFINITY` for an overlong digit run, which stores, freezes
  `latest_chapter` forever, and serialises to `null` on the bus.
- The notifier acked after a *failed* fan-out — at-most-once delivery, losing notifications with
  one `warn!`.
- `http_requests_in_flight` leaked on every client disconnect, so the one gauge an operator
  reaches for to answer "is this saturated?" only ever rose.
- The admin console's pending-conflict count was per user rather than per linked account.

### Changed

- **`wreq` 5.3 → 6.0.0-rc.29 and `wreq-util` 2.2 → 3.0.0-rc.14, to get off GPL-3.0** (`OP-6`).
  The crawl stack's emulation profiles come from `wreq-util`, which was GPL-3.0 on the 2.x line;
  since GPL-3.0 obligations attach on *conveying*, that made pushing an image a source-offer
  obligation over the whole combined work, and it is why the release workflow has never pushed.
  Upstream relicensed — GPL-3.0 → LGPL-3.0 at `3.0.0-rc.9` → Apache-2.0 at `3.0.0-rc.12` — so
  the fix was a version bump, not a relicensing of anything here. Pre-release on both is
  deliberate and load-bearing: Apache-2.0 `wreq-util` requires `wreq ^6.0.0-rc`, and 2.2.6 stays
  GPL-3.0 forever because a relicence is not retroactive. `deny.toml` now allows neither GPL-3.0
  nor LGPL-3.0, so a downgrade fails the licence gate instead of quietly re-opening `OP-6`.
  - API churn in `crates/fetch/src/base.rs`: `wreq` 6 carries `http::Uri` where 5 carried
    `url::Url` (`Response::url` → `uri`, redirect `Attempt` exposes fields rather than
    accessors), and `wreq-util` 3 renamed all three emulation types *and swapped one name* —
    the enum of concrete builds is now `Profile`, and `Emulation` is what `EmulationOption`
    used to be. Profiles moved to the newest build per family with it (Chrome 137 → 149,
    Firefox 139 → 151, Safari 18.5 → 26.4, Edge 134 → 148).
  - The BoringSSL binding is renamed `boring-sys2` → `btls-sys`, which the Dockerfile and
    `CONTRIBUTING.md` referred to by name; the build toolchain it needs is unchanged.
  - **`btls-sys` links `libstdc++`, which `boring-sys2` did not**, so the `scratch` runtime now
    ships `libstdc++.so.6` alongside the musl loader and `libgcc_s`. Without it `worker` and
    `challenge-solver` build cleanly and then die at exec with `Error loading shared library
    libstdc++.so.6`. `render` and `frontend` do not link it and their stages still omit it.
    The builder stage gained a **linkage contract** that fails the build when any binary needs
    a library its runtime stage does not ship — this class of breakage is invisible to every
    other gate, because only a loader running the real binary in the real image can see it.
  - `charset`/`encoding_rs` left `wreq`'s default features in 6 and has **not** been re-enabled:
    nothing here decodes by declared charset — `base.rs` decodes `bytes_stream()` as UTF-8
    itself and the solver clients only call `.json()`.
- **The Dockerfile actually builds on arm64 now.** `ci.yml`'s `docker-arm64` job asserted that
  "nothing in the build is x86-specific"; five places named `ld-musl-x86_64.so.1` literally, and
  the loader is `ld-musl-aarch64.so.1` on arm64, so every runtime stage would have failed at
  `COPY`. Nothing caught it because that job is gated on an unset `ENABLE_ARM64_CI` and had
  never run — an assertion nothing executes is a comment, not evidence. The builder now stages
  `/sysroot`, `/sysroot-nocxx` and `/sysroot-browser` trees from `uname -m` and the runtime
  stages copy those wholesale. The Debian tree deliberately carries no `/lib`, because BuildKit
  cannot copy a directory over that merged-`/usr` symlink; the stage asserts the symlink holds
  rather than trusting it. Structure tests gained `cst/loader-amd64.yaml` / `loader-arm64.yaml`
  for the one assertion that cannot be architecture-neutral.
- The `api` binary no longer links `wreq`/BoringSSL: the adapter dry-run moved to the worker,
  which already carries the crawl stack. 557 → 487 crates, and one TLS stack instead of two.
- Postgres 17 everywhere; the reference stack was on a beta major.
- Every suppression is `#[expect(..., reason = "...")]`; seven turned out to suppress nothing.

Every entry above traces to a row in `docs/audit/PROGRESS.md`, which carries the full reasoning
and the test that pins it.

[Keep a Changelog]: https://keepachangelog.com/en/1.1.0/
.1.0/
