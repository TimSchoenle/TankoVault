//! Owns the short-lived, single-use tickets for opening the SSE notification stream.
//!
//! They stand in for a bearer token that would otherwise sit in the query string, where proxy
//! logs, `Referer` headers and browser history could retain it long after use.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use secrecy::SecretString;
use tankovault_auth::{generate_refresh_token, hash_refresh_token};
use tankovault_domain::UserId;
use uuid::Uuid;

/// How long a minted ticket stays redeemable.
///
/// Long enough to cover the round trip from the mint call to the browser opening the
/// `EventSource`, short enough that a ticket sitting in a log line is dead by the time anyone
/// reads it. There is no reason to be more generous, because the only legitimate holder redeems
/// it immediately.
pub const TICKET_TTL: Duration = Duration::from_secs(30);

/// Namespace prefix, so ticket keys cannot collide with the rate limiter's buckets or the
/// control-plane's scheduler lease in a shared Redis.
const KEY_PREFIX: &str = tankovault_service::redis::STREAM_TICKET_PREFIX;

/// Where stream tickets live.
///
/// Both methods swallow their own infrastructure errors into a `Result<_, String>` the caller
/// logs: a Redis outage must degrade the live stream, never the request that asked for a ticket.
#[async_trait]
pub trait StreamTicketStore: Send + Sync + 'static {
    /// Mints a fresh single-use ticket for `grant`, returning the value to hand the client.
    ///
    /// A [`SecretString`]: between minting and redemption a ticket is exactly as good as an
    /// access token, and query strings are the thing most likely to end up in a proxy log.
    ///
    /// # Errors
    /// Returns a message describing the store failure, for the caller to log.
    async fn mint(&self, grant: StreamGrant) -> Result<SecretString, String>;

    /// Redeems `ticket`, returning what it was minted for.
    ///
    /// `Ok(None)` means "no such ticket": unknown, expired, or already spent. The three are
    /// deliberately indistinguishable: the caller answers `401` to all of them.
    ///
    /// # Errors
    /// Returns a message describing the store failure, for the caller to log.
    async fn consume(&self, ticket: &str) -> Result<Option<StreamGrant>, String>;

    /// Deletes everything this store's backend holds for `user`, for an erasure's freeze: its
    /// tickets, and in Redis also its rate-limit buckets, which share the connection. Returns the
    /// keys deleted.
    ///
    /// # Errors
    /// Returns a message describing the store failure, for the caller to log.
    async fn erase_user(&self, user: UserId) -> Result<u64, String>;
}

/// What a stream ticket was minted for: the account, and the session and epoch of the token
/// that minted it.
///
/// Redemption refuses a ticket whose session ended, or whose account changed, in the thirty
/// seconds between mint and open; without the session it could only check the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamGrant {
    /// The account.
    pub user: UserId,
    /// The minting token's session; `None` for a legacy or tooling token.
    pub session: Option<Uuid>,
    /// The minting token's epoch; `None` for a legacy token.
    pub epoch: Option<i64>,
}

impl StreamGrant {
    /// A grant for `user` alone, as a legacy token mints.
    #[must_use]
    pub fn account(user: UserId) -> Self {
        Self {
            user,
            session: None,
            epoch: None,
        }
    }

    /// The stored form: the user id first, so erasure finds a ticket by its account.
    fn encode(self) -> String {
        let mut out = self.user.as_uuid().to_string();
        if let Some(session) = self.session {
            out.push(' ');
            out.push_str(&session.to_string());
            if let Some(epoch) = self.epoch {
                out.push(' ');
                out.push_str(&epoch.to_string());
            }
        }
        out
    }

    fn decode(raw: &str) -> Option<Self> {
        let mut fields = raw.split(' ');
        let user = UserId::from_uuid(Uuid::parse_str(fields.next()?).ok()?);
        let session = fields.next().map(Uuid::parse_str).transpose().ok()?;
        let epoch = fields.next().map(str::parse).transpose().ok()?;
        Some(Self {
            user,
            session,
            epoch,
        })
    }
}

/// Generates a ticket and the key it is stored under.
///
/// Reuses the refresh-token generator (32 CSPRNG bytes, URL-safe base64) instead of inventing
/// a second opaque-token format, and the same SHA-256 hashing the reset and confirmation tokens
/// use, for the same reason: what is stored must not be replayable.
fn new_ticket() -> (SecretString, String) {
    let raw = generate_refresh_token();
    let key = format!("{KEY_PREFIX}{}", hash_refresh_token(&raw));
    (raw, key)
}

/// Returns the key `ticket` would have been stored under.
///
/// `ticket` stays a `&str`: it arrives as a borrowed query parameter, and wrapping a value the
/// caller does not own buys nothing; the same reasoning as
/// `tankovault_auth::verify_access_token`'s presented token.
fn key_for(ticket: &str) -> String {
    format!(
        "{KEY_PREFIX}{}",
        hash_refresh_token(&SecretString::from(ticket))
    )
}

/// Tickets in Redis, redeemable by any replica.
pub struct RedisStreamTickets {
    client: fred::clients::Client,
}

impl RedisStreamTickets {
    /// Uses an already-initialised client. Shares the connection with the rate-limit counters.
    #[must_use]
    pub fn new(client: fred::clients::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl StreamTicketStore for RedisStreamTickets {
    async fn mint(&self, grant: StreamGrant) -> Result<SecretString, String> {
        use fred::interfaces::KeysInterface as _;

        let (raw, key) = new_ticket();
        // `NX` so a hash collision (or a repeated random value, which would mean the CSPRNG is
        // broken) can never overwrite another user's live ticket and hand them this stream.
        let stored: Option<String> = self
            .client
            .set(
                &key,
                grant.encode(),
                Some(fred::types::Expiration::PX(
                    i64::try_from(TICKET_TTL.as_millis()).unwrap_or(30_000),
                )),
                Some(fred::types::SetOptions::NX),
                false,
            )
            .await
            .map_err(|e| e.to_string())?;
        // `SET … NX` answers with a null reply when the key already existed, which is the one
        // case where the ticket we generated is not the ticket that is stored.
        if stored.is_none() {
            return Err("stream ticket key already present".to_owned());
        }
        Ok(raw)
    }

    async fn consume(&self, ticket: &str) -> Result<Option<StreamGrant>, String> {
        use fred::interfaces::KeysInterface as _;

        // One atomic round trip. A `GET` followed by a `DEL` would let two concurrent
        // redemptions of the same ticket both succeed, which is exactly the single-use property
        // this store exists to provide.
        let value: Option<String> = self
            .client
            .getdel(&key_for(ticket))
            .await
            .map_err(|e| e.to_string())?;
        Ok(value.as_deref().and_then(StreamGrant::decode))
    }

    async fn erase_user(&self, user: UserId) -> Result<u64, String> {
        tankovault_service::redis::delete_user_keys(&self.client, &user.as_uuid().to_string())
            .await
            .map_err(|e| e.to_string())
    }
}

/// Tickets in this process only.
///
/// Correct for one replica; wrong across several: a ticket minted on one is invisible to
/// another replica until a retry happens to land on it.
#[derive(Default)]
pub struct MemoryStreamTickets {
    /// Ticket key → (user, expiry). Expired entries are dropped lazily on the next write, which
    /// is enough: the map only ever holds tickets minted in the last [`TICKET_TTL`] plus
    /// whatever has not been swept, and every mint sweeps.
    live: Mutex<HashMap<String, (StreamGrant, Instant)>>,
}

impl MemoryStreamTickets {
    /// An empty store. Per-replica, so a ticket minted on one replica cannot open a stream on
    /// another; that is why a multi-replica deployment configures Redis instead.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl StreamTicketStore for MemoryStreamTickets {
    async fn mint(&self, grant: StreamGrant) -> Result<SecretString, String> {
        let (raw, key) = new_ticket();
        let now = Instant::now();
        let mut live = self.live.lock().map_err(|_| "ticket mutex poisoned")?;
        live.retain(|_, (_, expires_at)| *expires_at > now);
        live.insert(key, (grant, now + TICKET_TTL));
        Ok(raw)
    }

    async fn consume(&self, ticket: &str) -> Result<Option<StreamGrant>, String> {
        let key = key_for(ticket);
        let mut live = self.live.lock().map_err(|_| "ticket mutex poisoned")?;
        // Removed whether or not it is still valid: presenting a ticket spends it.
        let Some((grant, expires_at)) = live.remove(&key) else {
            return Ok(None);
        };
        Ok((expires_at > Instant::now()).then_some(grant))
    }

    async fn erase_user(&self, user: UserId) -> Result<u64, String> {
        let mut live = self.live.lock().map_err(|_| "ticket mutex poisoned")?;
        let before = live.len();
        live.retain(|_, (grant, _)| grant.user != user);
        Ok(u64::try_from(before - live.len()).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        KEY_PREFIX, MemoryStreamTickets, StreamGrant, StreamTicketStore, key_for, new_ticket,
    };
    use secrecy::ExposeSecret as _;
    use tankovault_domain::UserId;

    /// A ticket is redeemable exactly once.
    ///
    /// The query string still ends up in access logs, `Referer` headers and browser history;
    /// what makes that harmless is that the value recorded there is already spent. Returning
    /// the user twice would put a replayable stream credential in every log line instead.
    #[tokio::test]
    async fn a_ticket_cannot_be_redeemed_twice() {
        let store = MemoryStreamTickets::new();
        let user = StreamGrant::account(UserId::new());
        let ticket = store.mint(user).await.expect("mint");

        assert_eq!(
            store
                .consume(ticket.expose_secret())
                .await
                .expect("consume"),
            Some(user)
        );
        assert_eq!(
            store
                .consume(ticket.expose_secret())
                .await
                .expect("consume"),
            None,
            "a spent ticket must not open a second stream"
        );
    }

    /// An unknown ticket is not an error, just nobody.
    ///
    /// The handler answers `401` for `Ok(None)` and `503` for `Err`, so conflating the two would
    /// turn every guessed ticket into a report that the ticket store is broken.
    #[tokio::test]
    async fn an_unknown_ticket_resolves_to_nobody() {
        let store = MemoryStreamTickets::new();
        assert_eq!(store.consume("not-a-ticket").await.expect("consume"), None);
    }

    /// Two mints for the same user are two distinct tickets.
    ///
    /// `EventSource` reconnects by re-running the whole open sequence, so a client mints a fresh
    /// ticket per attempt. A store that returned a stable per-user value would be a bearer token
    /// in the query string again, wearing a different name.
    #[tokio::test]
    async fn each_mint_is_a_fresh_value() {
        let store = MemoryStreamTickets::new();
        let user = StreamGrant::account(UserId::new());
        let first = store.mint(user).await.expect("mint");
        let second = store.mint(user).await.expect("mint");
        assert_ne!(first.expose_secret(), second.expose_secret());
        assert_eq!(
            store.consume(first.expose_secret()).await.expect("consume"),
            Some(user)
        );
        assert_eq!(
            store
                .consume(second.expose_secret())
                .await
                .expect("consume"),
            Some(user)
        );
    }

    /// The stored form keeps the session and epoch, and leads with the account so erasure
    /// finds the ticket.
    ///
    /// The bug this pins: a ticket carried only its account, so one minted by a session that
    /// ended before the stream opened still opened it.
    #[test]
    fn a_grant_round_trips_and_leads_with_its_account() {
        let user = UserId::new();
        for grant in [
            StreamGrant::account(user),
            StreamGrant {
                user,
                session: Some(uuid::Uuid::now_v7()),
                epoch: Some(7),
            },
        ] {
            let stored = grant.encode();
            assert!(stored.starts_with(&user.as_uuid().to_string()));
            assert_eq!(StreamGrant::decode(&stored), Some(grant));
        }
        assert_eq!(StreamGrant::decode("not-a-user"), None);
    }

    /// What is stored is the hash, not the ticket.
    ///
    /// A Redis dump, `MONITOR` session or slowlog entry must not hand over a usable credential.
    /// The key derivation is shared by both stores, so pinning it here covers both.
    #[test]
    fn the_stored_key_does_not_contain_the_ticket() {
        let (raw, key) = new_ticket();
        assert_eq!(key, key_for(raw.expose_secret()));
        assert!(key.starts_with(KEY_PREFIX));
        assert!(
            !key.contains(raw.expose_secret()),
            "the ticket value must not be recoverable from the key it is stored under"
        );
        // SHA-256, hex: 64 characters after the namespace.
        assert_eq!(key.len() - KEY_PREFIX.len(), 64);
    }
}
