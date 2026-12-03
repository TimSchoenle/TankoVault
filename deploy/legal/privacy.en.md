> **This is a sample, not legal text.** It exists so a fresh instance boots with a working
> `[legal]` section and a rendering `/legal/privacy` page. Replace every word of it with a policy
> written for your deployment, by you or by counsel, before anyone else uses this instance. The
> legal bases below are a starting point for that review, not a conclusion.

# Data Policy

## What this instance stores about you

Each area below says why it is kept, on what legal basis (GDPR Art. 6(1)), how long, and who else
receives it. Every area marked _exported_ is included in your data export under the name in
brackets.

### Account

- **What:** the email address and display name you registered with, and a hash of your password.
  The password itself is never stored. _Exported (`profile`), without the password hash._
- **Why:** to let you sign in and to contact you about your account.
- **Legal basis:** performance of a contract, Art. 6(1)(b).
- **Kept:** until you delete your account.
- **Recipients:** none.

### Sign-in security

- **What:** your signed-in sessions, so you can revoke them; passkeys you registered; whether
  two-factor sign-in is on; and your recovery codes. Their secret parts (session tokens, passkey
  keys, the two-factor seed, the codes themselves) are never exported; the export shows only
  when each was created and used. _Exported (`sessions`, `sign_in_sessions`,
  `webauthn_credentials`, `two_factor`, `recovery_codes`)._
- **Why:** to keep your account secure and let you manage how you sign in.
- **Legal basis:** performance of a contract, Art. 6(1)(b), and the security of processing,
  Art. 32.
- **Kept:** until you revoke the session or credential, or delete your account. The session
  history (`sign_in_sessions`) is kept until you delete your account, including sessions that
  have ended and their renewals.
- **Recipients:** none.

Short-lived sign-in state (password-reset and email-verification links, sign-in challenges,
step-up confirmations, rate-limit counters) expires within minutes to hours. It is credential
material while it is live, so it is not exported.

### Library

- **What:** the series you track, their status, how far you have read, imports still waiting to
  be matched, your preferred sources, and the early-access sources you opted into. _Exported
  (`watchlist`, `read_progress`, `watchlist_import_pending`, `source_preferences`,
  `early_access_sources`)._
- **Why:** this is the service: tracking what you read.
- **Legal basis:** performance of a contract, Art. 6(1)(b).
- **Kept:** until you remove an entry or delete your account. A pending import is removed once it
  is matched.
- **Recipients:** none, unless you link an external tracker (below).

### Notifications

- **What:** the notices this instance has sent you, such as new chapters. _Exported
  (`notifications`)._
- **Why:** to tell you about changes to series you track.
- **Legal basis:** performance of a contract, Art. 6(1)(b).
- **Kept:** until you delete your account.
- **Recipients:** none.

### Linked trackers

- **What:** the external accounts you linked (such as AniList), the entries read from them, your
  per-series sync settings, conflicts between the two sides and how they were resolved, and the
  history of what was synced. Access tokens are never exported. _Exported (`linked_accounts`,
  `sync_remote_entries`, `sync_overrides`, `sync_conflicts`, `sync_history`, `sync_decisions`)._
- **Why:** to keep your reading progress in step with the trackers you chose to link.
- **Legal basis:** performance of a contract at your request, Art. 6(1)(b).
- **Kept:** until you unlink the account or delete your account.
- **Recipients:** the linked tracker receives your reading progress.

### Permissions

- **What:** any extra permissions an operator granted your account. _Exported (`permissions`)._
- **Why:** to decide what your account may do.
- **Legal basis:** legitimate interest in running the instance securely, Art. 6(1)(f).
- **Kept:** until revoked or until you delete your account.
- **Recipients:** none.

### Audit trail

- **What:** privileged and privacy-relevant actions you took: when, what, and whether it
  succeeded. Whether your IP address and browser are recorded here is an operator setting;
  _state what this instance does._ Entries that name another person are exported without that
  name. _Exported (`audit_entries`)._
- **Why:** to detect misuse and to account for privileged actions.
- **Legal basis:** legitimate interest in security and accountability, Art. 6(1)(f).
- **Kept:** for the operator's configured retention window; _state it here._ Deleting your
  account does not delete these entries early; they stop naming you.
- **Recipients:** none.

### Privacy requests

- **What:** the export and erasure requests you or an operator filed for you, and their outcome.
  _Exported (`privacy_requests`)._
- **Why:** to answer your request and to show that it was answered.
- **Legal basis:** legal obligation, Art. 6(1)(c), with Art. 12 and Art. 5(2).
- **Kept:** after you delete your account, with the reference to you removed.
- **Recipients:** none.

### Restrictions and objections

- **What:** which uses of your data you restricted (Art. 18) or objected to (Art. 21), since when,
  and when and why a restriction was lifted. _Exported (`processing_restrictions`)._
- **Why:** so every part of this instance can honour them.
- **Legal basis:** legal obligation, Art. 6(1)(c), with Art. 18, Art. 21 and Art. 5(2).
- **Kept:** until you delete your account; a lifted one is kept as the record that it was honoured.
- **Recipients:** none.

## Recommendations, and the profile behind them

This instance builds a **taste profile** from your library in order to recommend series: which
tags, authors, formats and lengths you gravitate towards, which ones you appear to avoid, and how
strongly. It is derived from what you track, how far you have read, when you last read it, and
anything you have dismissed — nothing else. It is not shared, not sold, and not used to make any
decision about you other than which series to put on a shelf.

- **Legal basis:** performance of a contract, Art. 6(1)(b): recommendations are part of the
  service.
- **Kept:** until you delete your account.
- **Recipients:** none.

The profile is automated and it is a profile in the sense of the GDPR, so:

- **You can see it.** `Account → Taste profile` shows exactly what the system believes about you,
  in the same terms it uses internally.
- **You can correct it** by changing your library, or by dismissing a recommendation. Both take
  effect on your next visit.
- **You can export it.** It is included in your data export (`recommendation_profile`,
  `recommendation_affinity`, `recommendation_feedback`, `recommendation_shelf`), alongside the
  per-series scores it was computed from.
- **It disappears with your account**, and it can be rebuilt from your library at any time — it
  holds nothing your library does not already say.

Recommendations are computed **from your own library only**. This instance does not compare you
with other readers.

_If this instance has switched recommendations off, none of the above applies and no profile is
built._

## Cookies and local storage

One cookie holds your refresh token, which is what keeps you signed in. Your appearance and
language choices are kept in your browser's local storage and never sent anywhere.

## Third parties

- **Sources** — chapter listings are fetched by the server, not by your browser, so browsing this
  instance does not expose you to the sources it reads. Following a link out does.
- **External trackers** — if you link an account such as AniList, your reading progress is sent to
  that service. Unlink it and this stops.

## Your rights

You can export your library, ask for a copy of everything held about you, and delete your account
from Account → Privacy & data. _Name the contact address for requests here._

<!-- DRAFT (legal text: needs owner review). The three subsections below describe what the
software does; the operator decides whether they are accurate for this deployment and lawful. -->

### Your data export

- **What you receive:** one or more ZIP archives holding every area marked _exported_ above, one
  file per area in a machine-readable format (JSON lines), with a manifest listing every file and
  its checksum, and a page explaining each area.
- **How:** the archive is prepared in the background, and you are notified in the app when it is
  ready. Each download link is personal, single-use and valid for a short time. Downloading again,
  or resuming an interrupted download, needs a new link.
- **How long it is kept:** the archive is stored encrypted and deleted when it expires
  (_state `privacy.artifact_ttl_secs` here, by default 7 days_), once it has been downloaded the
  allowed number of times (_by default 5_), when you delete it, or when your account is deleted,
  whichever comes first.

### Deleting your account, and the erasure record

When you delete your account, or an operator does so at your request, the account is frozen at
once (you are signed out everywhere and cannot sign in again) and then erased. A small record
that an erasure happened is kept:

- **What:** a keyed, one-way pseudonym of your account id (an HMAC), and the time of the erasure.
  It contains no name, address or content, and cannot be turned back into your id without a key
  the operator holds separately.
- **Why:** if the operator ever has to restore a backup taken before your erasure, this record is
  how your account is found and erased again.
- **Legal basis:** _for review: legal obligation, Art. 6(1)(c) with Art. 17 and Art. 5(1)(e), or
  legitimate interest, Art. 6(1)(f)._
- **Kept:** for as long as backups are kept, and no longer (_state `privacy.ledger_retention_days`
  and the backup retention here_).
- **Recipients:** none.

### Restricting processing, and objecting

You can ask for the use of your data for specific purposes to be restricted (Art. 18) or object
to it (Art. 21) through a privacy request. The purposes this instance can stop are: personalised
recommendations; new-chapter notifications in the app, or only their live delivery; notification
email; and sending progress to, or importing from, a linked tracker.

- **A restriction** keeps your data but stops using it for that purpose.
- **An objection to personalised recommendations** also deletes the profile and recommendations
  derived from your reading; they are rebuilt only if you later withdraw the objection.
- **Before a restriction is lifted** you are told why and when, in the app, at least
  _state `privacy.restriction_lift_notice_days` here, by default 14_ days in advance.
- You can see every restriction, and when it was lifted, under Account → Privacy & data, and each
  one is part of your data export.

_For review: the recommendation profile above is stated to rest on contract, Art. 6(1)(b), while
an objection under Art. 21 applies to processing based on Art. 6(1)(e) or (f). Decide which basis
this instance relies on, and align both sections._

## Retention

Deleting your account removes it and everything listed above, except the audit trail, the
record of your privacy requests and the erasure record, which are kept without naming you. Audit records are kept for
the operator's configured retention window; _state it here._
