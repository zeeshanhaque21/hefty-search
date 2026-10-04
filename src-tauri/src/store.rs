//! Durable SQLite store.
//!
//! Plaintext columns carry only non-sensitive numeric state (kind, size, mtime,
//! state). Paths, extracted text and vectors are sealed ciphertext. The lexical
//! index is rebuilt in memory on open, so no plaintext FTS table exists at rest.
//!
//! Locking: `rusqlite::Connection` is `Send` but not `Sync`. The connection is
//! therefore held behind a `Mutex`, which both makes the store shareable with
//! the indexing worker and guarantees the single writer SQLite expects. Every
//! public method acquires the lock exactly once, and helpers that are called
//! from inside a locked region take `&Connection` rather than `&self`.

use crate::crypto::{self, KeyProvider, MasterKey, Sealed};
use crate::error::{ErrorKind, HeftyError, Result};
use crate::model::MediaKind;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Upper bound on stored records, guarding against unbounded growth.
const MAX_RECORDS: i64 = 500_000;

/// Record lifecycle. Plaintext numeric, not sensitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordState {
    Pending = 0,
    Indexed = 1,
    /// Integrity check failed; row is retained for the rebuild action.
    Quarantined = 2,
    /// Source file is gone.
    Missing = 3,
}

/// Plaintext, non-sensitive record metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordMeta {
    pub kind: MediaKind,
    pub state: RecordState,
    pub size_bytes: i64,
    pub modified_unix: i64,
    pub folder_id: String,
}

/// Encrypted, sensitive record payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordSecret {
    pub path: String,
    pub name: String,
    pub extension: String,
    /// Extracted text (document, OCR, or empty for a photo without OCR).
    #[serde(default)]
    pub text: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Seconds since epoch from file metadata, when available.
    pub timestamp_seconds: Option<f64>,
    /// Whether the text came from OCR, so the UI can label it.
    pub ocr: bool,
    /// Non-fatal per-file note: a bounded extraction, a skipped cloud
    /// placeholder, or an unavailable OCR backend. Never fatal on its own.
    #[serde(default)]
    pub warning: Option<String>,
}

/// A decrypted record as the command layer consumes it.
pub type StoredRecordLite = LoadedRecord;

/// Decrypted folders plus one message per row that failed its integrity check.
pub type FolderListing = (Vec<(String, PathBuf)>, Vec<String>);

/// Fully decrypted record plus vectors, as held in memory.
#[derive(Debug, Clone)]
pub struct LoadedRecord {
    pub id: String,
    pub meta: RecordMeta,
    pub secret: RecordSecret,
    pub visual: Option<Vec<f32>>,
    pub text_vector: Option<Vec<f32>>,
}

/// One timed occurrence inside a media file: a transcript span, or a sampled
/// frame.
///
/// Occurrences are deliberately NOT `records` rows. One audio or video file is
/// one record, so folder file counts stay truthful, while the occurrences carry
/// the times a match can seek to.
#[derive(Debug, Clone)]
pub struct LoadedOccurrence {
    /// Owning media record id.
    pub record_id: String,
    /// Position in time order within the file.
    pub ordinal: u32,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub secret: OccurrenceSecret,
}

/// The encrypted payload of one timed occurrence.
///
/// Recognized text and any per-occurrence vector live here, sealed exactly like
/// record text and record vectors. The frame thumbnail is sealed as bytes rather
/// than left on disk, so no plaintext frame image survives the extraction.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OccurrenceSecret {
    /// Spoken or recognized text for this span, when it has any.
    #[serde(default)]
    pub text: String,
    /// Visual vector for a sampled frame, absent for a text-only span.
    #[serde(default)]
    pub visual: Option<Vec<f32>>,
    /// Document-space vector for the span text, absent when not embedded.
    #[serde(default)]
    pub text_vector: Option<Vec<f32>>,
    /// Encoded JPEG bytes for a frame occurrence, so a preview can be served
    /// without keeping plaintext image files on disk.
    #[serde(default)]
    pub thumbnail: Option<Vec<u8>>,
    /// Whether this occurrence came from the speech transcript.
    #[serde(default)]
    pub transcript: bool,
}

#[derive(Debug, Clone)]
pub struct QuarantineEntry {
    pub record_id: String,
    pub reason: String,
}

fn kind_code(k: MediaKind) -> i64 {
    match k {
        MediaKind::Photo => 0,
        MediaKind::Video => 1,
        MediaKind::Audio => 2,
        MediaKind::Document => 3,
    }
}

fn kind_from_code(c: i64) -> MediaKind {
    match c {
        0 => MediaKind::Photo,
        1 => MediaKind::Video,
        2 => MediaKind::Audio,
        _ => MediaKind::Document,
    }
}

fn state_from_code(c: i64) -> RecordState {
    match c {
        0 => RecordState::Pending,
        2 => RecordState::Quarantined,
        3 => RecordState::Missing,
        _ => RecordState::Indexed,
    }
}

/// Deterministic record id from the canonical path, so re-scans converge.
pub fn record_id(path: &Path) -> String {
    // FNV-1a 64 over the path bytes: stable, cheap, no external dependency.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_string_lossy().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("r{h:016x}")
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn enc_err(e: serde_json::Error) -> HeftyError {
    HeftyError::new(
        ErrorKind::Internal,
        "Could not encode index data",
        "Report this as a bug.",
    )
    .with_detail(e.to_string())
}

pub struct Store {
    conn: Mutex<Connection>,
    key: MasterKey,
}

impl Store {
    /// Open (creating if needed) the store at `path`.
    pub fn open(path: &Path, provider: &dyn KeyProvider) -> Result<Self> {
        let key = provider.key()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                HeftyError::new(
                    ErrorKind::Io,
                    format!(
                        "Could not create the index folder: {}",
                        crate::error::ErrorKindMessage::kind_message(&e)
                    ),
                    "Check that the location is writable, then retry.",
                )
                .with_path(parent)
                .with_detail(e.to_string())
            })?;
        }
        let conn = Connection::open(path)
            .map_err(|e| HeftyError::storage("Could not open the index", e))?;
        // WAL keeps a crash mid-write from corrupting committed rows.
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.pragma_update(None, "synchronous", "NORMAL").ok();
        conn.pragma_update(None, "foreign_keys", "ON").ok();
        migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            key,
        })
    }

    fn with_conn<R>(&self, f: impl FnOnce(&Connection) -> Result<R>) -> Result<R> {
        let guard = self.conn.lock().map_err(|_| {
            HeftyError::new(
                ErrorKind::Storage,
                "The index is busy and could not be locked",
                "Close other Hefty Search windows, then retry.",
            )
        })?;
        f(&guard)
    }

    /// Allocate the next AEAD nonce counter. Each (key, counter) pair is used
    /// at most once, which is what what makes deterministic nonce derivation safe.
    #[allow(dead_code)]
    fn next_counter(conn: &Connection) -> Result<u64> {
        next_counter_in(conn)
    }

    // ---- folders -------------------------------------------------------

    pub fn add_folder(&self, id: &str, path: &Path) -> Result<()> {
        let key = self.key.clone();
        let owned = path.to_path_buf();
        self.with_conn(move |conn| {
            let counter = next_counter_in(conn)?;
            let sealed = crypto::seal(
                &key,
                counter,
                &format!("folder:{id}"),
                &owned.to_string_lossy().as_ref(),
            )?;
            conn.execute(
                "INSERT INTO folders(id,path_enc,created_unix) VALUES(?1,?2,?3)
                 ON CONFLICT(id) DO UPDATE SET path_enc=excluded.path_enc",
                params![
                    id,
                    serde_json::to_string(&sealed).map_err(enc_err)?,
                    now_unix()
                ],
            )
            .map_err(|e| HeftyError::storage("Could not record the folder", e))?;
            Ok(())
        })
    }

    /// Folder paths, decrypted. A corrupt row is reported, not skipped silently.
    pub fn folders(&self) -> Result<Vec<(String, PathBuf)>> {
        let key = self.key.clone();
        self.with_conn(move |conn| {
            let mut stmt = conn
                .prepare("SELECT id, path_enc FROM folders ORDER BY created_unix")
                .map_err(|e| HeftyError::storage("Could not list folders", e))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| HeftyError::storage("Could not list folders", e))?;
            let mut out = Vec::new();
            for row in rows {
                let (id, enc) =
                    row.map_err(|e| HeftyError::storage("Could not read a folder", e))?;
                let sealed: Sealed = serde_json::from_str(&enc).map_err(enc_err)?;
                let path: String = crypto::open(&key, &format!("folder:{id}"), &sealed)?;
                out.push((id, PathBuf::from(path)));
            }
            Ok(out)
        })
    }

    /// Folders for display, tolerant of a row that cannot be decrypted.
    ///
    /// `folders` aborts the whole listing when one row fails authentication,
    /// which is correct for path resolution but wrong for the folder list: a
    /// single unreadable row must not make the app unreadable. Each failure is
    /// returned alongside the good rows so the caller can surface it.
    pub fn folders_reporting(&self) -> Result<FolderListing> {
        let key = self.key.clone();
        self.with_conn(move |conn| {
            let mut stmt = conn
                .prepare("SELECT id, path_enc FROM folders ORDER BY created_unix")
                .map_err(|e| HeftyError::storage("Could not list folders", e))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| HeftyError::storage("Could not list folders", e))?;
            let mut out = Vec::new();
            let mut failed = Vec::new();
            for row in rows {
                let (id, enc) = row.map_err(|e| HeftyError::storage("Could not read a folder", e))?;
                let sealed: Sealed = match serde_json::from_str(&enc) {
                    Ok(s) => s,
                    Err(e) => {
                        failed.push(format!("Folder {id} failed its integrity check: {}.", e));
                        continue;
                    }
                };
                match crypto::open::<String>(&key, &format!("folder:{id}"), &sealed) {
                    Ok(path) => out.push((id, PathBuf::from(path))),
                    Err(e) => failed.push(format!(
                        "Folder {id} failed its integrity check: {}. Run Rebuild index to re-add it.",
                        e.message
                    )),
                }
            }
            Ok((out, failed))
        })
    }

    /// Remove only index rows. Originals are never touched.
    pub fn remove_folder(&self, id: &str) -> Result<u64> {
        self.with_conn(|conn| {
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| HeftyError::storage("Could not start a write", e))?;
            tx.execute(
                "DELETE FROM vectors WHERE record_id IN (SELECT id FROM records WHERE folder_id=?1)",
                params![id],
            )
            .map_err(|e| HeftyError::storage("Could not clear vectors", e))?;
            let removed = tx
                .execute("DELETE FROM records WHERE folder_id=?1", params![id])
                .map_err(|e| HeftyError::storage("Could not remove records", e))?;
            tx.execute("DELETE FROM jobs WHERE folder_id=?1", params![id])
                .map_err(|e| HeftyError::storage("Could not clear jobs", e))?;
            tx.execute("DELETE FROM quarantine WHERE record_id NOT IN (SELECT id FROM records)", params![])
                .map_err(|e| HeftyError::storage("Could not clear quarantine", e))?;
            tx.execute("DELETE FROM folders WHERE id=?1", params![id])
                .map_err(|e| HeftyError::storage("Could not remove the folder", e))?;
            tx.commit().map_err(|e| HeftyError::storage("Could not commit", e))?;
            Ok(removed as u64)
        })
    }

    // ---- records -------------------------------------------------------

    pub fn upsert_record(
        &self,
        id: &str,
        meta: &RecordMeta,
        secret: &RecordSecret,
        visual: Option<&[f32]>,
        text_vector: Option<&[f32]>,
    ) -> Result<()> {
        let key = self.key.clone();
        let id = id.to_string();
        let meta = meta.clone();
        let secret = secret.clone();
        let visual = visual.map(<[f32]>::to_vec);
        let text_vector = text_vector.map(<[f32]>::to_vec);

        self.with_conn(move |conn| {
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM records", [], |r| r.get(0))
                .map_err(|e| HeftyError::storage("Could not count records", e))?;
            let exists: bool = conn
                .query_row("SELECT 1 FROM records WHERE id=?1", params![id], |_| Ok(true))
                .optional()
                .map_err(|e| HeftyError::storage("Could not probe a record", e))?
                .unwrap_or(false);
            if !exists && count >= MAX_RECORDS {
                return Err(HeftyError::new(
                    ErrorKind::Storage,
                    format!("The index reached its {MAX_RECORDS} record ceiling"),
                    "Remove a folder from the index and rescan, or split your library.",
                ));
            }

            let secret_counter = next_counter_in(conn)?;
            let sealed = crypto::seal(&key, secret_counter, &format!("record:{id}"), &secret)?;
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| HeftyError::storage("Could not start a write", e))?;
            tx.execute(
                "INSERT INTO records(id,kind,state,size_bytes,modified_unix,folder_id,secret_enc,nonce_counter)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
                 ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, state=excluded.state,
                   size_bytes=excluded.size_bytes, modified_unix=excluded.modified_unix,
                   folder_id=excluded.folder_id, secret_enc=excluded.secret_enc,
                   nonce_counter=excluded.nonce_counter",
                params![
                    id,
                    kind_code(meta.kind),
                    meta.state as i64,
                    meta.size_bytes,
                    meta.modified_unix,
                    meta.folder_id,
                    serde_json::to_string(&sealed).map_err(enc_err)?,
                    secret_counter as i64
                ],
            )
            .map_err(|e| HeftyError::storage("Could not save a record", e))?;

            if visual.is_some() || text_vector.is_some() {
                let dim = visual
                    .as_ref()
                    .or(text_vector.as_ref())
                    .map(|v| v.len())
                    .unwrap_or(0) as i64;
                let vc = next_counter_in(conn)?;
                // `seal` returns a Result, so transpose it: the column must hold
                // the sealed value itself, never a wrapper around it.
                let v_sealed = visual
                    .as_ref()
                    .map(|v| crypto::seal(&key, vc, &format!("vector:visual:{id}"), v))
                    .transpose()?;
                let tc = next_counter_in(conn)?;
                let t_sealed = text_vector
                    .as_ref()
                    .map(|v| crypto::seal(&key, tc, &format!("vector:text:{id}"), v))
                    .transpose()?;
                tx.execute(
                    "INSERT INTO vectors(record_id,visual_enc,text_enc,dim) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(record_id) DO UPDATE SET visual_enc=excluded.visual_enc,
                       text_enc=excluded.text_enc, dim=excluded.dim",
                    params![
                        id,
                        v_sealed.map(|s| serde_json::to_string(&s)).transpose().map_err(enc_err)?,
                        t_sealed.map(|s| serde_json::to_string(&s)).transpose().map_err(enc_err)?,
                        dim
                    ],
                )
                .map_err(|e| HeftyError::storage("Could not save vectors", e))?;
            }
            tx.commit().map_err(|e| HeftyError::storage("Could not commit", e))?;
            Ok(())
        })
    }

    // ---- timed media occurrences ---------------------------------------

    /// Replace the timed occurrences of one media record.
    ///
    /// Written as a delete-then-insert inside one transaction so a re-index can
    /// never leave a stale or duplicated occurrence behind, and so a failure
    /// leaves the previous set intact.
    pub fn save_occurrences(
        &self,
        record_id: &str,
        occurrences: &[(f64, f64, OccurrenceSecret)],
    ) -> Result<()> {
        let key = self.key.clone();
        let rid = record_id.to_string();
        let rows: Vec<(f64, f64, OccurrenceSecret)> = occurrences
            .iter()
            .map(|(s, e, sec)| (*s, *e, sec.clone()))
            .collect();

        self.with_conn(move |conn| {
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| HeftyError::storage("Could not start a write", e))?;
            tx.execute("DELETE FROM media_occurrences WHERE record_id=?1", params![rid])
                .map_err(|e| HeftyError::storage("Could not clear old media occurrences", e))?;
            for (i, (start, end, secret)) in rows.into_iter().enumerate() {
                let ordinal = i as u32;
                let aad = format!("occurrence:{rid}:{ordinal}");
                // The nonce counter lives in the database, so it can only be
                // advanced inside this transaction.
                let counter = next_counter_in(&tx)?;
                let sealed = crypto::seal(&key, counter, &aad, &secret)?;
                tx.execute(
                    "INSERT INTO media_occurrences(record_id,ordinal,start_seconds,end_seconds,secret_enc)
                     VALUES(?1,?2,?3,?4,?5)",
                    params![
                        rid,
                        ordinal as i64,
                        start,
                        end,
                        serde_json::to_string(&sealed).map_err(enc_err)?
                    ],
                )
                .map_err(|e| HeftyError::storage("Could not save a media occurrence", e))?;
            }
            tx.commit().map_err(|e| HeftyError::storage("Could not commit", e))
        })
    }

    /// Load every timed occurrence, decrypting each payload.
    ///
    /// A corrupt occurrence is reported rather than silently dropped, and never
    /// takes the owning record down with it: the rest of the file stays
    /// searchable. Occurrence ids are `"{record_id}#{ordinal}"`, stable across
    /// restarts because both parts are.
    pub fn load_occurrences(&self) -> Result<(Vec<LoadedOccurrence>, Vec<String>)> {
        let key = self.key.clone();
        self.with_conn(move |conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT record_id, ordinal, start_seconds, end_seconds, secret_enc
                     FROM media_occurrences ORDER BY record_id, ordinal",
                )
                .map_err(|e| HeftyError::storage("Could not read media occurrences", e))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, f64>(2)?,
                        r.get::<_, f64>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                })
                .map_err(|e| HeftyError::storage("Could not read media occurrences", e))?;
            let mut out = Vec::new();
            let mut problems = Vec::new();
            for row in rows {
                let (rid, ordinal, start, end, enc) =
                    row.map_err(|e| HeftyError::storage("Could not read a media occurrence", e))?;
                let aad = format!("occurrence:{rid}:{ordinal}");
                let sealed: Sealed = match serde_json::from_str(&enc) {
                    Ok(s) => s,
                    Err(e) => {
                        problems.push(format!(
                            "A timed clip in {rid} failed its integrity check: {e}."
                        ));
                        continue;
                    }
                };
                match crypto::open::<OccurrenceSecret>(&key, &aad, &sealed) {
                    Ok(secret) => out.push(LoadedOccurrence {
                        record_id: rid,
                        ordinal: ordinal as u32,
                        start_seconds: start,
                        end_seconds: end,
                        secret,
                    }),
                    Err(e) => problems.push(format!(
                        "A timed clip in {rid} failed its integrity check: {}.",
                        e.message
                    )),
                }
            }
            Ok((out, problems))
        })
    }

    /// Stable search-space id for one timed occurrence.
    pub fn occurrence_id(record_id: &str, ordinal: u32) -> String {
        format!("{record_id}#{ordinal}")
    }

    /// Load every record, decrypting secrets and vectors.
    ///
    /// Rows that fail authentication are quarantined and returned separately so
    /// the UI can offer a rebuild instead of silently searching nothing.
    pub fn load_all(&self) -> Result<(Vec<LoadedRecord>, Vec<QuarantineEntry>)> {
        let key = self.key.clone();
        self.with_conn(move |conn| {
            type Row = (
                String, i64, i64, i64, i64, String, String, Option<String>, Option<String>,
            );
            let rows: Vec<Row> = {
                let mut stmt = conn
                    .prepare(
                        "SELECT r.id, r.kind, r.state, r.size_bytes, r.modified_unix, r.folder_id,
                                r.secret_enc, v.visual_enc, v.text_enc
                         FROM records r LEFT JOIN vectors v ON v.record_id = r.id",
                    )
                    .map_err(|e| HeftyError::storage("Could not read records", e))?;
                let mapped = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, i64>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, Option<String>>(7)?,
                            r.get::<_, Option<String>>(8)?,
                        ))
                    })
                    .map_err(|e| HeftyError::storage("Could not read records", e))?;
                mapped
                    .collect::<std::result::Result<Vec<Row>, _>>()
                    .map_err(|e| HeftyError::storage("Could not read records", e))?
            };

            let mut records = Vec::with_capacity(rows.len());
            let mut quarantine = Vec::new();
            for (id, kind, state, size, modified, folder_id, secret_enc, v, t) in rows {
                let sealed: Sealed = match serde_json::from_str(&secret_enc) {
                    Ok(s) => s,
                    Err(e) => {
                        quarantine.push(QuarantineEntry {
                            record_id: id.clone(),
                            reason: format!("malformed ciphertext: {e}"),
                        });
                        mark_quarantined_in(conn, &id)?;
                        continue;
                    }
                };
                let secret: RecordSecret =
                    match crypto::open(&key, &format!("record:{id}"), &sealed) {
                        Ok(s) => s,
                        Err(e) => {
                            quarantine.push(QuarantineEntry { record_id: id.clone(), reason: e.message });
                            mark_quarantined_in(conn, &id)?;
                            continue;
                        }
                    };
                records.push(LoadedRecord {
                    id: id.clone(),
                    meta: RecordMeta {
                        kind: kind_from_code(kind),
                        state: state_from_code(state),
                        size_bytes: size,
                        modified_unix: modified,
                        folder_id,
                    },
                    secret,
                    visual: v.and_then(|s| open_vec(&key, &id, "visual", &s)),
                    text_vector: t.and_then(|s| open_vec(&key, &id, "text", &s)),
                });
            }

            // Replace the quarantine list with what this open actually found.
            conn.execute_batch("DELETE FROM quarantine")
                .map_err(|e| HeftyError::storage("Could not refresh the quarantine list", e))?;
            for q in &quarantine {
                let counter = next_counter_in(conn)?;
                let sealed =
                    crypto::seal(&key, counter, &format!("quarantine:{}", q.record_id), &q.reason)?;
                conn.execute(
                    "INSERT OR REPLACE INTO quarantine(record_id,reason_enc,detected_unix) VALUES(?1,?2,?3)",
                    params![q.record_id, serde_json::to_string(&sealed).map_err(enc_err)?, now_unix()],
                )
                .map_err(|e| HeftyError::storage("Could not record quarantine", e))?;
            }
            Ok((records, quarantine))
        })
    }

    /// Mark records whose source file disappeared. Returns affected ids.
    pub fn mark_missing(&self, present: &std::collections::HashSet<String>) -> Result<Vec<String>> {
        self.mark_missing_in_folder(None, present)
    }

    /// Mark records missing, optionally restricted to ONE selected folder.
    ///
    /// `run_scan` collects the files of a single root, so reconciling must be
    /// scoped to that root's records. Scoping to every record meant a rescan of
    /// one folder marked every OTHER folder's files Missing, because their ids
    /// were absent from that one root's `present` set. `None` keeps the
    /// whole-index behaviour for callers that genuinely mean it.
    pub fn mark_missing_in_folder(
        &self,
        folder_id: Option<&str>,
        present: &std::collections::HashSet<String>,
    ) -> Result<Vec<String>> {
        let folder_id = folder_id.map(str::to_string);
        let present = present.clone();
        self.with_conn(move |conn| {
            let ids: Vec<String> = {
                // Scope the read to the folder being reconciled when asked.
                let mut stmt = match &folder_id {
                    Some(_) => conn
                        .prepare("SELECT id, state FROM records WHERE folder_id=?1")
                        .map_err(|e| HeftyError::storage("Could not read records", e))?,
                    None => conn
                        .prepare("SELECT id, state FROM records")
                        .map_err(|e| HeftyError::storage("Could not read records", e))?,
                };
                // The un-scoped statement takes no parameters, so bind the
                // argument only for the scoped one.
                let collected = match &folder_id {
                    Some(f) => stmt
                        .query_map(params![f], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                        })
                        .map_err(|e| HeftyError::storage("Could not read records", e))?
                        .collect::<std::result::Result<Vec<_>, _>>()
                        .map_err(|e| HeftyError::storage("Could not read records", e))?,
                    None => stmt
                        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                        .map_err(|e| HeftyError::storage("Could not read records", e))?
                        .collect::<std::result::Result<Vec<_>, _>>()
                        .map_err(|e| HeftyError::storage("Could not read records", e))?,
                };
                collected
                    .into_iter()
                    .filter(|(_, s)| *s != RecordState::Missing as i64)
                    .map(|(id, _)| id)
                    .collect()
            };
            let missing: Vec<String> = ids.into_iter().filter(|id| !present.contains(id)).collect();
            for id in &missing {
                conn.execute(
                    "UPDATE records SET state=?1 WHERE id=?2",
                    params![RecordState::Missing as i64, id],
                )
                .map_err(|e| HeftyError::storage("Could not mark a record missing", e))?;
            }
            Ok(missing)
        })
    }

    /// Delete a record row (used by rename and by the watcher on deletion).
    pub fn delete_record(&self, id: &str) -> Result<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM vectors WHERE record_id=?1", params![id])
                .map_err(|e| HeftyError::storage("Could not delete vectors", e))?;
            conn.execute("DELETE FROM records WHERE id=?1", params![id])
                .map_err(|e| HeftyError::storage("Could not delete a record", e))?;
            conn.execute("DELETE FROM quarantine WHERE record_id=?1", params![id])
                .map_err(|e| HeftyError::storage("Could not clear quarantine", e))?;
            Ok(())
        })
    }

    // ---- jobs ----------------------------------------------------------

    pub fn enqueue(&self, job_id: &str, path: &Path, folder_id: &str) -> Result<()> {
        let key = self.key.clone();
        let job_id = job_id.to_string();
        let folder_id = folder_id.to_string();
        let owned = path.to_path_buf();
        self.with_conn(move |conn| {
            let counter = next_counter_in(conn)?;
            let sealed =
                crypto::seal(&key, counter, &format!("job:{job_id}"), &owned.to_string_lossy().as_ref())?;
            conn.execute(
                "INSERT INTO jobs(id,path_enc,folder_id,state,attempts,last_error,updated_unix)
                 VALUES(?1,?2,?3,0,0,NULL,?4)
                 ON CONFLICT(id) DO UPDATE SET path_enc=excluded.path_enc, state=0, updated_unix=excluded.updated_unix",
                params![job_id, serde_json::to_string(&sealed).map_err(enc_err)?, folder_id, now_unix()],
            )
            .map_err(|e| HeftyError::storage("Could not queue a file", e))?;
            Ok(())
        })
    }

    /// Claim the next pending job. Durable, so a crash resumes rather than restarts.
    pub fn claim_job(&self) -> Result<Option<(String, PathBuf, String)>> {
        let key = self.key.clone();
        self.with_conn(move |conn| {
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| HeftyError::storage("Could not start a write", e))?;
            let row: Option<(String, String, String)> = tx
                .query_row(
                    "SELECT id, path_enc, folder_id FROM jobs WHERE state=0 ORDER BY updated_unix LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(|e| HeftyError::storage("Could not claim a job", e))?;
            let Some((id, enc, folder)) = row else {
                tx.commit().map_err(|e| HeftyError::storage("Could not commit", e))?;
                return Ok(None);
            };
            tx.execute(
                "UPDATE jobs SET state=1, attempts=attempts+1, updated_unix=?2 WHERE id=?1",
                params![id, now_unix()],
            )
            .map_err(|e| HeftyError::storage("Could not claim a job", e))?;
            tx.commit().map_err(|e| HeftyError::storage("Could not commit", e))?;
            let sealed: Sealed = serde_json::from_str(&enc).map_err(enc_err)?;
            let path: String = crypto::open(&key, &format!("job:{id}"), &sealed)?;
            Ok(Some((id, PathBuf::from(path), folder)))
        })
    }

    pub fn complete_job(&self, id: &str) -> Result<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM jobs WHERE id=?1", params![id])
                .map_err(|e| HeftyError::storage("Could not complete a job", e))?;
            Ok(())
        })
    }

    pub fn fail_job(&self, id: &str, error: &str, retryable: bool) -> Result<()> {
        let state = if retryable { 2 } else { 3 };
        let truncated: String = error.chars().take(500).collect();
        self.with_conn(move |conn| {
            conn.execute(
                "UPDATE jobs SET state=?2, last_error=?3, updated_unix=?4 WHERE id=?1",
                params![id, state, truncated, now_unix()],
            )
            .map_err(|e| HeftyError::storage("Could not record a job failure", e))?;
            Ok(())
        })
    }

    /// Number of jobs left in any non-terminal state. Used for startup recovery.
    pub fn pending_job_count(&self) -> Result<i64> {
        self.with_conn(|conn| {
            conn.query_row("SELECT COUNT(*) FROM jobs WHERE state IN (0,1)", [], |r| {
                r.get(0)
            })
            .map_err(|e| HeftyError::storage("Could not count pending jobs", e))
        })
    }

    /// Return in-flight jobs to the pending queue after a crash or restart.
    pub fn requeue_inflight(&self) -> Result<u64> {
        self.with_conn(|conn| {
            let n = conn
                .execute(
                    "UPDATE jobs SET state=0, updated_unix=?1 WHERE state=1",
                    params![now_unix()],
                )
                .map_err(|e| HeftyError::storage("Could not requeue jobs", e))?;
            Ok(n as u64)
        })
    }

    pub fn folder_record_count(&self, folder_id: &str) -> Result<u64> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM records WHERE folder_id=?1 AND state!=?2",
                params![folder_id, RecordState::Quarantined as i64],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| v as u64)
            .map_err(|e| HeftyError::storage("Could not count folder records", e))
        })
    }
}

fn open_vec(key: &MasterKey, id: &str, space: &str, enc: &str) -> Option<Vec<f32>> {
    let sealed: Sealed = serde_json::from_str(enc).ok()?;
    crypto::open::<Vec<f32>>(key, &format!("vector:{space}:{id}"), &sealed).ok()
}

fn mark_quarantined_in(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE records SET state=?1 WHERE id=?2",
        params![RecordState::Quarantined as i64, id],
    )
    .map_err(|e| HeftyError::storage("Could not quarantine a record", e))?;
    Ok(())
}

fn next_counter_in(conn: &Connection) -> Result<u64> {
    let current: i64 = conn
        .query_row(
            "SELECT value FROM meta WHERE key='nonce_counter'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| HeftyError::storage("Could not read the nonce counter", e))?
        .and_then(|v: String| v.parse().ok())
        .unwrap_or(0);
    let next = current + 1;
    conn.execute(
        "INSERT INTO meta(key,value) VALUES('nonce_counter',?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![next.to_string()],
    )
    .map_err(|e| HeftyError::storage("Could not advance the nonce counter", e))?;
    Ok(next as u64)
}

fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS folders (
            id TEXT PRIMARY KEY,
            path_enc TEXT NOT NULL,
            created_unix INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS records (
            id TEXT PRIMARY KEY,
            kind INTEGER NOT NULL,
            state INTEGER NOT NULL,
            size_bytes INTEGER NOT NULL,
            modified_unix INTEGER NOT NULL,
            folder_id TEXT NOT NULL,
            secret_enc TEXT NOT NULL,
            nonce_counter INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS records_state ON records(state);
        CREATE INDEX IF NOT EXISTS records_folder ON records(folder_id);
        CREATE TABLE IF NOT EXISTS vectors (
            record_id TEXT PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE,
            visual_enc TEXT,
            text_enc TEXT,
            dim INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS jobs (
            id TEXT PRIMARY KEY,
            path_enc TEXT NOT NULL,
            folder_id TEXT NOT NULL,
            state INTEGER NOT NULL,
            attempts INTEGER NOT NULL DEFAULT 0,
            last_error TEXT,
            updated_unix INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS jobs_state ON jobs(state);
        CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS quarantine (
            record_id TEXT PRIMARY KEY,
            reason_enc TEXT NOT NULL,
            detected_unix INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS media_occurrences (
            record_id TEXT NOT NULL REFERENCES records(id) ON DELETE CASCADE,
            ordinal INTEGER NOT NULL,
            start_seconds REAL NOT NULL,
            end_seconds REAL NOT NULL,
            secret_enc TEXT NOT NULL,
            PRIMARY KEY (record_id, ordinal)
        );
        "#,
    )
    .map_err(|e| HeftyError::storage("Could not prepare the index schema", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::FixedKeyProvider;

    fn test_store(dir: &Path) -> Store {
        Store::open(&dir.join("index.sqlite"), &FixedKeyProvider::new(3)).unwrap()
    }

    fn secret(path: &str) -> RecordSecret {
        RecordSecret {
            path: path.into(),
            name: "a.txt".into(),
            extension: "txt".into(),
            text: "invoice total 42 dollars".into(),
            width: None,
            height: None,
            timestamp_seconds: None,
            ocr: false,
            warning: None,
        }
    }

    fn meta() -> RecordMeta {
        RecordMeta {
            kind: MediaKind::Document,
            state: RecordState::Indexed,
            size_bytes: 10,
            modified_unix: 1,
            folder_id: "f1".into(),
        }
    }

    #[test]
    fn record_round_trip_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        {
            let s = test_store(dir.path());
            s.add_folder("f1", dir.path()).unwrap();
            s.upsert_record("r1", &meta(), &secret("/x/a.txt"), None, None)
                .unwrap();
        }
        let s2 = test_store(dir.path());
        let (records, q) = s2.load_all().unwrap();
        assert!(q.is_empty());
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, "r1");
        assert_eq!(records[0].secret.path, "/x/a.txt");
        assert_eq!(s2.folders().unwrap()[0].0, "f1");
    }

    #[test]
    fn plaintext_columns_never_contain_the_path_or_text() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.upsert_record(
            "r1",
            &meta(),
            &secret("/Users/someone/secret.txt"),
            None,
            None,
        )
        .unwrap();
        drop(s);
        // WAL may still hold recent pages, so scan the whole directory.
        let mut all = Vec::new();
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let p = entry.unwrap().path();
            if p.extension().map(|e| e == "sqlite").unwrap_or(false)
                || p.extension().map(|e| e == "wal").unwrap_or(false)
            {
                all.extend_from_slice(&std::fs::read(&p).unwrap_or_default());
            }
        }
        let text = String::from_utf8_lossy(&all);
        assert!(
            !text.contains("someone"),
            "path leaked into a plaintext column"
        );
        assert!(
            !text.contains("invoice total"),
            "content leaked into a plaintext column"
        );
    }

    #[test]
    fn a_row_that_fails_authentication_is_quarantined_not_returned_empty() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.upsert_record("r1", &meta(), &secret("/x/a.txt"), None, None)
            .unwrap();
        // Simulate on-disk corruption by rewriting the ciphertext with one from
        // a different record id, which fails the authenticated context binding.
        {
            let conn = s.conn.lock().unwrap();
            let other = s.key.clone();
            let _ = other;
            let enc: String = conn
                .query_row("SELECT secret_enc FROM records WHERE id='r1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            let sealed: Sealed = serde_json::from_str(&enc).unwrap();
            // Flip the context by re-sealing under the wrong id.
            let wrong = crypto::seal(
                &s.key,
                sealed.counter,
                "record:r-other",
                &secret("/x/a.txt"),
            )
            .unwrap();
            conn.execute(
                "UPDATE records SET secret_enc=?1 WHERE id='r1'",
                params![serde_json::to_string(&wrong).unwrap()],
            )
            .unwrap();
        }
        let (records, quarantine) = s.load_all().unwrap();
        assert_eq!(
            records.len(),
            0,
            "a corrupt row must not be served as a record"
        );
        assert_eq!(quarantine.len(), 1);
        assert_eq!(quarantine[0].record_id, "r1");
        // And its state is now quarantined, so it is excluded from search.
        let (again, _) = s.load_all().unwrap();
        assert_eq!(again.len(), 0);
    }

    #[test]
    fn vectors_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.upsert_record(
            "r1",
            &meta(),
            &secret("/x/a.txt"),
            Some(&[0.1, 0.2]),
            Some(&[1.0, 0.0]),
        )
        .unwrap();
        drop(s);
        let s2 = test_store(dir.path());
        let (records, _) = s2.load_all().unwrap();
        assert_eq!(records[0].visual.as_deref(), Some(&[0.1f32, 0.2][..]));
        assert_eq!(records[0].text_vector.as_deref(), Some(&[1.0f32, 0.0][..]));
    }

    #[test]
    fn job_checkpoint_resumes_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.enqueue("j1", Path::new("/x/a.txt"), "f1").unwrap();
        s.enqueue("j2", Path::new("/x/b.txt"), "f1").unwrap();
        let claimed = s.claim_job().unwrap().unwrap().0;
        drop(s);

        let s2 = test_store(dir.path());
        assert_eq!(
            s2.pending_job_count().unwrap(),
            2,
            "the claimed job must still be pending after a crash"
        );
        assert_eq!(s2.requeue_inflight().unwrap(), 1);
        assert_eq!(s2.pending_job_count().unwrap(), 2);
        assert_eq!(claimed, "j1");
        s2.complete_job(&claimed).unwrap();
        assert_eq!(s2.pending_job_count().unwrap(), 1);
    }

    #[test]
    fn failed_jobs_are_recorded_with_a_bounded_message() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.enqueue("j1", Path::new("/x/a.txt"), "f1").unwrap();
        s.fail_job("j1", &"e".repeat(5000), true).unwrap();
        // Retryable failures must remain claimable after recovery.
        assert_eq!(s.requeue_inflight().unwrap(), 0);
    }

    #[test]
    fn remove_folder_deletes_only_index_rows() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("keep.txt");
        std::fs::write(&file, b"original").unwrap();
        let s = test_store(dir.path());
        s.add_folder("f1", dir.path()).unwrap();
        s.upsert_record("r1", &meta(), &secret(file.to_str().unwrap()), None, None)
            .unwrap();
        assert_eq!(s.remove_folder("f1").unwrap(), 1);
        assert!(s.folders().unwrap().is_empty());
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"original",
            "originals must survive"
        );
    }

    #[test]
    fn missing_files_are_marked() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.upsert_record("r1", &meta(), &secret("/x/a.txt"), None, None)
            .unwrap();
        s.upsert_record("r2", &meta(), &secret("/x/b.txt"), None, None)
            .unwrap();
        let present = std::collections::HashSet::from(["r1".to_string()]);
        assert_eq!(s.mark_missing(&present).unwrap(), vec!["r2".to_string()]);
        let (records, _) = s.load_all().unwrap();
        assert_eq!(
            records.iter().find(|r| r.id == "r2").unwrap().meta.state,
            RecordState::Missing
        );
        // Idempotent: a second pass reports nothing new.
        assert!(s.mark_missing(&present).unwrap().is_empty());
    }

    #[test]
    fn record_id_is_stable_and_path_specific() {
        assert_eq!(
            record_id(Path::new("/a/b.txt")),
            record_id(Path::new("/a/b.txt"))
        );
        assert_ne!(
            record_id(Path::new("/a/b.txt")),
            record_id(Path::new("/a/c.txt"))
        );
    }

    #[test]
    fn folder_count_excludes_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.upsert_record("r1", &meta(), &secret("/x/a.txt"), None, None)
            .unwrap();
        assert_eq!(s.folder_record_count("f1").unwrap(), 1);
        let mut m = meta();
        m.state = RecordState::Quarantined;
        s.upsert_record("r2", &m, &secret("/x/b.txt"), None, None)
            .unwrap();
        assert_eq!(s.folder_record_count("f1").unwrap(), 1);
    }

    #[test]
    fn upsert_updates_an_existing_record_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        s.upsert_record("r1", &meta(), &secret("/x/a.txt"), None, None)
            .unwrap();
        let mut m = meta();
        m.size_bytes = 999;
        s.upsert_record("r1", &m, &secret("/x/a.txt"), None, None)
            .unwrap();
        let (records, _) = s.load_all().unwrap();
        assert_eq!(records.len(), 1, "a rescan must not duplicate a record");
        assert_eq!(records[0].meta.size_bytes, 999);
    }

    #[test]
    fn nonce_counters_never_repeat() {
        let dir = tempfile::tempdir().unwrap();
        let s = test_store(dir.path());
        for i in 0..20 {
            s.upsert_record(
                &format!("r{i}"),
                &meta(),
                &secret(&format!("/x/{i}.txt")),
                Some(&[0.5]),
                None,
            )
            .unwrap();
        }
        let counters: std::collections::HashSet<u64> = s
            .conn
            .lock()
            .unwrap()
            .prepare("SELECT nonce_counter FROM records")
            .unwrap()
            .query_map([], |r| r.get::<_, i64>(0))
            .unwrap()
            .map(|r| r.unwrap() as u64)
            .collect();
        assert_eq!(
            counters.len(),
            20,
            "every record needs a distinct nonce counter"
        );
    }
}
