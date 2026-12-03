//! Owns the one way a service builds its Redis client.
//!
//! fred defaults to no reconnect policy and no command timeout. With those, a Redis restart
//! leaves every client disconnected for the life of the process (shared rate limiting silently
//! fails open, stream tickets fail, control-plane leadership is never held again), and a Redis
//! that stops answering without closing the socket hangs each caller forever.

use std::time::Duration;

use fred::prelude::{Builder, Client, Config, ReconnectPolicy};

/// Ceiling on any one command; a rate-limit check is on every request's path.
pub const COMMAND_TIMEOUT: Duration = Duration::from_millis(250);

/// Ceiling on opening a connection, at boot and on every reconnect.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Builds, without connecting, a client that reconnects forever with capped exponential backoff
/// and bounds every command.
///
/// # Errors
/// Returns fred's error for an unusable configuration.
pub fn client(config: Config) -> Result<Client, fred::error::Error> {
    let mut builder = Builder::from_config(config);
    builder
        // 0 attempts = unlimited; 100 ms doubling to a 10 s ceiling.
        .set_policy(ReconnectPolicy::new_exponential(0, 100, 10_000, 2))
        .with_performance_config(|perf| perf.default_command_timeout = COMMAND_TIMEOUT)
        .with_connection_config(|conn| {
            conn.connection_timeout = CONNECT_TIMEOUT;
            conn.internal_command_timeout = CONNECT_TIMEOUT;
        });
    builder.build()
}

/// Prefix of every stream ticket key; the value stored under one starts with the user id it was
/// minted for, optionally followed by a space and the session it belongs to.
pub const STREAM_TICKET_PREFIX: &str = "tankovault:stream-ticket:";

/// Prefix of every rate-limit bucket; a signed-in caller's bucket ends in `:u:<user id>`.
pub const RATELIMIT_PREFIX: &str = "tankovault:ratelimit:";

/// Every key that belongs to `user`: its rate-limit buckets, and the stream tickets minted for
/// it. A ticket's key is a digest of the ticket, so tickets are found by value.
///
/// Scans the keyspace, which is acceptable only because erasure is rare.
///
/// # Errors
/// The first Redis error.
/// `user` is the account id in its hyphenated form, as the access token carries it.
pub async fn user_keys(client: &Client, user: &str) -> Result<Vec<String>, fred::error::Error> {
    use fred::interfaces::KeysInterface as _;
    use futures::TryStreamExt as _;

    let mut keys: Vec<String> = client
        .scan_buffered(format!("{RATELIMIT_PREFIX}*:u:{user}"), Some(500), None)
        .map_ok(|key| key.as_str_lossy().into_owned())
        .try_collect()
        .await?;
    let tickets: Vec<String> = client
        .scan_buffered(format!("{STREAM_TICKET_PREFIX}*"), Some(500), None)
        .map_ok(|key| key.as_str_lossy().into_owned())
        .try_collect()
        .await?;
    for ticket in tickets {
        let value: Option<String> = client.get(&ticket).await?;
        if value.as_deref().and_then(|v| v.split(' ').next()) == Some(user) {
            keys.push(ticket);
        }
    }
    Ok(keys)
}

/// Deletes every key [`user_keys`] finds, returning how many were deleted.
///
/// # Errors
/// The first Redis error.
pub async fn delete_user_keys(client: &Client, user: &str) -> Result<u64, fred::error::Error> {
    use fred::interfaces::KeysInterface as _;

    let keys = user_keys(client, user).await?;
    if keys.is_empty() {
        return Ok(0);
    }
    client.del(keys).await
}
