//! The shared `DPoP` replay guard over Redis.

use crate::builder;
use fred::clients::Client;
use fred::interfaces::{ClientLike as _, KeysInterface as _};
use fred::types::config::Config;
use fred::types::{Expiration, SetOptions};
use secrecy::{ExposeSecret as _, SecretString};
use std::fmt::Write as _;
use tessera_core::dpop::ReplayGuard;
use time::OffsetDateTime;

/// The prefix claim keys carry unless the host names another.
pub const DEFAULT_REPLAY_PREFIX: &str = "tessera:dpop:";

/// Claims proofs as Redis keys (`SET … NX PX`), shared by every instance on one server.
///
/// A claim is only as durable as the key behind it, and a lost key admits that proof's replay
/// until it expires. Run the server with `maxmemory-policy noeviction`, so that a full server
/// refuses claims (the request is then refused too) instead of evicting live ones, and with
/// persistence if a restart must not forget them. A replica promoted before it received a claim
/// forgets it as well. A claim whose reply is lost and that the client resends is reported as a
/// replay: the request is refused, never admitted twice.
#[derive(Clone)]
pub struct RedisReplayGuard {
    client: Client,
    prefix: String,
}

impl std::fmt::Debug for RedisReplayGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The client's configuration holds the password; only the prefix is printed.
        f.debug_struct("RedisReplayGuard")
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

impl RedisReplayGuard {
    /// Connects to the server at `url`, keeping claims under `prefix`.
    ///
    /// # Errors
    /// [`fred::error::Error`] for a malformed URL or a failed connection.
    pub async fn connect(url: &SecretString, prefix: &str) -> Result<Self, fred::error::Error> {
        let client = builder(&Config::from_url(url.expose_secret())?).build()?;
        client.init().await?;
        Ok(Self {
            client,
            prefix: prefix.to_owned(),
        })
    }

    fn key(&self, key: &[u8; 32]) -> String {
        let mut name = String::with_capacity(self.prefix.len() + 64);
        name.push_str(&self.prefix);
        for byte in key {
            // Writing to a `String` cannot fail.
            let _infallible = write!(name, "{byte:02x}");
        }
        name
    }
}

impl ReplayGuard for RedisReplayGuard {
    type Error = fred::error::Error;

    async fn claim(
        &self,
        key: [u8; 32],
        expires_at: OffsetDateTime,
    ) -> Result<bool, fred::error::Error> {
        // A lifetime, not `PXAT`: the key then expires by this instance's clock, which
        // `claim_expiry` already allows for, not by the Redis server's.
        let lifetime_ms =
            i64::try_from((expires_at - OffsetDateTime::now_utc()).whole_milliseconds())
                .unwrap_or(i64::MAX)
                .max(1);
        // `NX` answers `OK` when it set the key and nil when the key was already there.
        let set: Option<String> = self
            .client
            .set(
                self.key(&key),
                1,
                Some(Expiration::PX(lifetime_ms)),
                Some(SetOptions::NX),
                false,
            )
            .await?;
        Ok(set.is_some())
    }
}
