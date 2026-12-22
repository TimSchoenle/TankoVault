//! Owns mutually-authenticated TLS for the internal tier.
//!
//! Three files are all this module knows about (a certificate, its key, and a bundle of
//! authorities), and it knows nothing about where they come from. Under Kubernetes cert-manager
//! writes the first two into a Secret and trust-manager writes the third into a `ConfigMap`, both
//! mounted as volumes; elsewhere `openssl` or `step-ca` produce the same three files. Keeping the
//! orchestrator out of the code is what lets `identity = "mtls"` work outside Kubernetes at all.
//!
//! Client authentication is **required**, not optional: a connection that presents no
//! certificate is refused during the handshake, so an unverified request never reaches
//! [`crate::internal_auth`]. Health and readiness stay on the plain listener, since a kubelet
//! probe presents no client certificate.

use arc_swap::ArcSwap;
use pkcs8::der::pem::PemLabel as _;
use pkcs8::der::zeroize::Zeroizing;
use pkcs8::der::{Decode as _, Encode as _};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;
use tokio_util::sync::CancellationToken;

use tankovault_config::ResolvedTls;

/// How often the certificate files are restated for change.
///
/// cert-manager renews at roughly two thirds of a certificate's lifetime and the kubelet
/// refreshes a mounted Secret within about a minute, so for the 90-day certificates this is
/// sized for, polling is many orders of magnitude faster than it needs to be. Polling, not
/// watching, is deliberate: a `notify` watcher is one more dependency and one more failure
/// mode (silently dead watches on some filesystems) for a deadline measured in weeks.
const RELOAD_POLL: Duration = Duration::from_secs(30);

/// How long a client is given to finish its handshake before the connection is dropped.
///
/// Handshakes run on their own tasks so a slow one cannot block the accept loop, but without a
/// deadline they would still accumulate: opening sockets and never speaking is the cheapest
/// possible way to exhaust a server's memory.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// How many completed handshakes may queue ahead of the server.
const ACCEPT_BACKLOG: usize = 128;

/// Errors from reading or serving the mTLS material.
#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    /// One of the three files could not be opened or read.
    #[error("reading {path}: {source}")]
    Read {
        /// The path as configured, so the message names the mount, not the role.
        path: String,
        /// The `open` or `read` that failed. `NotFound` is the common one: a mount that is not
        /// there yet.
        #[source]
        source: io::Error,
    },
    /// The file was read and parsed, and held none of what it is there to hold.
    ///
    /// A volume mounted before its writer has populated it looks exactly like this.
    #[error("{path} contains no {want}")]
    Empty {
        /// The path as configured.
        path: String,
        /// What was looked for, as it appears in the message: `certificates`, `authorities`.
        want: &'static str,
    },
    /// The key file parsed as PEM but not as a key this stack can present, an encrypted
    /// PKCS#8 blob being the usual case.
    #[error("{path} is not a private key this stack can present: {reason}")]
    Key {
        /// The path as configured.
        path: String,
        /// What was wrong with it, in terms an operator can act on.
        reason: String,
    },
    /// The three files were all readable and rustls still refused the combination, most often
    /// a key that does not belong to the certificate.
    #[error("building the TLS configuration: {0}")]
    Config(String),
}

/// The peer identities carried by a verified client certificate.
///
/// Every DNS subject alternative name, not just the first: a cert-manager certificate routinely
/// carries `api`, `api.<ns>`, `api.<ns>.svc` and the fully-qualified form, and which one comes
/// first is not something an operator writing `internal.peers.api.san` should have to predict.
#[derive(Clone, Debug, Default)]
pub struct PeerSans(pub Arc<[String]>);

impl PeerSans {
    /// Returns whether `candidate` is one of the names this peer proved.
    #[must_use]
    pub fn contains(&self, candidate: &str) -> bool {
        self.0.iter().any(|s| s == candidate)
    }
}

/// What a connection tells the stack about its peer.
///
/// Carries the socket address so the rate limiter keeps working unchanged, plus the verified
/// names when the connection was mutually authenticated.
#[derive(Clone, Debug)]
pub struct InternalPeer {
    /// The remote socket address, which is what the rate limiter keys on either way.
    pub addr: SocketAddr,
    /// Every DNS name the verified certificate carried. Empty when it carried none, so no
    /// configured peer name can match it.
    pub sans: PeerSans,
}

/// A server configuration that reloads itself when its files change on disk.
#[derive(Debug)]
pub struct ReloadingTls {
    current: ArcSwap<ServerConfig>,
    paths: ResolvedTls,
    /// Modification times the loaded configuration was built from.
    stamps: std::sync::Mutex<Stamps>,
}

/// The mtimes of the three inputs, compared to decide whether a reload is due.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
struct Stamps {
    cert: Option<SystemTime>,
    key: Option<SystemTime>,
    ca: Option<SystemTime>,
}

impl Stamps {
    fn read(paths: &ResolvedTls) -> Self {
        Self {
            cert: mtime(&paths.cert),
            key: mtime(&paths.key),
            ca: mtime(&paths.ca),
        }
    }
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

impl ReloadingTls {
    /// Reads the three files and builds the initial configuration.
    ///
    /// # Errors
    /// [`TlsError::Read`] if a file cannot be read or parsed, [`TlsError::Empty`] if the
    /// certificate or CA file holds nothing usable, and [`TlsError::Config`] if rustls refuses the
    /// combination. `Ok` holds the built configuration.
    pub fn load(paths: &ResolvedTls) -> Result<Self, TlsError> {
        let config = build(paths)?;
        Ok(Self {
            current: ArcSwap::from(config),
            paths: paths.clone(),
            stamps: std::sync::Mutex::new(Stamps::read(paths)),
        })
    }

    /// Returns the configuration in force right now.
    #[must_use]
    pub fn current(&self) -> Arc<ServerConfig> {
        self.current.load_full()
    }

    /// Rebuilds if any input changed, keeping the running configuration if the rebuild fails.
    ///
    /// A failed reload must never take the listener down: a half-written Secret is a transient
    /// state during rotation, and the certificate already in memory stays valid until its own
    /// expiry. Serving on the old material is strictly better than refusing every connection.
    fn reload_if_changed(&self) {
        let fresh = Stamps::read(&self.paths);
        {
            let mut stamps = self
                .stamps
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *stamps == fresh {
                return;
            }
            *stamps = fresh;
        }

        match build(&self.paths) {
            Ok(config) => {
                self.current.store(config);
                tracing::info!("reloaded the internal TLS material after a change on disk");
            }
            Err(e) => tracing::error!(
                error = %e,
                "the internal TLS material changed but could not be loaded; keeping the \
                 configuration already in force"
            ),
        }
    }

    /// Polls for rotation until `shutdown` is cancelled.
    pub async fn watch(self: Arc<Self>, shutdown: CancellationToken) {
        let mut ticker = tokio::time::interval(RELOAD_POLL);
        ticker.tick().await;
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return,
                _ = ticker.tick() => {
                    let this = Arc::clone(&self);
                    // Blocking file I/O off the reactor: three `stat`s and, when something
                    // changed, three reads.
                    if tokio::task::spawn_blocking(move || this.reload_if_changed()).await.is_err() {
                        tracing::warn!("the TLS reload task panicked; retrying next tick");
                    }
                }
            }
        }
    }
}

/// Reads the three files and assembles a client-verifying server configuration.
fn build(paths: &ResolvedTls) -> Result<Arc<ServerConfig>, TlsError> {
    // Before the first rustls call in the function, not left to the caller: every `main`
    // installs the provider too, but this is the one rustls object the workspace builds itself,
    // and the lookup below fails without one.
    crate::crypto::install_default_provider();

    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(&paths.cert)
        .map_err(|e| TlsError::Read {
            path: paths.cert.display().to_string(),
            source: io::Error::other(e),
        })?
        .collect::<Result<_, _>>()
        .map_err(|e| TlsError::Read {
            path: paths.cert.display().to_string(),
            source: io::Error::other(e),
        })?;
    if certs.is_empty() {
        return Err(TlsError::Empty {
            path: paths.cert.display().to_string(),
            want: "certificates",
        });
    }

    let key = PrivateKeyDer::from_pem_file(&paths.key).map_err(|e| TlsError::Read {
        path: paths.key.display().to_string(),
        source: io::Error::other(e),
    })?;

    let mut roots = RootCertStore::empty();
    for anchor in CertificateDer::pem_file_iter(&paths.ca).map_err(|e| TlsError::Read {
        path: paths.ca.display().to_string(),
        source: io::Error::other(e),
    })? {
        let anchor = anchor.map_err(|e| TlsError::Read {
            path: paths.ca.display().to_string(),
            source: io::Error::other(e),
        })?;
        roots
            .add(anchor)
            .map_err(|e| TlsError::Config(e.to_string()))?;
    }
    if roots.is_empty() {
        return Err(TlsError::Empty {
            path: paths.ca.display().to_string(),
            want: "trust anchors",
        });
    }

    // The process-wide provider, not a fresh one: it is what the rest of the stack (reqwest,
    // sqlx) already negotiated with, whoever installed it.
    let provider = CryptoProvider::get_default()
        .ok_or_else(|| TlsError::Config("no rustls crypto provider is installed".to_owned()))?;

    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .map_err(|e| TlsError::Config(e.to_string()))?;

    ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| TlsError::Config(e.to_string()))?
        .with_client_cert_verifier(verifier)
        .with_single_cert(certs, key)
        .map(Arc::new)
        .map_err(|e| TlsError::Config(e.to_string()))
}

/// The PEM bytes an outbound client needs to authenticate itself and verify its peer.
///
/// Raw bytes, not a built client: the two HTTP stacks in this workspace take them
/// differently (`reqwest::Identity::from_pem` wants the chain and key concatenated, `wreq`'s
/// `Identity::from_pkcs8_pem` wants them separate), and neither belongs as a dependency of this
/// crate. Reading the files once, here, is what keeps the *paths* in one place.
#[derive(Clone)]
pub struct ClientMaterial {
    /// The certificate chain, PEM.
    pub cert: Vec<u8>,
    /// The private key, **PKCS#8 PEM** whatever the mounted file held, SEC1 and PKCS#1 included.
    ///
    /// Not a `secrecy` type: it never leaves this struct as text, and the TLS builders that
    /// consume it take `&[u8]`.
    pub key: Vec<u8>,
    /// The authorities a server certificate must chain to, PEM.
    pub ca: Vec<u8>,
}

impl std::fmt::Debug for ClientMaterial {
    /// Hand-written so a `tracing::debug!(?material)` cannot print the private key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientMaterial")
            .field("cert_bytes", &self.cert.len())
            .field("key", &"[REDACTED]")
            .field("ca_bytes", &self.ca.len())
            .finish()
    }
}

/// Reads the three files an outbound mTLS client needs.
///
/// # Errors
/// Returns [`TlsError::Read`] naming whichever path could not be read, or [`TlsError::Key`] when
/// the key is in no format this stack can normalise to PKCS#8.
pub fn client_material(paths: &ResolvedTls) -> Result<ClientMaterial, TlsError> {
    let read = |path: &Path| {
        std::fs::read(path).map_err(|source| TlsError::Read {
            path: path.display().to_string(),
            source,
        })
    };
    Ok(ClientMaterial {
        cert: read(&paths.cert)?,
        key: pkcs8_pem(&read(&paths.key)?, &paths.key)?,
        ca: read(&paths.ca)?,
    })
}

/// `rsaEncryption`, RFC 8017 appendix A.1.
const RSA_ENCRYPTION: pkcs8::ObjectIdentifier =
    pkcs8::ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");

/// `id-ecPublicKey`, RFC 5480 §2.1.1.
const ID_EC_PUBLIC_KEY: pkcs8::ObjectIdentifier =
    pkcs8::ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");

/// Re-encodes a PEM private key as PKCS#8, whatever encoding the operator mounted.
///
/// The three TLS stacks that consume this one file disagree about what a private key may look
/// like. rustls (the internal listener) and reqwest (the api tier) accept PKCS#8, PKCS#1 and
/// SEC1; `wreq::tls::trust::Identity::from_pkcs8_pem`, which the worker's solver hop in
/// `tankovault-fetch` runs on, tests the *first bytes* against the `PRIVATE KEY` banner PKCS#8
/// carries and refuses everything else. cert-manager's default `privateKey.encoding` is PKCS#1,
/// as is `openssl genrsa`, and `openssl ecparam -genkey` writes SEC1, so a mount that satisfies
/// the documented contract and every other consumer would take the worker down at boot with
/// `expected PKCS#8 PEM`. Normalising once, where the file is read, keeps the stacks agreeing.
///
/// Re-encoding an already-PKCS#8 key is deliberate, not a wasted round trip: it also strips a
/// leading `Bag Attributes` preamble or comment, which some tooling emits and which defeats the
/// same prefix test.
///
/// # Errors
/// Returns [`TlsError::Key`] if `pem` holds no private key, or an elliptic-curve key that names
/// no curve (RFC 5480 forbids the implicit and explicit forms, so there is nothing to wrap it
/// with).
fn pkcs8_pem(pem: &[u8], path: &Path) -> Result<Vec<u8>, TlsError> {
    fn encode(info: &pkcs8::PrivateKeyInfoRef<'_>) -> Result<Zeroizing<String>, String> {
        let doc = pkcs8::SecretDocument::try_from(info).map_err(|e| e.to_string())?;
        doc.to_pem(pkcs8::PrivateKeyInfoRef::PEM_LABEL, pkcs8::LineEnding::LF)
            .map_err(|e| e.to_string())
    }

    /// The PKCS#8 `privateKey` field is an `OCTET STRING`, and every encoding below arrives as a
    /// slice; the one conversion lives here.
    ///
    /// Only for keys built from an algorithm identifier and a body. It hard-codes `public_key:
    /// None`, so routing the already-PKCS#8 passthrough through it would silently strip the
    /// public key a v2 key carries.
    fn wrap(
        algorithm: pkcs8::AlgorithmIdentifierRef<'_>,
        private_key: &[u8],
    ) -> Result<Zeroizing<String>, String> {
        encode(&pkcs8::PrivateKeyInfoRef {
            algorithm,
            private_key: pkcs8::der::asn1::OctetStringRef::new(private_key)
                .map_err(|e| e.to_string())?,
            public_key: None,
        })
    }

    /// RFC 5915 §1: the curve moves into the PKCS#8 algorithm identifier, and repeating it
    /// inside the wrapped `ECPrivateKey` is redundant, so it is dropped on the way through.
    fn wrap_sec1(der: &[u8]) -> Result<Zeroizing<String>, String> {
        let mut ec = sec1::EcPrivateKey::from_der(der).map_err(|e| e.to_string())?;
        let curve = ec
            .parameters
            .and_then(sec1::EcParameters::named_curve)
            .ok_or_else(|| "the elliptic-curve key names no curve".to_owned())?;
        ec.parameters = None;
        let inner = Zeroizing::new(ec.to_der().map_err(|e| e.to_string())?);
        wrap(
            pkcs8::AlgorithmIdentifierRef {
                oid: ID_EC_PUBLIC_KEY,
                parameters: Some((&curve).into()),
            },
            &inner,
        )
    }

    let key = PrivateKeyDer::from_pem_slice(pem).map_err(|e| TlsError::Key {
        path: path.display().to_string(),
        reason: e.to_string(),
    })?;

    let normalised = match &key {
        PrivateKeyDer::Pkcs8(key) => pkcs8::PrivateKeyInfoRef::try_from(key.secret_pkcs8_der())
            .map_err(|e| e.to_string())
            .and_then(|info| encode(&info)),
        PrivateKeyDer::Pkcs1(key) => wrap(
            pkcs8::AlgorithmIdentifierRef {
                oid: RSA_ENCRYPTION,
                parameters: Some(pkcs8::der::asn1::AnyRef::NULL),
            },
            key.secret_pkcs1_der(),
        ),
        PrivateKeyDer::Sec1(key) => wrap_sec1(key.secret_sec1_der()),
        // `PrivateKeyDer` is `#[non_exhaustive]`; a variant added upstream is not silently
        // mis-wrapped under one of the algorithm identifiers above.
        _ => Err("unrecognised private key encoding".to_owned()),
    };

    normalised
        .map(|pem| pem.as_bytes().to_vec())
        .map_err(|reason| TlsError::Key {
            path: path.display().to_string(),
            reason,
        })
}

/// Returns every DNS subject alternative name in `cert`.
fn dns_sans(cert: &CertificateDer<'_>) -> Vec<String> {
    use x509_parser::extensions::GeneralName;
    let Ok((_, parsed)) = x509_parser::parse_x509_certificate(cert) else {
        return Vec::new();
    };
    let Ok(Some(san)) = parsed.subject_alternative_name() else {
        return Vec::new();
    };
    san.value
        .general_names
        .iter()
        .filter_map(|name| match name {
            GeneralName::DNSName(dns) => Some((*dns).to_owned()),
            _ => None,
        })
        .collect()
}

/// A listener that yields only connections whose handshake has already completed.
///
/// Handshakes run on their own tasks and are bounded by `HANDSHAKE_TIMEOUT`: performing them
/// inside `accept` would let one slow client stall every other connection to the service.
pub struct TlsListener {
    rx: tokio::sync::mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    local: SocketAddr,
}

impl TlsListener {
    /// Binds `addr` and starts accepting and handshaking in the background.
    ///
    /// # Errors
    /// Returns the bind failure.
    pub async fn bind(addr: &str, tls: Arc<ReloadingTls>) -> io::Result<Self> {
        let listener = TcpListener::bind(addr).await?;
        let local = listener.local_addr()?;
        let (tx, rx) = tokio::sync::mpsc::channel(ACCEPT_BACKLOG);

        tokio::spawn(async move {
            loop {
                let (stream, peer) = match listener.accept().await {
                    Ok(accepted) => accepted,
                    // A per-connection accept error (a peer that vanished, a transient fd
                    // limit) must not end the loop and take the listener with it.
                    Err(e) => {
                        tracing::warn!(error = %e, "accepting an internal connection failed");
                        continue;
                    }
                };

                let acceptor = TlsAcceptor::from(tls.current());
                let tx = tx.clone();
                tokio::spawn(async move {
                    match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await {
                        Ok(Ok(tls_stream)) => {
                            let _ = tx.send((tls_stream, peer)).await;
                        }
                        // Both arms are ordinary on an internal listener that requires client
                        // certificates: a probe or a scanner produces one per connection, so
                        // this is `debug`, not `warn`.
                        Ok(Err(e)) => tracing::debug!(%peer, error = %e, "TLS handshake failed"),
                        Err(_) => tracing::debug!(%peer, "TLS handshake timed out"),
                    }
                });
            }
        });

        Ok(Self { rx, local })
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            if let Some(accepted) = self.rx.recv().await {
                return accepted;
            }
            // The accept task owns the only sender and never returns, so this is unreachable in
            // practice; yielding beats a busy loop if it ever becomes reachable.
            tokio::task::yield_now().await;
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local)
    }
}

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, TlsListener>>
    for InternalPeer
{
    fn connect_info(stream: axum::serve::IncomingStream<'_, TlsListener>) -> Self {
        let addr = *stream.remote_addr();
        // `peer_certificates` is populated only after a successful handshake, and the verifier
        // requires one, so an empty list here means the connection was not mutually
        // authenticated, which `internal_auth` then refuses.
        let sans = stream
            .io()
            .get_ref()
            .1
            .peer_certificates()
            .and_then(<[CertificateDer<'_>]>::first)
            .map_or_default(dns_sans);

        Self {
            addr,
            sans: PeerSans(sans.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A certificate carries several names and the useful one is rarely first. Matching only
    /// `[0]` would make `internal.peers.<name>.san` depend on the order cert-manager happened
    /// to emit, which is not something an operator can see from the manifest they wrote.
    #[test]
    fn peer_sans_matches_any_name_the_certificate_proved() {
        let sans = PeerSans(
            vec![
                "api".to_owned(),
                "api.tankovault".to_owned(),
                "api.tankovault.svc".to_owned(),
            ]
            .into(),
        );
        assert!(sans.contains("api"));
        assert!(sans.contains("api.tankovault.svc"));
        assert!(!sans.contains("worker"));
        assert!(!sans.contains("api.tankovault.svc.cluster.local"));
    }

    /// A certificate with no parseable extensions yields no names instead of panicking.
    #[test]
    fn an_empty_or_unparsable_certificate_yields_no_names_rather_than_panicking() {
        assert_eq!(
            dns_sans(&CertificateDer::from(vec![])),
            Vec::<String>::new()
        );
        assert_eq!(
            dns_sans(&CertificateDer::from(vec![0x30, 0x00])),
            Vec::<String>::new()
        );
    }

    /// Missing files must surface as a named error, not a panic: this runs at boot, and
    /// the operator needs to know *which* of the three paths is wrong.
    #[test]
    fn a_missing_file_names_itself() {
        let err = ReloadingTls::load(&ResolvedTls {
            cert: "/nonexistent/tls.crt".into(),
            key: "/nonexistent/tls.key".into(),
            ca: "/nonexistent/ca.crt".into(),
        })
        .expect_err("nothing is readable there");
        assert!(err.to_string().contains("tls.crt"), "{err}");
    }

    /// `prime256v1`, RFC 5480 §2.1.1.1.1: the curve of the generated key below.
    const PRIME256V1: pkcs8::ObjectIdentifier =
        pkcs8::ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");

    fn pem(label: &str, der: &[u8]) -> Vec<u8> {
        pkcs8::der::pem::encode_string(label, pkcs8::LineEnding::LF, der)
            .expect("the label is valid PEM")
            .into_bytes()
    }

    fn normalise(key: &[u8]) -> Vec<u8> {
        pkcs8_pem(key, Path::new("/tls/tls.key")).expect("the key normalises")
    }

    /// Returns the opening banner `wreq` tests for, assembled from the label, not written out: a
    /// PEM private-key header spelled in full anywhere in the tree is what the secret scan is
    /// looking for, and it cannot tell this one from a leaked key.
    fn banner() -> Vec<u8> {
        format!("-----BEGIN {}-----", pkcs8::PrivateKeyInfoRef::PEM_LABEL).into_bytes()
    }

    /// A SEC1 elliptic-curve key is rewrapped into the PKCS#8 it came from.
    ///
    /// The bug: a SEC1 key, what `openssl ecparam -genkey` and cert-manager's default
    /// `privateKey.encoding` write, took the worker down at boot. The solver client runs on
    /// `wreq`, whose `Identity::from_pkcs8_pem` tests the first bytes of the key against the
    /// PKCS#8 banner and panicked the process with `expected PKCS#8 PEM`, while rustls and
    /// reqwest had already accepted the very same mount.
    ///
    /// The fixture is a real generated key, not a committed one, and the assertion is
    /// byte equality against the PKCS#8 that produced it: an independent implementation decides
    /// what the rewrap should have emitted, down to the algorithm identifier and the stripped
    /// parameters. The result is then loaded through rustls, so it is a key that signs and not
    /// merely a blob with the right header.
    #[test]
    fn a_sec1_elliptic_curve_key_is_rewrapped_into_the_pkcs8_it_came_from() {
        let generated = ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &ring::rand::SystemRandom::new(),
        )
        .expect("a P-256 key generates");
        let expected = pem("PRIVATE KEY", generated.as_ref());

        // The SEC1 file an operator mounts carries the curve inside the structure, which is
        // where `openssl ec` and cert-manager put it and where PKCS#8 does not.
        let info = pkcs8::PrivateKeyInfoRef::try_from(generated.as_ref()).expect("a PKCS#8 key");
        let mut inner =
            sec1::EcPrivateKey::from_der(info.private_key.as_bytes()).expect("a SEC1 key inside");
        inner.parameters = Some(sec1::EcParameters::NamedCurve(PRIME256V1));
        let normalised = normalise(&pem(
            "EC PRIVATE KEY",
            &inner.to_der().expect("the fixture encodes"),
        ));

        assert!(
            normalised.starts_with(&banner()),
            "wreq tests exactly this prefix: {}",
            String::from_utf8_lossy(&normalised)
        );
        assert_eq!(
            normalised, expected,
            "the rewrap is not the original PKCS#8"
        );

        crate::crypto::install_default_provider();
        let parsed = PrivateKeyDer::from_pem_slice(&normalised).expect("the output is a key");
        rustls::crypto::ring::sign::any_supported_type(&parsed).expect("the key is usable");
    }

    /// The RSA half of the same bug: `openssl genrsa` writes PKCS#1, and so does cert-manager
    /// for an RSA certificate. The key bytes are opaque to the rewrap; the algorithm identifier
    /// is the whole of what it decides, and naming the wrong one produces a key no peer can use.
    #[test]
    fn a_pkcs1_rsa_key_is_rewrapped_under_the_rsa_encryption_algorithm_identifier() {
        let pkcs1 = b"an opaque RSAPrivateKey body";
        let normalised = normalise(&pem("RSA PRIVATE KEY", pkcs1));

        assert!(normalised.starts_with(&banner()));
        let parsed = PrivateKeyDer::from_pem_slice(&normalised).expect("the output is a key");
        let info = pkcs8::PrivateKeyInfoRef::try_from(match &parsed {
            PrivateKeyDer::Pkcs8(key) => key.secret_pkcs8_der(),
            other => panic!("expected PKCS#8, got {other:?}"),
        })
        .expect("the output is a PrivateKeyInfo");
        assert_eq!(info.algorithm.oid, RSA_ENCRYPTION);
        assert_eq!(
            info.algorithm.parameters,
            Some(pkcs8::der::asn1::AnyRef::NULL),
            "RFC 8017 A.1 requires the explicit NULL"
        );
        assert_eq!(info.private_key.as_bytes(), pkcs1);
    }

    /// A key that is already PKCS#8 still goes through the rewrap, because the prefix test is on
    /// the *first bytes* of the file: a `Bag Attributes` preamble or a leading comment (both of
    /// which some tooling emits and every PEM parser skips) fails it just as a PKCS#1 key does.
    #[test]
    fn an_already_pkcs8_key_loses_a_preamble_that_would_defeat_the_prefix_test() {
        let inner = pkcs8::PrivateKeyInfoRef {
            algorithm: pkcs8::AlgorithmIdentifierRef {
                oid: RSA_ENCRYPTION,
                parameters: Some(pkcs8::der::asn1::AnyRef::NULL),
            },
            private_key: pkcs8::der::asn1::OctetStringRef::new(b"an opaque RSAPrivateKey body")
                .expect("the fixture encodes"),
            public_key: None,
        };
        let canonical = normalise(
            pkcs8::SecretDocument::try_from(&inner)
                .expect("the fixture encodes")
                .to_pem(pkcs8::PrivateKeyInfoRef::PEM_LABEL, pkcs8::LineEnding::LF)
                .expect("the fixture encodes")
                .as_bytes(),
        );

        let mut with_preamble = b"Bag Attributes\n    friendlyName: worker\n".to_vec();
        with_preamble.extend_from_slice(&canonical);

        assert_eq!(normalise(&with_preamble), canonical);
        assert!(canonical.starts_with(&banner()));
    }

    /// A PKCS#8 **v2** key carries its public key alongside the private one (RFC 5958 §2), and
    /// the rewrap must hand it back unchanged. The passthrough arm is the only path that can:
    /// [`wrap`] hard-codes `public_key: None` because the PKCS#1 and SEC1 bodies it serves have
    /// no PKCS#8-level public key, so a refactor that routed the passthrough through it too
    /// would emit a v1 key that still parses, still signs, and no other assertion here notices.
    #[test]
    fn an_already_pkcs8_v2_key_keeps_the_public_key_it_arrived_with() {
        let generated =
            ring::signature::Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                .expect("an Ed25519 key generates");
        let info = pkcs8::PrivateKeyInfoRef::try_from(generated.as_ref()).expect("a PKCS#8 key");
        assert!(info.public_key.is_some(), "the fixture is not PKCS#8 v2");

        let normalised = normalise(&pem("PRIVATE KEY", generated.as_ref()));
        assert_eq!(normalised, pem("PRIVATE KEY", generated.as_ref()));
    }

    /// The failure has to name the path and stay an error. It is reached while the configuration
    /// resolves, where the operator can still be told which of three mounts is wrong; a panic
    /// there is a crash-looping replica with a message about PEM and no file name in it.
    #[test]
    fn a_key_that_cannot_be_normalised_names_its_path_rather_than_panicking() {
        let err = pkcs8_pem(b"-----BEGIN CERTIFICATE-----\n", Path::new("/tls/tls.key"))
            .expect_err("a certificate is not a private key");
        assert!(err.to_string().contains("/tls/tls.key"), "{err}");
    }
}
