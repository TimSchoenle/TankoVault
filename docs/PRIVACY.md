# Data-subject requests

How TankoVault answers GDPR requests: an export of everything held about an account (Art. 15 and
20), its erasure (Art. 17), and restriction of processing and objection (Art. 18 and 21). The
work runs on [tabula](https://github.com/TimSchoenle/tabula) 1.0, pinned as a git dependency,
hosted by the `privacy` service.

## Where each piece lives

| Piece | Where |
|---|---|
| Job queue, tasks, artifacts, download tickets, restrictions, erasure ledger | schema `tabula` (`tabula-store-pg`) |
| Engine: worker, sweeper, ledger keeper, archive, blob stores | `tabula-{core,runtime,archive,blob}` |
| The process-local restriction copy | `crates/db/src/restrictions.rs` |
| What is exported and how each table is erased | `crates/db/src/repo/privacy/sections/` |
| Freeze and finalize | `crates/db/src/repo/privacy/erasure.rs` |
| Restrictions as TankoVault applies them | `crates/db/src/repo/privacy/restrictions.rs`, `crates/domain/src/processing.rs` |
| The worker process, finalizer, upkeep (due lifts, failed-erasure audit) | `services/privacy` |
| Subject endpoints | `services/api/src/me/privacy.rs`, `services/api/src/privacy_download.rs` |
| Operator endpoints | `services/api/src/admin/privacy.rs` |
| Account and console pages | `web/frontend/src/views/{account,console}/privacy*.rs` |
| Settings | [`CONFIGURATION.md`](CONFIGURATION.md), sections `api` and `privacy` |
| Runbooks | [`OPERATIONS.md`](OPERATIONS.md) §5 |

The synchronous paths (`GET /v1/me/export`, `GET /v1/admin/privacy/requests/{id}/export`, and
an immediate erasure when `privacy.async_erasure` is off) still exist behind their flags. Their
removal waits for a release that has shipped the job paths.

## The job lifecycle

The API creates a job in `tabula.jobs` with its first task. `privacy` workers claim tasks by class,
under a lease that each heartbeat renews. A task whose lease runs out is reclaimed by another
worker; a failed task retries with backoff up to `privacy.host.max_attempts`, and then fails the
job. Finished jobs are pruned after `privacy.sweeper.job_retention` (90 days).

| Kind | Phases |
|---|---|
| Export | **plan**: each section splits the subject's rows into costed partitions · **extract**: one task per partition writes an NDJSON part to the blob store · **assemble**: parts become sealed volumes, recorded as artifacts, and the parts are deleted · **deliver**: the subject gets a `privacy_export_ready` notification |
| Erasure | **plan** · **erase**: each section's eraser deletes in bounded batches, ordered by `erase_after` · **verify**: every section confirms nothing is left · **finalize**: the account delete, the ledger entry, closing the subject's requests and the audit event, in one transaction with the job's success |

A job has at most one active instance per subject and kind. Cancelling an export also deletes its
volumes. An erasure cannot be cancelled once the account is frozen.

## Worker profiles

A `privacy` replica claims the classes in `privacy.profile.classes`: `privacy.control` (plan,
assemble, verify, deliver, finalize), `privacy.light` and `privacy.heavy` (extracts and erase
batches, split at `privacy.worker.heavy_cost`). The default replica claims all three. To keep one
large account from starving everyone else, run one replica with `["privacy.control",
"privacy.light"]` and a few with `["privacy.heavy"]` and a high `privacy.profile.max_task_cost`,
and set `privacy.store.max_in_flight_per_job`. Every class must be claimed by some replica.

## The archive

An export arrives as one or more ZIP64 volumes, at most `privacy.archive.volume_max_bytes` each,
named `tankovault-export-<job>-<nnn>.zip`. Every volume carries:

- `README.html`, generated from each section's description (purpose, legal basis, retention and
  recipients), with how to check the export against its manifest;
- `manifest.json`, identical in every volume, so any one volume says what the others hold:

  ```json
  {
    "schema_version": 1,
    "job_id": "…",
    "as_of": "2026-12-01T12:00:00Z",
    "volumes": [{ "number": 1, "file_name": "…-001.zip", "entries": ["sections/watchlist/part-00000.ndjson"] }],
    "parts": [{ "section": "watchlist", "path": "…", "volume": 1, "rows": 120, "bytes": 18034, "sha256": "…" }],
    "sections": [{ "name": "watchlist", "policy": "exported" }]
  }
  ```

- the section parts, `sections/<section>/part-<nnnnn>.ndjson`, one JSON object per line.
  Credential material (password hashes, token hashes, TOTP secrets, passkey keys) is never
  exported.

**At rest, each volume is sealed.** It is encrypted with AES-256-GCM in the STREAM construction,
under a fresh data key per volume. The data key is wrapped by the current key of the key ring
(`privacy.keys`: a mounted Secret directory, re-read while running, or inline keys), and the
wrapped key is stored on the artifact row.

The sealed form is a 7-byte random nonce prefix followed by 64 KiB plaintext chunks, each followed
by its 16-byte tag. Chunk `i`'s nonce is the prefix, then `i` as a 32-bit big-endian counter, then
a last-chunk flag byte. The associated data is the artifact id and the volume number. Together
these mean a reordered, repeated, truncated or transplanted chunk fails to open.

Volumes expire after `privacy.terms.ttl`, or once `privacy.terms.max_downloads` downloads have
been used. The sweeper then deletes them. Blob keys are spread over hashed prefixes
(`privacy.blob.fanout`, on by default).

## Download tickets

The subject, after a step-up, mints a ticket for one volume
(`POST /v1/me/privacy/exports/{id}/volumes/{n}/ticket`). The download itself is
`GET /v1/privacy/downloads/{ticket}`. It needs no bearer token, so a browser can save the file
directly.

- **Lifetime:** a ticket is single-use and lives `privacy.host.ticket_ttl_secs`. Only its
  HMAC digest under `privacy.ticket_key` is stored, and the shared HTTP stack redacts the path before anything logs it.
- **Counting:** redeeming a ticket counts one download. A response that sends nothing (the volume
  will not open, or the range is unsatisfiable) is refunded.
- **Integrity:** the body is decrypted and authenticated as it streams, and an authentication
  failure cuts the connection short of `Content-Length`. A `200` carries the archive's sha256 as
  `Content-Digest`.
- **Ranges:** a single `Range` resumes an interrupted download with `206`. Only the 64 KiB chunks
  that cover the range are decrypted, each authenticated whole, and the archive's digest moves to
  `Repr-Digest`. A range past the end answers `416`. Several ranges answer `200` with the whole
  archive. A resume needs a new ticket and counts as a download.

## Erasure

1. **Freeze**, in the API, in one transaction:
   - the account goes to status `erasing`, its sessions and step-up grants are revoked, and it can
     no longer sign in;
   - its running exports are cancelled and finished ones made unreadable;
   - the erasure job is queued.

   The super user and the last administrator are refused.
2. **Erase and verify** in the privacy service, section by section, in short batches under a
   lock timeout. Some data lives outside Postgres and has its own erasers: the linked trackers'
   tokens, the Redis rate-limit and stream-ticket keys, and the subject's export files.
3. **Finalize:** the account row is deleted, which cascades or nulls every remaining reference.
   In the same transaction, a ledger entry is written, the subject's open requests are closed, and
   `privacy.erasure.finalized` is audited.

Retained afterwards, without a reference to the subject:
- the audit trail, kept for the operator's retention window, with the actor nulled;
- the compliance record of each request, with the subject nulled;
- the ledger entry.

Erasure does not reach third-party log and telemetry backends. Those are listed in OPERATIONS as
residual data.

## The erasure ledger

A restored database backup would bring back every account erased after the backup was taken. So
each finalised erasure is also recorded as a keyed digest of the tenant and account id
(HMAC-SHA-256 under `privacy.ledger_key`, never the id itself):

- in `tabula.erasure_ledger`, written by the worker in the finalize's transaction;
- as an object under `ledger/default/<yyyy-mm>/` in the blob store, which is not part of the
  database backup.

tabula's ledger keeper copies entries missing from the blob store and drops entries older than
`privacy.host.ledger_retention_days`, which must be at least
`privacy.host.backup_retention_days`. After a
restore, `xtask privacy reapply-erasures` erases the returned accounts again. The runbook is in
OPERATIONS §5, "The erasure ledger, and restoring a backup".

## Restriction and objection

Completing a restriction or objection request records which processing it stops, and commits the
request's resolution in the same transaction. The purposes, and the site enforcing each, are in
`tankovault_domain::ProcessingPurpose` and in OPERATIONS §5, "Restriction and objection".

- **Enforcement:** the notifier and the sync sweep read a per-process copy of
  `tabula.processing_restrictions` (refreshed every 5 s from tabula's change feed) and refuse
  to run when it is over 60 s old; the recommendation build reads the restricted set once per
  pass; a subject's own request asks the table directly.
- **Restriction:** keeps the data and stops using it.
- **Objection to profiling:** also deletes the derived recommendation data.
- **Lifting:** the subject is told the reason, and the lift takes effect only after
  `privacy.host.restriction_lift_notice_days` (Art. 18(3)). The privacy service's upkeep lifts
  due restrictions every `privacy.host.upkeep_interval_secs`.
- **Visibility:** the subject sees their restrictions on the account privacy page
  (`GET /v1/me/privacy/restrictions`), and each one is part of their export.

## Configuration pointers

The full list is [`CONFIGURATION.md`](CONFIGURATION.md), section `privacy`. Every key except
`privacy.host.*`, `ledger_key` and `ticket_key` is one of tabula's settings types, read as is.

| Setting | Read by | Covers |
|---|---|---|
| `privacy.profile.*`, `privacy.worker.*`, `privacy.store.*` | privacy | worker profiles, retries, leases |
| `privacy.host.part_rows`, `part_bytes`, `privacy.archive.*` | privacy | part and volume sizes, encoding |
| `privacy.keys.dir` (or `keys.current` and `keys.keys.*`) | privacy and API | sealing and opening volumes |
| `privacy.blob.*` | privacy and API | the blob store: filesystem or S3, key fanout |
| `privacy.terms.*`, `privacy.delivery.*`, `privacy.host.ticket_ttl_secs`, `privacy.ticket_key` | privacy, API | expiry and downloads |
| `privacy.ledger_key`, `privacy.host.ledger_retention_days`, `backup_retention_days` | privacy | the erasure ledger |
| `privacy.sweeper.*` | privacy | blob sweeps and the 90-day job retention |
| `privacy.host.erase_batch_rows`, `erase_lock_timeout_ms` | privacy | erase batch size and lock timeout |
| `privacy.host.restriction_lift_notice_days` | API | the Art. 18(3) notice period |
| `TANKOVAULT_PRIVACY_DB_PASSWORD` | compose | the privacy service's own database role |
