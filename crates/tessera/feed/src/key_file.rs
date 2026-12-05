//! A token signing key kept in a file that is renewed in place, and the task that rereads it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use tessera_core::{
    Ed25519Signer, Host, Policy, Sessions, StagedKeys, Store, TokenKeyError, TokenKeys,
    TokenProfile, TokenSigner,
};
use time::{Duration, OffsetDateTime};
use tokio_util::sync::CancellationToken;

/// Why a signing key file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum KeyFileError {
    /// The file could not be read.
    #[error("the signing key file {path} cannot be read: {source}")]
    Read {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },
    /// Its contents are not a PKCS#8 Ed25519 key, or the keys could not be assembled.
    #[error("the signing key file {path} holds no usable Ed25519 key: {source}")]
    Key {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: TokenKeyError,
    },
}

/// A signing key kept in a file that is renewed in place, such as the `tls.key` of a Secret
/// cert-manager rotates.
///
/// Each renewal goes through [`StagedKeys`]: it verifies as soon as it is read and signs only
/// after the stage delay, so no instance refuses a token another signed with a key it has not
/// read yet.
pub struct KeyFile {
    path: PathBuf,
    /// The contents last read, to tell a renewal from a reread.
    contents: SecretSlice<u8>,
    staged: StagedKeys,
}

impl KeyFile {
    /// Reads the key at `path` (PKCS#8, PEM or DER), which signs at once.
    ///
    /// A renewed key signs `stage_delay` after it is read; the key it replaced keeps verifying
    /// for `policy`'s access-token lifetime and leeway after that, until its tokens have expired.
    ///
    /// # Errors
    /// [`KeyFileError`] for a file that cannot be read or holds no usable key.
    pub fn open(
        path: &Path,
        profile: TokenProfile,
        stage_delay: Duration,
        policy: &Policy,
    ) -> Result<(Self, TokenKeys), KeyFileError> {
        let contents = read(path)?;
        let signer = signer_from(path, &contents)?;
        let mut staged = StagedKeys::new(
            profile,
            signer,
            stage_delay,
            policy.access_ttl + policy.leeway,
        )
        .map_err(|source| key_error(path, source))?;
        let keys = staged
            .keys(OffsetDateTime::now_utc())
            .map_err(|source| key_error(path, source))?;
        Ok((
            Self {
                path: path.to_path_buf(),
                contents,
                staged,
            },
            keys,
        ))
    }

    /// Rereads the file and returns the keys to use at the time `now` gives.
    ///
    /// `now` is read after the file, so a slow read cannot shorten the stage. A renewed key is
    /// staged, and a staged or replaced key promoted or retired when due. A file
    /// that cannot be read or parsed keeps the keys already held: an unreadable renewal must not
    /// stop the instance signing.
    ///
    /// # Errors
    /// [`KeyFileError::Key`] only if the staged keys cannot be assembled, which distinct valid
    /// keys rule out.
    pub async fn poll(
        &mut self,
        now: impl FnOnce() -> OffsetDateTime,
    ) -> Result<TokenKeys, KeyFileError> {
        let read = read_async(&self.path).await;
        let now = now();
        match read {
            Ok(contents) if contents.expose_secret() != self.contents.expose_secret() => {
                match signer_from(&self.path, &contents) {
                    Ok(signer) => {
                        tracing::info!(path = %self.path.display(), "a renewed signing key is staged");
                        self.staged.observe(signer, now);
                        self.contents = contents;
                    }
                    Err(error) => tracing::warn!(%error, "the renewed signing key is unusable"),
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "rereading the signing key failed"),
        }
        self.staged
            .keys(now)
            .map_err(|source| key_error(&self.path, source))
    }
}

/// Rereads `key_file` every `every` until `cancel` fires, handing each result to `sessions`.
///
/// `every` should be well inside the stage delay, or a renewal reaches some instances only after
/// others have started signing with it.
pub fn spawn_key_file_watch<H, S>(
    sessions: Arc<Sessions<H, S>>,
    mut key_file: KeyFile,
    every: std::time::Duration,
    cancel: CancellationToken,
) -> tokio::task::JoinHandle<()>
where
    H: Host<S> + 'static,
    S: Store + 'static,
{
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        loop {
            tokio::select! {
                () = cancel.cancelled() => return,
                _ = tick.tick() => {}
            }
            match key_file.poll(OffsetDateTime::now_utc).await {
                Ok(keys) => sessions.replace_keys(keys),
                Err(error) => tracing::error!(%error, "the signing keys could not be assembled"),
            }
        }
    })
}

fn key_error(path: &Path, source: TokenKeyError) -> KeyFileError {
    KeyFileError::Key {
        path: path.display().to_string(),
        source,
    }
}

// Off the async worker threads: a slow or stalled mount must not hold up other tasks.
async fn read_async(path: &Path) -> Result<SecretSlice<u8>, KeyFileError> {
    tokio::fs::read(path)
        .await
        .map(SecretSlice::from)
        .map_err(|source| KeyFileError::Read {
            path: path.display().to_string(),
            source,
        })
}

/// The startup read, which may block: nothing is served yet.
fn read(path: &Path) -> Result<SecretSlice<u8>, KeyFileError> {
    std::fs::read(path)
        .map(SecretSlice::from)
        .map_err(|source| KeyFileError::Read {
            path: path.display().to_string(),
            source,
        })
}

fn signer_from(
    path: &Path,
    contents: &SecretSlice<u8>,
) -> Result<Arc<dyn TokenSigner>, KeyFileError> {
    let bytes = contents.expose_secret();
    let signer = if bytes.starts_with(b"-----") {
        let text =
            std::str::from_utf8(bytes).map_err(|_| key_error(path, TokenKeyError::PrivateKey))?;
        Ed25519Signer::from_pkcs8_pem(&SecretString::from(text.to_owned()))
    } else {
        Ed25519Signer::from_pkcs8_der(contents)
    };
    signer
        .map(|signer| Arc::new(signer) as Arc<dyn TokenSigner>)
        .map_err(|source| key_error(path, source))
}

#[cfg(test)]
mod tests {
    use super::KeyFile;
    use secrecy::ExposeSecret as _;
    use time::{Duration, OffsetDateTime};

    fn policy() -> tessera_core::Policy {
        tessera_core::Policy {
            access_ttl: Duration::minutes(30),
            leeway: Duration::seconds(30),
            idle: Duration::days(30),
            absolute: Duration::days(90),
            rotation_grace: Duration::seconds(60),
            revocation_lag: Duration::seconds(5),
            cache_cap: 1_000,
        }
    }

    fn profile() -> tessera_core::TokenProfile {
        tessera_core::TokenProfile {
            issuer: "https://issuer.example".to_owned(),
            audience: "api".to_owned(),
        }
    }

    /// A renewed key file is staged, then promoted, then the replaced key retired, through the
    /// same reread the running watch does.
    ///
    /// The bug this pins: an instance that read a renewed Secret signed with the new key at once,
    /// while instances that had not read it yet refused those tokens as forged.
    #[tokio::test]
    async fn a_renewed_key_file_is_staged_then_promoted_then_retired() {
        let verifying =
            |keys: &tessera_core::TokenKeys| keys.jwks()["keys"].as_array().map_or(0, Vec::len);
        let dir = std::env::temp_dir().join(format!("tessera-key-file-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join("tls.key");
        std::fs::write(&path, tessera_core::generate_signing_key().expose_secret()).expect("write");
        let profile = profile();
        let stage = Duration::minutes(2);
        let policy = policy();
        let (mut file, first) = KeyFile::open(&path, profile, stage, &policy).expect("open");
        let old = first.current().kid().to_owned();

        let renewed_at = OffsetDateTime::now_utc();
        std::fs::write(&path, tessera_core::generate_signing_key().expose_secret()).expect("renew");
        let staged = file.poll(|| renewed_at).await.expect("poll");
        assert_eq!(
            staged.current().kid(),
            old,
            "a staged key does not sign yet"
        );
        assert_eq!(verifying(&staged), 2, "but it verifies at once");

        let promoted = file
            .poll(|| renewed_at + stage + Duration::seconds(1))
            .await
            .expect("poll");
        assert_ne!(
            promoted.current().kid(),
            old,
            "the renewed key signs after the stage"
        );
        assert_eq!(
            verifying(&promoted),
            2,
            "the replaced key still verifies its tokens"
        );

        let retired = file
            .poll(|| renewed_at + stage + policy.access_ttl + Duration::minutes(2))
            .await
            .expect("poll");
        assert_eq!(
            verifying(&retired),
            1,
            "the replaced key is retired once its tokens expired"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The clock is read after the file, so the stage runs from when the key was observed.
    ///
    /// The bug this pins: the stage started at a time taken before the read, so a read slower
    /// than the stage delay let the renewed key sign at once, before other instances had read it.
    #[tokio::test]
    async fn the_stage_starts_after_the_read() {
        let verifying =
            |keys: &tessera_core::TokenKeys| keys.jwks()["keys"].as_array().map_or(0, Vec::len);
        let dir = std::env::temp_dir().join(format!("tessera-key-file-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join("tls.key");
        std::fs::write(&path, tessera_core::generate_signing_key().expose_secret()).expect("write");
        let policy = policy();
        let (mut file, _) =
            KeyFile::open(&path, profile(), Duration::minutes(2), &policy).expect("open");

        // The renewal lands while the clock is read: a clock read before the file would see it.
        let renewed = file
            .poll(|| {
                std::fs::write(&path, tessera_core::generate_signing_key().expose_secret())
                    .expect("renew");
                OffsetDateTime::now_utc()
            })
            .await
            .expect("poll");
        assert_eq!(
            verifying(&renewed),
            1,
            "this poll read the file before the clock"
        );
        let staged = file.poll(OffsetDateTime::now_utc).await.expect("poll");
        assert_eq!(verifying(&staged), 2, "the next poll stages the renewal");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An unreadable reread keeps the key the instance already signs with.
    #[tokio::test]
    async fn a_vanished_key_file_keeps_the_current_key() {
        let dir = std::env::temp_dir().join(format!("tessera-key-file-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join("tls.key");
        std::fs::write(&path, tessera_core::generate_signing_key().expose_secret()).expect("write");
        let profile = profile();
        let policy = policy();
        let (mut file, first) =
            KeyFile::open(&path, profile, Duration::minutes(2), &policy).expect("open");
        std::fs::remove_file(&path).expect("remove");
        let kept = file.poll(OffsetDateTime::now_utc).await.expect("poll");
        assert_eq!(kept.current().kid(), first.current().kid());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
