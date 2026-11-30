//! Streams a section's rows into the blob store as NDJSON, hashing and counting on the way.

use std::fmt::Write as _;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use bytes::Bytes;
use dsr_core::{
    BlobKey, BlobStore, ByteStream, JobId, LeaseId, PartRecord, Partition, RowSink, Section,
    SectionError, SubjectRef,
};
use futures::stream;
use sha2::{Digest as _, Sha256};
use tokio::sync::mpsc;

/// Chunks buffered between the section and the blob writer.
const CHANNEL_DEPTH: usize = 4;
/// Rows are batched into chunks of about this many bytes before they are sent.
const CHUNK_BYTES: usize = 64 * 1024;

/// The key of one extract part, written by one claim.
///
/// The lease is part of the key: a worker that lost its lease but has not noticed yet may still
/// finish its write, and under a shared key it would replace the blob the new owner recorded.
/// The store records the winning claim's key; the others are left for job cleanup.
pub(crate) fn part_key(
    job: JobId,
    section: &str,
    seq: u32,
    lease: LeaseId,
) -> Result<BlobKey, SectionError> {
    BlobKey::new(format!(
        "jobs/{job}/sections/{section}/part-{seq:05}.{lease}.ndjson"
    ))
    .map_err(|e| SectionError::permanent(e.to_string()))
}

const WRITER_STOPPED: &str = "blob writer stopped";

struct NdjsonSink {
    tx: mpsc::Sender<io::Result<Bytes>>,
    buf: Vec<u8>,
    hasher: Sha256,
    rows: u64,
    bytes: u64,
    /// Set once the blob writer has stopped taking chunks.
    writer_gone: bool,
}

impl NdjsonSink {
    async fn flush(&mut self) -> Result<(), SectionError> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let chunk = Bytes::from(std::mem::take(&mut self.buf));
        if self.tx.send(Ok(chunk)).await.is_err() {
            self.writer_gone = true;
            return Err(SectionError::transient(WRITER_STOPPED));
        }
        Ok(())
    }
}

#[async_trait]
impl RowSink for NdjsonSink {
    async fn push(&mut self, row: serde_json::Value) -> Result<(), SectionError> {
        if self.tx.is_closed() {
            self.writer_gone = true;
            return Err(SectionError::transient(WRITER_STOPPED));
        }
        let mut line =
            serde_json::to_vec(&row).map_err(|e| SectionError::permanent(format!("row: {e}")))?;
        line.push(b'\n');
        self.hasher.update(&line);
        self.rows += 1;
        self.bytes += u64::try_from(line.len()).unwrap_or(u64::MAX);
        self.buf.extend_from_slice(&line);
        if self.buf.len() >= CHUNK_BYTES {
            self.flush().await?;
        }
        Ok(())
    }
}

/// Extracts one partition into `key` and returns the part to record.
pub(crate) async fn extract_part(
    section: &dyn Section,
    subject: &SubjectRef,
    partition: &Partition,
    blobs: &dyn BlobStore,
    key: BlobKey,
) -> Result<PartRecord, SectionError> {
    let (tx, rx) = mpsc::channel(CHANNEL_DEPTH);
    let body: ByteStream = Box::pin(stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    }));
    let mut sink = NdjsonSink {
        tx,
        buf: Vec::with_capacity(CHUNK_BYTES),
        hasher: Sha256::new(),
        rows: 0,
        bytes: 0,
        writer_gone: false,
    };
    // Set before a section error is sent to the writer, so the writer's failure is read as an
    // effect of it rather than as the cause.
    let section_failed = AtomicBool::new(false);
    let produce = async {
        let mut result = section.extract(subject, partition, &mut sink).await;
        if result.is_ok() {
            result = sink.flush().await;
        }
        if let Err(err) = &result {
            section_failed.store(true, Ordering::Release);
            if !sink.writer_gone {
                // Fails the write, so the blob store discards the partial file.
                let _ = sink
                    .tx
                    .send(Err(io::Error::other(err.message.clone())))
                    .await;
            }
        }
        // Closing the channel ends the body stream.
        let NdjsonSink {
            tx,
            hasher,
            rows,
            bytes,
            writer_gone,
            ..
        } = sink;
        drop(tx);
        (result.map(|()| (hasher, rows, bytes)), writer_gone)
    };
    let mut produce = std::pin::pin!(produce);
    let mut write = std::pin::pin!(blobs.put_stream(&key, body));
    // A writer that fails before the section is done abandons the section at once, unless the
    // section has already failed and is only reporting it.
    let (produced, written) = tokio::select! {
        biased;
        written = &mut write => match written {
            Ok(meta) => (produce.await, Ok(meta)),
            Err(err) if section_failed.load(Ordering::Acquire) => (produce.await, Err(err)),
            Err(err) => {
                return Err(SectionError::transient(format!("blob write: {err}")));
            }
        },
        produced = &mut produce => (produced, write.await),
    };
    let (result, writer_gone) = produced;
    let (hasher, rows, bytes) = match (result, &written) {
        // The writer stopping is a symptom; its own error is the cause.
        (Err(_), Err(cause)) if writer_gone => {
            return Err(SectionError::transient(format!("blob write: {cause}")));
        }
        (result, _) => result?,
    };
    let meta = written.map_err(|e| SectionError::transient(format!("blob write: {e}")))?;
    if meta.bytes != bytes {
        return Err(SectionError::transient(
            "blob size does not match the rows written",
        ));
    }
    Ok(PartRecord {
        blob_key: key.as_str().to_owned(),
        sha256: hex(hasher.finalize().as_ref()),
        rows,
        bytes,
    })
}

/// Lowercase hex of `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
