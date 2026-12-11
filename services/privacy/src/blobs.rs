//! Owns opening the blob store `privacy.blob` names: the filesystem root or an S3-compatible
//! bucket. The API opens the same store from the same settings to serve downloads.

use std::sync::Arc;

use anyhow::Context as _;
use tabula_blob::{FsBlobStore, ObjectBlobStore, S3Settings};
use tabula_core::{BlobKey, BlobStore, KeyFanout};
use tankovault_config::{BlobBackend, PrivacyBlobConfig};

/// How the filesystem root is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Created if missing, and stale temporary files swept: the writer.
    ReadWrite,
    /// Must exist, and nothing is written: a reader such as `xtask privacy reapply-erasures`.
    ReadOnly,
}

/// The S3 settings `blob` describes.
///
/// # Errors
/// A prefix that is not a valid blob key.
pub fn s3_settings(blob: &PrivacyBlobConfig) -> anyhow::Result<S3Settings> {
    let mut settings = S3Settings::new(
        blob.region.clone(),
        blob.bucket.clone(),
        blob.access_key_id.clone(),
        blob.secret_access_key.clone(),
    )
    .with_path_style(blob.path_style);
    if let Some(endpoint) = blob.endpoint.as_deref().filter(|e| !e.trim().is_empty()) {
        settings = settings.with_endpoint(endpoint.trim());
    }
    if let Some(prefix) = blob.prefix.as_deref().filter(|p| !p.is_empty()) {
        let prefix = BlobKey::new(prefix.trim_matches('/')).with_context(|| {
            format!("privacy.blob.prefix {prefix:?}: lowercase letters, digits, `.`, `_`, `-`, `/`")
        })?;
        settings = settings.with_prefix(prefix);
    }
    Ok(settings)
}

/// Opens the store `blob` selects; `root` is the filesystem backend's directory.
///
/// Keys are spread over 256 prefixes ([`KeyFanout`]) on every backend, so object stores that
/// limit the request rate per prefix are not throttled. The store must have started empty with
/// it: blobs written without fanout are not found with it.
///
/// # Errors
/// Invalid settings, or a root that cannot be created or opened.
pub fn open(
    blob: &PrivacyBlobConfig,
    root: &str,
    access: Access,
) -> anyhow::Result<Arc<dyn BlobStore>> {
    blob.validate()?;
    let store: Arc<dyn BlobStore> = match blob.backend {
        BlobBackend::Filesystem => {
            let store = match access {
                Access::ReadWrite => FsBlobStore::new(root),
                Access::ReadOnly => FsBlobStore::open_read_only(root),
            }
            .with_context(|| format!("opening the blob root {root:?}"))?;
            Arc::new(store)
        }
        BlobBackend::S3 => Arc::new(
            ObjectBlobStore::s3(&s3_settings(blob)?)
                .with_context(|| format!("configuring the S3 bucket {:?}", blob.bucket))?,
        ),
    };
    Ok(Arc::new(KeyFanout::new(store)))
}
