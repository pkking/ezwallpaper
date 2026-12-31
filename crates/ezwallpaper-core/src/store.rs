//! Opt-in, isolated, version-marked content-addressable wallpaper store.
//! Never manages original provider/--dir output files or desktop state.

use anyhow::{bail, Context, Result};
use cacache::{SyncReader, SyncWriter};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

const MARKER: &str = ".ezwallpaper-store";
const VERSION: &[u8] = b"ezwallpaper-store-v1\n";
const CACHE: &str = "cache";
const POLICY: &str = ".ezwallpaper-store-policy";
const POLICY_VERSION: &[u8] = b"ezwallpaper-store-policy-v1\n";
const LOCK: &str = ".ezwallpaper-store-lock";
// Bound the policy read; a damaged file must not be loaded without limit.
const MAX_POLICY_BYTES: u64 = 64 * 1024;
const LOCK_WAIT_ATTEMPTS: u32 = 400;
const LOCK_WAIT_INTERVAL: Duration = Duration::from_millis(25);
// cacache 13.x index layout. Used only to reject rows its list_sync silently skips.
const CACHE_INDEX: &str = "index-v5";
// Maximum physical cacache index record, including its newline. Do not load
// arbitrarily long damaged index lines into memory during read-only scans.
const MAX_INDEX_ROW_BYTES: u64 = 64 * 1024;
// Bound traversal separately from the per-row limit. A malicious owned-store
// tree must not force unbounded directory enumeration or metadata allocation.
const MAX_INDEX_DIRECTORIES: usize = 16_384;
const MAX_INDEX_FILES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct StoredWallpaper {
    pub content_id: String,
    pub size_bytes: u64,
}

/// Separately versioned machine-readable contract for the owned store.
/// It contains verified content IDs, unlike the path-based WallpaperManifest v1.
#[derive(Debug, serde::Serialize)]
pub struct StoreInventory<'a> {
    pub schema_version: u32,
    pub entries: &'a [StoredWallpaper],
}

impl<'a> StoreInventory<'a> {
    pub fn new(entries: &'a [StoredWallpaper]) -> Self {
        Self {
            schema_version: 1,
            entries,
        }
    }
}

/// One candidate in a GC plan, ordered by the same recency ranking admission
/// uses: least-recently-used first.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GcCandidate {
    pub content_id: String,
    pub size_bytes: u64,
    pub accessed_millis: u64,
    pub effective_millis: u64,
    /// Why this entry is in the plan.
    pub reason: &'static str,
}

/// A GC plan. Read-only unless produced by `apply_gc`, which marks
/// `deletes_performed`.
#[derive(Debug, serde::Serialize)]
pub struct StoreGcPreview {
    pub schema_version: u32,
    pub status: &'static str,
    pub max_bytes: u64,
    pub verified_total_bytes: u64,
    pub verified_entry_count: usize,
    pub supplied_pinned_ids: Vec<String>,
    pub supplied_pinned_bytes: u64,
    pub protected_pinned_ids: Vec<String>,
    pub protected_pinned_bytes: u64,
    pub suggested_candidates: Vec<GcCandidate>,
    pub suggested_reclaim_bytes: u64,
    pub estimated_remaining_bytes: u64,
    pub remaining_over_budget_bytes: u64,
    pub analyzable: bool,
    pub recency_reason: Option<String>,
    pub deletes_performed: bool,
    pub active_references_verified: bool,
}

/// Independent, explicitly initialized Core-owned storage; no automatic GC.
#[derive(Debug, Clone)]
pub struct WallpaperStore {
    root: PathBuf,
}

impl WallpaperStore {
    /// Initialize a nonexistent or entirely empty directory. Refuse adoption
    /// of any existing populated directory (including a legacy Pictures dir).
    pub fn init(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        match fs::symlink_metadata(root) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                bail!("store root must be a real directory, not a file or symlink");
            }
            Ok(_) => {
                if fs::read_dir(root)?.next().is_some() {
                    bail!("store root is not empty: refusing to adopt existing files");
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(root)
                    .with_context(|| format!("cannot create store root {}", root.display()))?;
            }
            Err(err) => return Err(err.into()),
        }
        let root = root.canonicalize().context("cannot resolve store root")?;
        fs::create_dir(root.join(CACHE)).context("cannot initialize managed cache")?;
        let mut marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(MARKER))
            .context("cannot initialize store version marker")?;
        marker.write_all(VERSION)?;
        marker.sync_all()?;
        Self::open(root)
    }

    /// Open only a previously initialized v1 store; never silently migrate.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        let meta = fs::symlink_metadata(root)
            .with_context(|| format!("store not initialized: {}", root.display()))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            bail!("store root must be a real directory, not a symlink");
        }
        let root = root.canonicalize()?;
        let marker_path = root.join(MARKER);
        let marker_meta = fs::symlink_metadata(&marker_path)
            .context("missing Core store marker; run store init on an empty directory")?;
        if marker_meta.file_type().is_symlink()
            || !marker_meta.is_file()
            || marker_meta.len() != VERSION.len() as u64
        {
            bail!("Core store version marker must be a real file of the expected size");
        }
        // Bound reads even if another process changes the marker after stat.
        let mut marker = Vec::with_capacity(VERSION.len() + 1);
        File::open(&marker_path)?
            .take(VERSION.len() as u64 + 1)
            .read_to_end(&mut marker)
            .context("cannot read Core store version marker")?;
        if marker != VERSION {
            bail!("unsupported Core store version; automatic migration is forbidden");
        }
        let data = fs::symlink_metadata(root.join(CACHE))
            .context("Core store content directory is missing")?;
        if data.file_type().is_symlink() || !data.is_dir() {
            bail!("Core store content directory must be a real directory");
        }
        Ok(Self { root })
    }

    fn cache_dir(&self) -> PathBuf {
        self.root.join(CACHE)
    }

    /// Copy bytes into CAS; never rename or delete the original.
    /// A second read must hash identically before the entry is committed.
    pub fn import_file(&self, path: impl AsRef<Path>) -> Result<StoredWallpaper> {
        let path = path.as_ref();
        let mut input = File::open(path)
            .with_context(|| format!("cannot open wallpaper {}", path.display()))?;
        if !input.metadata()?.is_file() {
            bail!("wallpaper import input is not a regular file");
        }
        let (key, _) = hash_copy(&mut input, io::sink())?;
        input.seek(SeekFrom::Start(0))?;
        let mut writer =
            SyncWriter::create(self.cache_dir(), &key).context("cannot start Core store import")?;
        let (copied_key, bytes) = hash_copy(&mut input, &mut writer)?;
        if key != copied_key {
            bail!("wallpaper changed during import; no cache entry was committed");
        }
        writer
            .commit()
            .context("cannot commit complete wallpaper into CAS")?;
        Ok(StoredWallpaper {
            content_id: key,
            size_bytes: bytes,
        })
    }

    /// Enumerate every indexed SHA-256 entry, verifying its complete contents.
    ///
    /// This is deliberately read-only and fails as a whole if an index row or
    /// content blob is invalid. The index preflight is required because
    /// cacache::list_sync silently omits malformed index rows.
    pub fn list(&self) -> Result<Vec<StoredWallpaper>> {
        Ok(self
            .verified_blobs()?
            .into_iter()
            .map(|blob| blob.entry)
            .collect())
    }

    /// Enumerate and verify every indexed entry in deterministic key order.
    ///
    /// Ordering keys before verification keeps verification reads in a stable
    /// order even on filesystems where reads still refresh access time.
    fn verified_blobs(&self) -> Result<Vec<VerifiedBlob>> {
        let cache = self.cache_dir();
        if !validate_cache_index(&cache)? {
            // A freshly initialized store has no index directory yet.
            return Ok(Vec::new());
        }
        let mut keys = BTreeSet::new();
        for metadata in cacache::list_sync(&cache) {
            let metadata = metadata.context("cannot enumerate Core store index")?;
            validate_id(&metadata.key)?;
            keys.insert(metadata.key);
        }
        let mut verified = Vec::with_capacity(keys.len());
        for key in keys {
            verified.push(
                self.verify_blob(&cache, &key)
                    .with_context(|| format!("invalid Core store entry {}", key))?,
            );
        }
        Ok(verified)
    }

    fn verify_blob(&self, cache: &Path, id: &str) -> Result<VerifiedBlob> {
        validate_id(id)?;
        let metadata = cacache::metadata_sync(cache, id)
            .with_context(|| format!("cannot read Core store index for {}", id))?
            .with_context(|| format!("Core store entry not found or unreadable: {}", id))?;
        if metadata.integrity.hashes.is_empty() {
            bail!("CAS entry has no integrity hash for {}", id);
        }
        let (algorithm, hex) = metadata.integrity.to_hex();
        if algorithm != cacache::Algorithm::Sha256 || format!("sha256:{}", hex) != id {
            bail!("CAS entry bytes do not match requested SHA-256 content ID");
        }
        let blob = blob_path(cache, &metadata.integrity);
        let mut file = open_blob_for_verification(&blob)
            .with_context(|| format!("Core store entry not found or unreadable: {}", id))?;
        let (actual, size_bytes) = hash_copy(&mut file, io::sink())?;
        if actual != id {
            bail!("CAS entry bytes do not match requested SHA-256 content ID");
        }
        Ok(VerifiedBlob {
            entry: StoredWallpaper {
                content_id: actual,
                size_bytes,
            },
            blob,
        })
    }

    /// Produce a deterministic read-only GC plan over a fully validated
    /// inventory. Candidates share the admission-time LRU recency ranking;
    /// explicit pins and policy pins are protected. Nothing is modified.
    pub fn preview_gc(&self, max_bytes: u64, pinned: &[String]) -> Result<StoreGcPreview> {
        self.gc_plan(max_bytes, pinned, false)
    }

    /// Execute an explicit GC. Eligibility is recomputed under the store-scoped
    /// lock immediately before deletion, so a stale preview is never applied.
    /// Refuses to delete when access times are not analysable.
    pub fn apply_gc(&self, max_bytes: u64, pinned: &[String]) -> Result<StoreGcPreview> {
        let _lock = self.lock()?;
        self.gc_plan(max_bytes, pinned, true)
    }

    fn gc_plan(&self, max_bytes: u64, pinned: &[String], apply: bool) -> Result<StoreGcPreview> {
        let report = self.analyze_recency()?;
        self.gc_plan_from_report(&report, max_bytes, pinned, apply)
    }

    fn gc_plan_from_report(
        &self,
        report: &RecencyReport,
        max_bytes: u64,
        pinned: &[String],
        apply: bool,
    ) -> Result<StoreGcPreview> {
        let mut explicit = BTreeSet::new();
        for id in pinned {
            validate_id(id)?;
            explicit.insert(id.clone());
        }
        let entries: BTreeMap<&str, &RecencyEntry> = report
            .entries
            .iter()
            .map(|entry| (entry.content_id.as_str(), entry))
            .collect();
        let mut supplied_pinned_ids = Vec::new();
        let mut supplied_pinned_bytes = 0u64;
        for id in &explicit {
            let entry = entries
                .get(id.as_str())
                .context("pinned content ID missing from verified store")?;
            supplied_pinned_ids.push(id.clone());
            supplied_pinned_bytes = supplied_pinned_bytes
                .checked_add(entry.size_bytes)
                .context("pinned store content exceeds u64 accounting range")?;
        }
        // Policy pins are already flagged by `analyze_recency`; explicit pins
        // are added here so both kinds protect the same set.
        let mut protected_ids = BTreeSet::new();
        let mut protected_pinned_bytes = 0u64;
        for entry in &report.entries {
            if entry.pinned || explicit.contains(&entry.content_id) {
                protected_ids.insert(entry.content_id.clone());
                protected_pinned_bytes = protected_pinned_bytes
                    .checked_add(entry.size_bytes)
                    .context("pinned store content exceeds u64 accounting range")?;
            }
        }
        let verified_entry_count = report.verified_entry_count;
        let verified_total_bytes = report.verified_total_bytes;
        let analyzable = report.analyzable;
        let recency_reason = report.reason.clone();
        let mut remaining = verified_total_bytes;
        let mut candidates = Vec::new();
        if analyzable {
            for entry in &report.entries {
                if remaining <= max_bytes {
                    break;
                }
                if protected_ids.contains(&entry.content_id) {
                    continue;
                }
                remaining = remaining
                    .checked_sub(entry.size_bytes)
                    .context("store accounting underflow while planning GC")?;
                candidates.push(GcCandidate {
                    content_id: entry.content_id.clone(),
                    size_bytes: entry.size_bytes,
                    accessed_millis: entry.accessed_millis,
                    effective_millis: entry.effective_millis,
                    reason: "least-recently-used; store exceeds max_bytes",
                });
            }
        }
        let deletes_performed = if apply {
            if !analyzable {
                bail!(
                    "refusing to apply GC: {}",
                    recency_reason
                        .clone()
                        .unwrap_or_else(|| "access times are not usable".to_string())
                );
            }
            let victims: Vec<StoredWallpaper> = candidates
                .iter()
                .map(|candidate| StoredWallpaper {
                    content_id: candidate.content_id.clone(),
                    size_bytes: candidate.size_bytes,
                })
                .collect();
            for victim in &victims {
                self.remove_entry(victim)?;
            }
            !victims.is_empty()
        } else {
            false
        };
        let suggested_reclaim_bytes = verified_total_bytes.saturating_sub(remaining);
        Ok(StoreGcPreview {
            schema_version: 1,
            status: if apply {
                "GC_APPLIED"
            } else {
                "READ_ONLY_GC_PREVIEW"
            },
            max_bytes,
            verified_total_bytes,
            verified_entry_count,
            supplied_pinned_ids,
            supplied_pinned_bytes,
            protected_pinned_ids: protected_ids.into_iter().collect(),
            protected_pinned_bytes,
            suggested_candidates: candidates,
            suggested_reclaim_bytes,
            estimated_remaining_bytes: remaining,
            remaining_over_budget_bytes: remaining.saturating_sub(max_bytes),
            analyzable,
            recency_reason,
            deletes_performed,
            active_references_verified: false,
        })
    }

    /// Verify the entire blob, not just presence of a metadata index entry.
    pub fn inspect(&self, id: &str) -> Result<StoredWallpaper> {
        Ok(self.verify_blob(&self.cache_dir(), id)?.entry)
    }

    /// Export a complete verified blob without overwriting any existing file.
    pub fn export(&self, id: &str, destination: impl AsRef<Path>) -> Result<StoredWallpaper> {
        validate_id(id)?;
        let destination = destination.as_ref();
        let parent = destination
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut staged = NamedTempFile::new_in(parent)
            .with_context(|| format!("cannot create temporary export in {}", parent.display()))?;
        let mut reader = SyncReader::open(self.cache_dir(), id)
            .with_context(|| format!("Core store entry not found or unreadable: {}", id))?;
        let (actual, size_bytes) = hash_copy(&mut reader, staged.as_file_mut())?;
        reader
            .check()
            .context("CAS entry failed internal integrity check")?;
        if actual != id {
            bail!("CAS entry bytes do not match requested SHA-256 content ID");
        }
        staged.persist_noclobber(destination).with_context(|| {
            format!(
                "export target exists or cannot be created: {}",
                destination.display()
            )
        })?;
        Ok(StoredWallpaper {
            content_id: actual,
            size_bytes,
        })
    }
}

/// Eviction strategy. Only LRU is defined; an unknown value is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvictionPolicy {
    /// Evict least-recently-used unpinned entries at admission time.
    Lru,
}

/// Opt-in retention policy for one store. A store without a policy file never
/// evicts and keeps the pre-policy behaviour exactly.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorePolicy {
    pub schema_version: u32,
    /// Capacity over unique verified payload bytes, not disk allocation.
    pub max_bytes: u64,
    pub eviction: EvictionPolicy,
    /// Durable consumer references; these always outrank access recency.
    #[serde(default)]
    pub pinned: Vec<String>,
}

/// One verified entry ranked by observed access recency.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RecencyEntry {
    pub content_id: String,
    pub size_bytes: u64,
    pub accessed_millis: u64,
    pub modified_millis: u64,
    /// `max(accessed, modified)`: a read never ranks older than its write.
    pub effective_millis: u64,
    pub pinned: bool,
}

/// Read-only recency analysis. `analyzable == false` means eviction must refuse.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RecencyReport {
    pub schema_version: u32,
    pub analyzable: bool,
    pub reason: Option<String>,
    pub verified_total_bytes: u64,
    pub verified_entry_count: usize,
    pub entries: Vec<RecencyEntry>,
}

/// Result of a policy-aware import, including what was evicted to fit.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AdmissionOutcome {
    pub schema_version: u32,
    pub imported: StoredWallpaper,
    pub evicted: Vec<StoredWallpaper>,
    pub evicted_bytes: u64,
    pub verified_total_bytes: u64,
}

/// Held for the duration of one mutating store operation. The OS releases the
/// advisory lock when the handle drops, so a crashed process cannot deadlock
/// later runs and a leftover lock file is harmless.
struct StoreLock {
    _file: File,
}

/// One verified CAS entry and the blob path used to sample its timestamps.
struct VerifiedBlob {
    entry: StoredWallpaper,
    blob: PathBuf,
}

/// Raw sample used to decide whether the filesystem maintains access times.
struct RecencySample {
    content_id: String,
    size_bytes: u64,
    accessed_nanos: u128,
    modified_nanos: u128,
}

impl WallpaperStore {
    /// Read the opt-in policy, or `None` when this store has none.
    pub fn policy(&self) -> Result<Option<StorePolicy>> {
        let path = self.root.join(POLICY);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("cannot read store policy {}", path.display()))
            }
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            bail!("store policy must be a real file, not a symlink");
        }
        let mut file = File::open(&path).context("cannot open store policy")?;
        let mut version = vec![0u8; POLICY_VERSION.len()];
        file.read_exact(&mut version)
            .context("store policy is shorter than its version marker")?;
        if version != POLICY_VERSION {
            bail!("unsupported store policy version; automatic migration is forbidden");
        }
        let mut body = String::new();
        file.take(MAX_POLICY_BYTES)
            .read_to_string(&mut body)
            .context("cannot read store policy body")?;
        let policy: StorePolicy =
            serde_json::from_str(&body).context("store policy is not valid JSON")?;
        validate_policy(&policy)?;
        Ok(Some(policy))
    }

    /// Write the policy atomically. Replaces an existing policy in one rename.
    pub fn set_policy(&self, policy: &StorePolicy) -> Result<()> {
        validate_policy(policy)?;
        let _lock = self.lock()?;
        let mut body = POLICY_VERSION.to_vec();
        body.extend(serde_json::to_vec(policy).context("cannot serialize store policy")?);
        let mut staged = NamedTempFile::new_in(&self.root)
            .context("cannot stage store policy in the store root")?;
        staged
            .write_all(&body)
            .context("cannot write store policy")?;
        staged
            .as_file()
            .sync_all()
            .context("cannot sync store policy")?;
        staged
            .persist(self.root.join(POLICY))
            .map_err(|err| anyhow::anyhow!(err.error))
            .context("cannot commit store policy")?;
        Ok(())
    }

    /// Remove the policy so the store stops evicting. Idempotent.
    pub fn clear_policy(&self) -> Result<()> {
        let _lock = self.lock()?;
        match fs::remove_file(self.root.join(POLICY)) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err).context("cannot remove store policy"),
        }
    }

    /// Rank verified entries by access recency without changing anything.
    ///
    /// Refuses to present a ranking when access times are unreadable or look
    /// unmaintained, because evicting on meaningless timestamps loses data.
    pub fn analyze_recency(&self) -> Result<RecencyReport> {
        let policy = self.policy()?;
        let pinned: BTreeSet<String> = policy
            .as_ref()
            .map(|policy| policy.pinned.iter().cloned().collect())
            .unwrap_or_default();
        let verified = self.verified_blobs()?;
        self.recency_report(&pinned, verified)
    }

    fn recency_report(
        &self,
        pinned: &BTreeSet<String>,
        verified: Vec<VerifiedBlob>,
    ) -> Result<RecencyReport> {
        let verified_entry_count = verified.len();
        let mut total = 0u64;
        for blob in &verified {
            total = total
                .checked_add(blob.entry.size_bytes)
                .context("verified store inventory exceeds u64 accounting range")?;
        }
        let cache = self.cache_dir();
        let mut reason = platform_atime_reason(&cache);
        let mut samples = Vec::new();
        for blob in verified {
            let meta = match fs::metadata(&blob.blob) {
                Ok(meta) => meta,
                Err(err) => {
                    if reason.is_none() {
                        reason = Some(format!(
                            "cannot stat content blob for {}: {}",
                            blob.entry.content_id, err
                        ));
                    }
                    break;
                }
            };
            let accessed = match meta.accessed() {
                Ok(time) => time,
                Err(err) => {
                    if reason.is_none() {
                        reason = Some(format!(
                            "access time unavailable for {}: {}",
                            blob.entry.content_id, err
                        ));
                    }
                    break;
                }
            };
            let modified = meta.modified().unwrap_or(accessed);
            samples.push(RecencySample {
                content_id: blob.entry.content_id,
                size_bytes: blob.entry.size_bytes,
                accessed_nanos: nanos(accessed),
                modified_nanos: nanos(modified),
            });
        }
        if reason.is_none() {
            reason = unmaintained_reason(&samples);
        }
        let analyzable = reason.is_none();
        // Returned in eviction order, so callers cannot rank differently.
        lru_order(&mut samples);
        let entries = samples
            .into_iter()
            .map(|sample| {
                let effective_nanos = sample.accessed_nanos.max(sample.modified_nanos);
                RecencyEntry {
                    content_id: sample.content_id.clone(),
                    size_bytes: sample.size_bytes,
                    accessed_millis: millis(sample.accessed_nanos),
                    modified_millis: millis(sample.modified_nanos),
                    effective_millis: millis(effective_nanos),
                    pinned: pinned.contains(&sample.content_id),
                }
            })
            .collect();
        Ok(RecencyReport {
            schema_version: 1,
            analyzable,
            reason,
            verified_total_bytes: total,
            verified_entry_count,
            entries,
        })
    }

    /// Import under the store policy, evicting least-recently-used unpinned
    /// entries when the new content would exceed the configured capacity.
    pub fn import_file_with_policy(&self, path: impl AsRef<Path>) -> Result<AdmissionOutcome> {
        let path = path.as_ref();
        if self.policy()?.is_none() {
            let imported = self.import_file(path)?;
            return Ok(AdmissionOutcome {
                schema_version: 1,
                imported,
                evicted: Vec::new(),
                evicted_bytes: 0,
                verified_total_bytes: 0,
            });
        }
        let _lock = self.lock()?;
        // Re-read under the lock: another process may have changed the policy.
        let policy = match self.policy()? {
            Some(policy) => policy,
            None => {
                let imported = self.import_file(path)?;
                return Ok(AdmissionOutcome {
                    schema_version: 1,
                    imported,
                    evicted: Vec::new(),
                    evicted_bytes: 0,
                    verified_total_bytes: 0,
                });
            }
        };
        // One verified inventory pass serves accounting, duplicate detection
        // and, when needed, the LRU recency report.
        let existing = self.verified_blobs()?;
        let mut total = 0u64;
        for blob in &existing {
            total = total
                .checked_add(blob.entry.size_bytes)
                .context("verified store inventory exceeds u64 accounting range")?;
        }
        let incoming = {
            let mut input = File::open(path)
                .with_context(|| format!("cannot open wallpaper {}", path.display()))?;
            if !input.metadata()?.is_file() {
                bail!("wallpaper import input is not a regular file");
            }
            let (content_id, size_bytes) = hash_copy(&mut input, io::sink())?;
            StoredWallpaper {
                content_id,
                size_bytes,
            }
        };
        let fits = |total: u64| -> Result<bool> {
            Ok(total
                .checked_add(incoming.size_bytes)
                .context("store admission exceeds u64 accounting range")?
                <= policy.max_bytes)
        };
        // A duplicate adds no logical payload, so it never triggers eviction.
        let duplicate = existing
            .iter()
            .any(|blob| blob.entry.content_id == incoming.content_id);
        if duplicate || fits(total)? {
            let imported = self.import_file_matching(path, &incoming)?;
            return Ok(AdmissionOutcome {
                schema_version: 1,
                imported,
                evicted: Vec::new(),
                evicted_bytes: 0,
                verified_total_bytes: total,
            });
        }
        let pinned: BTreeSet<String> = policy.pinned.iter().cloned().collect();
        let report = self.recency_report(&pinned, existing)?;
        if !report.analyzable {
            bail!(
                "refusing to evict from the store: {}",
                report
                    .reason
                    .unwrap_or_else(|| "access times are not usable".to_string())
            );
        }
        // `recency_report` already returns least-recently-used first, so the
        // order here is the same ranking the preview shows.
        let victims: Vec<RecencyEntry> = report
            .entries
            .into_iter()
            .filter(|entry| !pinned.contains(&entry.content_id))
            .collect();
        let mut evicted = Vec::new();
        let mut evicted_bytes = 0u64;
        for victim in victims {
            if fits(total)? {
                break;
            }
            let entry = StoredWallpaper {
                content_id: victim.content_id,
                size_bytes: victim.size_bytes,
            };
            self.remove_entry(&entry)?;
            total = total
                .checked_sub(entry.size_bytes)
                .context("store accounting underflow after eviction")?;
            evicted_bytes = evicted_bytes
                .checked_add(entry.size_bytes)
                .context("evicted bytes exceed u64 accounting range")?;
            evicted.push(entry);
        }
        if !fits(total)? {
            bail!(
                "cannot admit {} bytes: {} bytes remain after evicting every unpinned entry",
                incoming.size_bytes,
                total
            );
        }
        let imported = self.import_file_matching(path, &incoming)?;
        Ok(AdmissionOutcome {
            schema_version: 1,
            imported,
            evicted,
            evicted_bytes,
            verified_total_bytes: total
                .checked_add(incoming.size_bytes)
                .context("store admission exceeds u64 accounting range")?,
        })
    }

    /// Commit bytes already hashed by admission control. The second pass
    /// verifies the file did not change before the CAS entry is committed.
    fn import_file_matching(
        &self,
        path: &Path,
        expected: &StoredWallpaper,
    ) -> Result<StoredWallpaper> {
        let mut input = File::open(path)
            .with_context(|| format!("cannot open wallpaper {}", path.display()))?;
        if !input.metadata()?.is_file() {
            bail!("wallpaper import input is not a regular file");
        }
        let mut writer = SyncWriter::create(self.cache_dir(), &expected.content_id)
            .context("cannot start Core store import")?;
        let (copied_key, bytes) = hash_copy(&mut input, &mut writer)?;
        if copied_key != expected.content_id {
            bail!("wallpaper changed during import; no cache entry was committed");
        }
        writer
            .commit()
            .context("cannot commit complete wallpaper into CAS")?;
        Ok(StoredWallpaper {
            content_id: copied_key,
            size_bytes: bytes,
        })
    }

    /// Delete one entry: index row first, then its blob. Reversing the order
    /// would leave an index row pointing at absent content.
    fn remove_entry(&self, entry: &StoredWallpaper) -> Result<()> {
        validate_id(&entry.content_id)?;
        let cache = self.cache_dir();
        let metadata = cacache::metadata_sync(&cache, &entry.content_id)
            .context("cannot read Core store index before deletion")?
            .with_context(|| {
                format!(
                    "Core store entry vanished before deletion: {}",
                    entry.content_id
                )
            })?;
        cacache::remove_sync(&cache, &entry.content_id)
            .context("cannot remove the Core store index row")?;
        // The store keys every entry by the SHA-256 of its own bytes, so one
        // blob is reachable from exactly one key and no sibling is invalidated.
        if let Err(err) = cacache::remove_hash_sync(&cache, &metadata.integrity) {
            bail!(
                "removed the index row for {} but could not reclaim its content ({}); space was not reclaimed",
                entry.content_id,
                err
            );
        }
        Ok(())
    }

    /// Take the store-wide advisory lock, waiting a bounded time for a peer.
    fn lock(&self) -> Result<StoreLock> {
        let path = self.root.join(LOCK);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .context("cannot open the Core store lock")?;
        for _ in 0..LOCK_WAIT_ATTEMPTS {
            match file.try_lock() {
                Ok(()) => return Ok(StoreLock { _file: file }),
                Err(std::fs::TryLockError::WouldBlock) => {
                    std::thread::sleep(LOCK_WAIT_INTERVAL);
                }
                Err(std::fs::TryLockError::Error(err)) => {
                    return Err(err).context("cannot lock the Core store");
                }
            }
        }
        bail!("Core store is locked by another process")
    }
}

fn nanos(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0)
}

fn millis(value: u128) -> u64 {
    (value / 1_000_000).min(u128::from(u64::MAX)) as u64
}

fn seconds(value: u128) -> u128 {
    value / 1_000_000_000
}

/// Open a blob for verification without changing its access time where the
/// platform supports it. Recency analysis ranks by that timestamp, so the
/// verification read must not rewrite it.
fn open_blob_for_verification(blob: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOATIME);
    }
    match options.open(blob) {
        Ok(file) => Ok(file),
        Err(err) => {
            #[cfg(target_os = "linux")]
            if err.kind() == io::ErrorKind::PermissionDenied
                || err.kind() == io::ErrorKind::InvalidInput
            {
                // O_NOATIME requires ownership on Linux; fall back to a normal
                // readable open rather than rejecting a readable store.
                return File::open(blob);
            }
            Err(err)
        }
    }
}

/// Fail closed when the platform or mount options are known not to maintain
/// access times, because an atime ranking would then be arbitrary.
#[cfg(windows)]
fn platform_atime_reason(_cache: &Path) -> Option<String> {
    Some(
        "this platform disables filesystem access-time updates by default, so atime recency is not trustworthy"
            .to_string(),
    )
}

#[cfg(target_os = "linux")]
fn platform_atime_reason(cache: &Path) -> Option<String> {
    let mountinfo = match fs::read("/proc/self/mountinfo") {
        Ok(bytes) => bytes,
        Err(err) => {
            return Some(format!(
                "cannot read /proc/self/mountinfo to verify access-time mount options: {}",
                err
            ));
        }
    };
    noatime_mount_reason(cache, &String::from_utf8_lossy(&mountinfo))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn platform_atime_reason(_cache: &Path) -> Option<String> {
    None
}

/// Longest-prefix mount lookup over Linux mountinfo. On equal path depth the
/// later entry wins because stacked/over-mounted paths keep their covered row
/// earlier in mountinfo. Any `noatime` mount option or missing/unknown mount
/// entry fails closed.
#[cfg(target_os = "linux")]
fn noatime_mount_reason(cache: &Path, mountinfo: &str) -> Option<String> {
    let mut best: Option<(String, bool)> = None;
    for line in mountinfo.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let separator = match fields.iter().skip(6).position(|field| *field == "-") {
            Some(index) => index + 6,
            None => continue,
        };
        let super_options = match fields.get(separator + 3) {
            Some(options) => *options,
            None => continue,
        };
        let mount_point = unescape_mountinfo_field(fields[4]);
        let mount_path = Path::new(&mount_point);
        if !cache.starts_with(mount_path) {
            continue;
        }
        let noatime = fields[5].split(',').any(|option| option == "noatime")
            || super_options.split(',').any(|option| option == "noatime");
        let better = best.as_ref().is_none_or(|(current, _)| {
            mount_path.components().count() >= Path::new(current).components().count()
        });
        if better {
            best = Some((mount_point, noatime));
        }
    }
    match best {
        Some((mount_point, true)) => Some(format!(
            "store filesystem mount {} uses noatime; access times are not maintained",
            mount_point
        )),
        Some((_, false)) => None,
        None => Some(format!(
            "no mount entry in /proc/self/mountinfo covers {}; cannot verify access-time support",
            cache.display()
        )),
    }
}

#[cfg(target_os = "linux")]
fn unescape_mountinfo_field(field: &str) -> String {
    field
        .replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

/// Blob location for cacache 13.x. `content_path` is private to the crate, so
/// the documented layout is reconstructed here and covered by a test.
fn blob_path(cache: &Path, integrity: &cacache::Integrity) -> PathBuf {
    let (algorithm, hex) = integrity.to_hex();
    let mut path = cache.to_path_buf();
    path.push("content-v2");
    path.push(algorithm.to_string());
    if hex.len() >= 4 {
        path.push(&hex[0..2]);
        path.push(&hex[2..4]);
        path.push(&hex[4..]);
    } else {
        path.push(&hex);
    }
    path
}

/// Least-recently-used first, content ID as a deterministic tie-breaker.
/// `max(accessed, modified)` keeps a read from ranking older than its write.
fn lru_order(samples: &mut [RecencySample]) {
    samples.sort_by(|left, right| {
        left.accessed_nanos
            .max(left.modified_nanos)
            .cmp(&right.accessed_nanos.max(right.modified_nanos))
            .then_with(|| left.content_id.cmp(&right.content_id))
    });
}

/// A single shared access second is only suspicious when the entries were
/// clearly written at different times: that combination means the filesystem
/// is reporting a coarse or frozen access time rather than tracking reads.
fn unmaintained_reason(samples: &[RecencySample]) -> Option<String> {
    if samples.len() < 2 {
        return None;
    }
    let first_accessed = seconds(samples[0].accessed_nanos);
    if !samples
        .iter()
        .all(|sample| seconds(sample.accessed_nanos) == first_accessed)
    {
        return None;
    }
    let oldest_written = samples
        .iter()
        .map(|sample| seconds(sample.modified_nanos))
        .min()
        .unwrap_or(0);
    let newest_written = samples
        .iter()
        .map(|sample| seconds(sample.modified_nanos))
        .max()
        .unwrap_or(0);
    if newest_written.saturating_sub(oldest_written) == 0 {
        return None;
    }
    // A common access second at or after the newest write is normal: it is
    // what reads set. A common access second that predates the newest write
    // means the timestamp stopped advancing while writes continued.
    if newest_written <= first_accessed {
        return None;
    }
    Some(format!(
        "every entry reports access second {} although writes span {} seconds; this filesystem does not appear to maintain access times",
        first_accessed,
        newest_written - oldest_written
    ))
}

fn validate_policy(policy: &StorePolicy) -> Result<()> {
    if policy.schema_version != 1 {
        bail!("unsupported store policy schema version");
    }
    if policy.max_bytes == 0 {
        bail!("store policy max_bytes must be positive");
    }
    let mut seen = BTreeSet::new();
    for id in &policy.pinned {
        validate_id(id)?;
        if !seen.insert(id) {
            bail!("store policy lists a pinned content ID twice");
        }
    }
    Ok(())
}

// Mirror the serialized cacache 13.x index row fields so that malformed but
// correctly checksummed JSON cannot be silently skipped by list_sync.
#[derive(serde::Deserialize)]
struct IndexedRow {
    key: String,
    integrity: Option<String>,
    #[serde(rename = "time")]
    _time: u128,
    #[serde(rename = "size")]
    size: usize,
    #[serde(rename = "metadata")]
    _metadata: serde_json::Value,
    #[serde(rename = "raw_metadata")]
    _raw_metadata: Option<Vec<u8>>,
}

/// Verify every physical index row before using cacache's canonical index API.
/// cacache 13.x ignores corrupt row checksums / JSON in its own enumeration;
/// without this guard a broken store could be presented as an empty/partial one.
fn validate_cache_index(cache: &Path) -> Result<bool> {
    validate_cache_index_with_limits(cache, MAX_INDEX_DIRECTORIES, MAX_INDEX_FILES)
}

fn validate_cache_index_with_limits(
    cache: &Path,
    max_dirs: usize,
    max_files: usize,
) -> Result<bool> {
    let index = cache.join(CACHE_INDEX);
    match fs::symlink_metadata(&index) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err).context("cannot inspect Core store index"),
        Ok(meta) if !meta.is_dir() || meta.file_type().is_symlink() => {
            bail!("Core store index must be a real directory");
        }
        Ok(_) => {}
    }

    let mut pending = vec![index];
    let mut seen_dirs = 0usize;
    let mut seen_files = 0usize;
    while let Some(dir) = pending.pop() {
        seen_dirs += 1;
        if seen_dirs > max_dirs {
            bail!("Core store index exceeds directory traversal limit");
        }
        for item in fs::read_dir(&dir).context("cannot enumerate Core store index directory")? {
            let item = item.context("cannot read Core store index entry")?;
            let kind = item.file_type()?;
            if kind.is_dir() {
                // Bound queued paths too, before they accumulate in memory.
                if seen_dirs + pending.len() >= max_dirs {
                    bail!("Core store index exceeds directory traversal limit");
                }
                pending.push(item.path());
            } else if kind.is_file() {
                seen_files += 1;
                if seen_files > max_files {
                    bail!("Core store index exceeds index-file traversal limit");
                }
                validate_index_bucket(&item.path())?;
            } else {
                bail!("Core store index contains an unsupported entry type");
            }
        }
    }
    Ok(true)
}

fn validate_index_bucket(path: &Path) -> Result<()> {
    let input = File::open(path)
        .with_context(|| format!("cannot open Core store index bucket {}", path.display()))?;
    let mut reader = BufReader::new(input);
    let mut records = 0usize;
    let mut line_number = 0usize;
    loop {
        let mut bytes = Vec::new();
        // Unbounded BufRead::lines grows a String without a limit for a
        // malformed index entry. Read at most one byte beyond our budget.
        let length = reader
            .by_ref()
            .take(MAX_INDEX_ROW_BYTES + 1)
            .read_until(b'\n', &mut bytes)
            .context("cannot read Core store index row")?;
        if length == 0 {
            break;
        }
        if length as u64 > MAX_INDEX_ROW_BYTES {
            bail!("Core store index row exceeds 64 KiB safety limit");
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        let line = std::str::from_utf8(&bytes).context("Core store index row is not UTF-8")?;
        if line_number == 0 && line.is_empty() {
            // cacache prepends a newline to its append-only bucket entries.
            line_number += 1;
            continue;
        }
        let (expected_hash, record) = line
            .split_once('\t')
            .context("malformed Core store index row")?;
        let actual_hash = format!("{:x}", Sha256::digest(record.as_bytes()));
        if expected_hash != actual_hash {
            bail!("Core store index row failed checksum verification");
        }
        let row: IndexedRow =
            serde_json::from_str(record).context("invalid Core store index JSON or fields")?;
        validate_id(&row.key)?;
        let integrity = match row.integrity {
            Some(integrity) => integrity,
            None => {
                // cacache's append-only delete writes a tombstone row with no
                // integrity and zero size. Accept exactly that shape: any other
                // shape is corruption, not a deletion.
                if row.size != 0 {
                    bail!("Core store index tombstone declares a non-zero size");
                }
                records += 1;
                line_number += 1;
                continue;
            }
        };
        integrity
            .parse::<cacache::Integrity>()
            .context("Core store index has malformed integrity identifier")?;
        records += 1;
        line_number += 1;
    }
    if records == 0 {
        bail!("Core store index bucket contains no valid entries");
    }
    Ok(())
}

fn validate_id(id: &str) -> Result<()> {
    let digest = id.strip_prefix("sha256:").unwrap_or("");
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        bail!("expected sha256: followed by exactly 64 lowercase hex characters");
    }
    Ok(())
}

fn hash_copy<R: Read, W: Write>(mut src: R, mut target: W) -> Result<(String, u64)> {
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = src
            .read(&mut buffer)
            .context("wallpaper stream read failed")?;
        if n == 0 {
            break;
        }
        target
            .write_all(&buffer[..n])
            .context("wallpaper stream write failed")?;
        hash.update(&buffer[..n]);
        total += n as u64;
    }
    if total == 0 {
        bail!("empty wallpaper content is not importable");
    }
    Ok((format!("sha256:{:x}", hash.finalize()), total))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, WallpaperStore) {
        let temp = tempfile::tempdir().expect("isolated fixture");
        let store =
            WallpaperStore::init(temp.path().join("managed")).expect("initialize fresh store");
        (temp, store)
    }

    #[test]
    fn opening_store_rejects_invalid_and_oversized_version_markers() {
        let (_temp, store) = fixture();
        let marker = store.root.join(MARKER);
        WallpaperStore::open(&store.root).expect("exact version marker accepted");

        fs::write(&marker, vec![b'x'; VERSION.len() + 16]).expect("oversize fixture");
        assert!(WallpaperStore::open(&store.root).is_err());
        fs::write(&marker, b"wrong-store-v1\\n").expect("wrong version fixture");
        assert!(WallpaperStore::open(&store.root).is_err());

        fs::remove_file(&marker).expect("remove version marker");
        fs::create_dir(&marker).expect("directory marker fixture");
        assert!(WallpaperStore::open(&store.root).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn opening_store_rejects_symlink_version_marker_even_if_contents_match() {
        use std::os::unix::fs::symlink;

        let (temp, store) = fixture();
        let outside = temp.path().join("external-marker");
        fs::write(&outside, VERSION).expect("outside marker");
        let marker = store.root.join(MARKER);
        fs::remove_file(&marker).expect("replace fixture marker");
        symlink(&outside, &marker).expect("marker symlink");
        assert!(WallpaperStore::open(&store.root).is_err());
        assert_eq!(fs::read(outside).expect("unchanged target"), VERSION);
    }

    #[test]
    fn store_inventory_json_v1_has_stable_fields_and_deduplicates() {
        let (temp, store) = fixture();
        let empty = store.list().expect("empty verified inventory");
        assert_eq!(
            serde_json::to_value(StoreInventory::new(&empty)).expect("serialize empty"),
            serde_json::json!({"schema_version": 1, "entries": []})
        );

        let first = temp.path().join("first.jpg");
        let second = temp.path().join("second.png");
        fs::write(&first, b"abc").expect("first");
        fs::write(&second, b"abc").expect("duplicate");
        let original = store.import_file(&first).expect("import");
        store.import_file(&second).expect("deduplicate");
        let listed = store.list().expect("fully verified");
        assert_eq!(
            serde_json::to_value(StoreInventory::new(&listed)).expect("serialize stored"),
            serde_json::json!({
                "schema_version": 1,
                "entries": [{
                    "content_id": original.content_id,
                    "size_bytes": 3
                }]
            })
        );
    }

    #[test]
    fn listing_is_empty_deduplicated_ordered_and_stable_after_reopen() {
        let (temp, store) = fixture();
        assert!(store.list().expect("empty owned store").is_empty());
        let first = temp.path().join("first.jpg");
        let second = temp.path().join("second.jpg");
        let duplicate = temp.path().join("duplicate.png");
        fs::write(&first, b"abc").expect("first");
        fs::write(&second, b"xyz").expect("second");
        fs::write(&duplicate, b"abc").expect("duplicate");
        let one = store.import_file(&first).expect("import first");
        let two = store.import_file(&second).expect("import second");
        store.import_file(&duplicate).expect("import same bytes");
        let mut expected = vec![one, two];
        expected.sort_by(|a, b| a.content_id.cmp(&b.content_id));
        assert_eq!(store.list().expect("verified sorted list"), expected);
        let reopened = WallpaperStore::open(&store.root).expect("reopen");
        assert_eq!(reopened.list().expect("list after reopen"), expected);
        assert_eq!(fs::read(&first).expect("source unchanged"), b"abc");
        assert_eq!(fs::read(&duplicate).expect("source unchanged"), b"abc");
    }

    fn first_index_bucket(store: &WallpaperStore) -> PathBuf {
        let index = store.cache_dir().join(CACHE_INDEX);
        let first = fs::read_dir(index)
            .expect("index directory")
            .next()
            .expect("first directory")
            .expect("first directory entry")
            .path();
        let second = fs::read_dir(first)
            .expect("index shard")
            .next()
            .expect("second directory")
            .expect("second directory entry")
            .path();
        fs::read_dir(second)
            .expect("index bucket shard")
            .next()
            .expect("index bucket")
            .expect("index bucket entry")
            .path()
    }

    #[test]
    fn index_scan_budgets_reject_excessive_shards_without_writes() {
        let (temp, store) = fixture();
        let source = temp.path().join("source.jpg");
        fs::write(&source, b"preserve-source").expect("source");
        let expected = store.import_file(&source).expect("import");
        let cache = store.cache_dir();
        assert!(validate_cache_index(&cache).expect("normal index"));
        let original = first_index_bucket(&store);
        let original_bytes = fs::read(&original).expect("original bucket");
        let extra = cache.join(CACHE_INDEX).join("extra-test-bucket");
        fs::copy(&original, &extra).expect("add valid extra index bucket");

        let file_limit = validate_cache_index_with_limits(&cache, 10, 1)
            .expect_err("more than one bucket exceeds test budget");
        assert!(file_limit
            .to_string()
            .contains("index-file traversal limit"));
        let dir_limit = validate_cache_index_with_limits(&cache, 2, 10)
            .expect_err("native sharded index exceeds two directories");
        assert!(dir_limit.to_string().contains("directory traversal limit"));

        assert_eq!(fs::read(&extra).expect("extra intact"), original_bytes);
        assert_eq!(
            fs::read(&original).expect("original intact"),
            original_bytes
        );
        assert_eq!(
            fs::read(&source).expect("source intact"),
            b"preserve-source"
        );
        fs::remove_file(extra).expect("clean fixture only");
        assert_eq!(
            store.list().expect("native index still valid"),
            vec![expected]
        );
    }

    #[test]
    fn list_rejects_oversized_index_rows_without_modifying_store_or_source() {
        let (temp, store) = fixture();
        let source = temp.path().join("original.jpg");
        fs::write(&source, b"keep-source").expect("source fixture");
        store.import_file(&source).expect("store fixture");
        let bucket = first_index_bucket(&store);
        let mut oversized = vec![b'\n'];
        oversized.extend(vec![b'x'; MAX_INDEX_ROW_BYTES as usize + 1]);
        fs::write(&bucket, &oversized).expect("inject oversized index record");
        let failure = store.list().expect_err("oversized index must fail closed");
        assert!(failure.to_string().contains("64 KiB"));
        assert_eq!(fs::read(&bucket).expect("read-only index"), oversized);
        assert_eq!(fs::read(&source).expect("original intact"), b"keep-source");
    }

    #[test]
    fn index_row_reader_preserves_valid_unterminated_and_crlf_prefix() {
        let (temp, store) = fixture();
        let source = temp.path().join("source.jpg");
        fs::write(&source, b"content").expect("fixture");
        let expected = store.import_file(&source).expect("import");
        let bucket = first_index_bucket(&store);
        let normal = fs::read(&bucket).expect("physical cacache bucket");
        assert_eq!(normal.first(), Some(&b'\n'));
        validate_index_bucket(&bucket).expect("valid native records");

        let mut crlf_prefix = b"\r\n".to_vec();
        crlf_prefix.extend_from_slice(&normal[1..]);
        fs::write(&bucket, &crlf_prefix).expect("CRLF fixture");
        validate_index_bucket(&bucket).expect("CRLF prefix accepted");
        fs::write(&bucket, &normal).expect("restore exact original");
        assert_eq!(
            store.list().expect("verified inventory after restore"),
            vec![expected]
        );
        assert_eq!(fs::read(&source).expect("source intact"), b"content");
    }

    #[test]
    fn list_rejects_corrupt_index_without_modifying_it_or_original() {
        let (temp, store) = fixture();
        let source = temp.path().join("source.jpg");
        fs::write(&source, b"abc").expect("source");
        store.import_file(&source).expect("import");
        let bucket = first_index_bucket(&store);
        fs::write(&bucket, b"\nbad-hash\t{\"key\":\"bogus\"}")
            .expect("simulate a damaged index row");
        let before = fs::read(&bucket).expect("corrupted state");
        assert!(store.list().is_err());
        assert_eq!(fs::read(&bucket).expect("list must be read-only"), before);
        assert_eq!(fs::read(&source).expect("source must be untouched"), b"abc");
    }

    #[test]
    fn list_rejects_well_checksums_rows_with_missing_required_fields() {
        let (temp, store) = fixture();
        let source = temp.path().join("source.jpg");
        fs::write(&source, b"abc").expect("source");
        let saved = store.import_file(&source).expect("import");
        let metadata = cacache::metadata_sync(store.cache_dir(), &saved.content_id)
            .expect("metadata lookup")
            .expect("stored index entry");
        // Missing 'size': valid JSON and checksum, but cacache would skip it.
        let row = format!(
            r#"{{"key":"{}","integrity":"{}","time":1,"metadata":null,"raw_metadata":null}}"#,
            saved.content_id, metadata.integrity
        );
        let hash = format!("{:x}", Sha256::digest(row.as_bytes()));
        let bucket = first_index_bucket(&store);
        fs::write(&bucket, format!("\n{}\t{}", hash, row)).expect("corrupt index fixture");
        let before = fs::read(&bucket).expect("corrupt bytes");
        assert!(store.list().is_err());
        assert_eq!(fs::read(&bucket).expect("read-only"), before);
        assert_eq!(fs::read(&source).expect("original"), b"abc");
    }

    #[test]
    fn list_fails_closed_for_missing_content_and_invalid_index_key() {
        let (temp, store) = fixture();
        let source = temp.path().join("source.jpg");
        fs::write(&source, b"abc").expect("source");
        let saved = store.import_file(&source).expect("import");
        let cache = store.cache_dir();
        let metadata = cacache::metadata_sync(&cache, &saved.content_id)
            .expect("metadata lookup")
            .expect("indexed content");
        cacache::remove_hash_sync(&cache, &metadata.integrity).expect("simulate a missing blob");
        assert!(store.list().is_err());
        assert_eq!(fs::read(&source).expect("source remains intact"), b"abc");

        let (_another_temp, another_store) = fixture();
        cacache::write_sync(another_store.cache_dir(), "invalid-key", b"abc")
            .expect("simulate a foreign index key");
        assert!(another_store.list().is_err());
    }

    #[test]
    fn init_refuses_existing_user_files_and_mismatched_marker() {
        let temp = tempfile::tempdir().expect("isolated fixture");
        let pictures = temp.path().join("pictures");
        fs::create_dir(&pictures).expect("existing folder");
        fs::write(pictures.join("keep.jpg"), b"user original").expect("original fixture");
        assert!(WallpaperStore::init(&pictures).is_err());
        assert_eq!(
            fs::read(pictures.join("keep.jpg")).expect("untouched"),
            b"user original"
        );

        let (_temp, store) = fixture();
        fs::write(store.root.join(MARKER), b"ezwallpaper-store-v2\n")
            .expect("simulate future marker");
        assert!(WallpaperStore::open(&store.root).is_err());
    }

    #[test]
    fn import_is_copy_only_deduplicated_and_survives_reopen() {
        let (temp, store) = fixture();
        let first = temp.path().join("one.png");
        let second = temp.path().join("other.jpeg");
        fs::write(&first, b"abc").expect("first");
        fs::write(&second, b"abc").expect("same bytes");
        let one = store.import_file(&first).expect("first import");
        let two = store.import_file(&second).expect("second import");
        let key = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(one.content_id, key);
        assert_eq!(one, two);
        assert_eq!(one.size_bytes, 3);
        assert_eq!(fs::read(&first).expect("original"), b"abc");
        assert_eq!(fs::read(&second).expect("original"), b"abc");

        let reopened = WallpaperStore::open(&store.root).expect("reopen store");
        assert_eq!(reopened.inspect(key).expect("verified lookup"), one);
    }

    #[test]
    fn safe_export_refuses_overwrite_and_keeps_originals() {
        let (temp, store) = fixture();
        let original = temp.path().join("original.png");
        fs::write(&original, b"abc").expect("source fixture");
        let saved = store.import_file(&original).expect("import");
        let dest = temp.path().join("exported.png");
        assert_eq!(
            store.export(&saved.content_id, &dest).expect("export"),
            saved
        );
        assert_eq!(fs::read(&dest).expect("export contents"), b"abc");
        let before = fs::read_dir(temp.path()).expect("entries").count();
        assert!(store.export(&saved.content_id, &dest).is_err());
        assert_eq!(fs::read(&dest).expect("still old export"), b"abc");
        assert_eq!(fs::read(&original).expect("original not moved"), b"abc");
        assert_eq!(fs::read_dir(temp.path()).expect("entries").count(), before);
    }

    #[test]
    fn missing_entries_and_invalid_ids_fail_closed_without_export_files() {
        let (temp, store) = fixture();
        let missing = format!("sha256:{}", "0".repeat(64));
        let output = temp.path().join("not-created.jpg");
        assert!(store.inspect("sha256:INVALID").is_err());
        assert!(store.inspect(&missing).is_err());
        assert!(store.export(&missing, &output).is_err());
        assert!(!output.exists());
        assert_eq!(fs::read_dir(temp.path()).expect("entries").count(), 1);
    }

    #[test]
    fn missing_and_empty_imports_are_rejected_without_modifying_source() {
        let (temp, store) = fixture();
        assert!(store.import_file(temp.path().join("not-there")).is_err());
        let empty = temp.path().join("empty.jpg");
        fs::write(&empty, b"").expect("empty source");
        assert!(store.import_file(&empty).is_err());
        assert_eq!(fs::read(&empty).expect("unchanged input"), b"");
    }

    #[cfg(unix)]
    #[test]
    fn store_root_symlink_and_export_symlink_are_rejected() {
        use std::os::unix::fs::symlink;
        let (temp, store) = fixture();
        let alias = temp.path().join("alias-store");
        symlink(&store.root, &alias).expect("store symlink");
        assert!(WallpaperStore::open(&alias).is_err());

        let src = temp.path().join("source");
        fs::write(&src, b"content").expect("source");
        let entry = store.import_file(&src).expect("import");
        let link = temp.path().join("alias-export");
        symlink(&src, &link).expect("export symlink");
        assert!(store.export(&entry.content_id, &link).is_err());
        assert_eq!(fs::read(&src).expect("original"), b"content");
    }

    struct BrokenInput;
    impl Read for BrokenInput {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::ConnectionReset,
                "fixture stream failure",
            ))
        }
    }

    #[test]
    fn failed_stream_reports_an_error() {
        assert!(hash_copy(BrokenInput, io::sink()).is_err());
    }
    /// Skip LRU tests when the host mount or platform cannot maintain atime and
    /// the runtime intentionally fails closed (for example Linux `noatime`).
    fn require_atime_or_skip(store: &WallpaperStore) -> bool {
        if let Some(reason) = platform_atime_reason(&store.cache_dir()) {
            eprintln!("skipping atime-dependent store test: {}", reason);
            return false;
        }
        true
    }

    #[cfg(not(windows))]
    #[test]
    fn read_only_gc_preview_protects_pins_and_uses_the_shared_recency_ranking() {
        let (temp, store) = fixture();
        if !require_atime_or_skip(&store) {
            return;
        }
        let files = [
            ("small", b"12".as_slice()),
            ("medium", b"1234".as_slice()),
            ("large", b"123456".as_slice()),
        ];
        let mut ids = Vec::new();
        for (name, bytes) in files {
            let path = temp.path().join(name);
            fs::write(&path, bytes).expect("fixture source");
            ids.push(store.import_file(path).expect("import").content_id);
        }
        let root = store.root.clone();
        let before = store.list().expect("verified inventory");
        let report = store.analyze_recency().expect("recency");
        let preview = store
            .preview_gc(5, &[ids[0].clone()])
            .expect("read-only preview");
        assert_eq!(preview.verified_entry_count, 3);
        assert_eq!(preview.verified_total_bytes, 12);
        assert_eq!(preview.supplied_pinned_bytes, 2);
        assert_eq!(preview.supplied_pinned_ids, vec![ids[0].clone()]);
        assert_eq!(preview.suggested_candidates.len(), 2);
        // The candidate order must be the recency order with the pin removed,
        // i.e. the same ranking admission-time eviction uses.
        let expected: Vec<String> = report
            .entries
            .iter()
            .filter(|entry| entry.content_id != ids[0])
            .take(2)
            .map(|entry| entry.content_id.clone())
            .collect();
        let actual: Vec<String> = preview
            .suggested_candidates
            .iter()
            .map(|candidate| candidate.content_id.clone())
            .collect();
        assert_eq!(actual, expected, "preview must share the admission ranking");
        assert_eq!(preview.suggested_reclaim_bytes, 10);
        assert_eq!(preview.estimated_remaining_bytes, 2);
        assert_eq!(preview.remaining_over_budget_bytes, 0);
        assert!(preview.analyzable);
        assert!(!preview.deletes_performed);
        assert!(!preview.active_references_verified);
        for candidate in &preview.suggested_candidates {
            assert!(candidate.reason.contains("least-recently-used"));
            assert!(candidate.effective_millis >= candidate.accessed_millis);
        }
        assert_eq!(store.list().expect("same inventory"), before);
        assert!(root.join(".ezwallpaper-store").exists());
    }

    #[test]
    fn read_only_gc_preview_never_claims_safety_for_unknown_active_refs() {
        let (temp, store) = fixture();
        let source = temp.path().join("single.png");
        fs::write(&source, b"content").expect("fixture");
        let saved = store.import_file(&source).expect("import");
        let id = saved.content_id;
        let all_pinned = store
            .preview_gc(0, &[id.clone(), id.clone()])
            .expect("deduplicate explicit pins");
        assert_eq!(all_pinned.supplied_pinned_ids, vec![id.clone()]);
        assert_eq!(all_pinned.protected_pinned_ids, vec![id.clone()]);
        assert_eq!(all_pinned.suggested_reclaim_bytes, 0);
        assert_eq!(all_pinned.remaining_over_budget_bytes, 7);
        assert!(all_pinned.suggested_candidates.is_empty());
        assert!(store
            .preview_gc(1, &["sha256:".to_owned() + &"0".repeat(64)])
            .is_err());
        assert!(store.preview_gc(1, &["not-a-digest".to_owned()]).is_err());
        let below_budget = store.preview_gc(100, &[]).expect("no pressure");
        assert!(below_budget.suggested_candidates.is_empty());
        assert_eq!(fs::read(&source).expect("source unchanged"), b"content");
    }

    fn temp_store() -> (tempfile::TempDir, WallpaperStore) {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = WallpaperStore::init(dir.path().join("store")).expect("init store");
        (dir, store)
    }

    fn write_file(dir: &Path, name: &str, body: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, body).expect("write fixture");
        path
    }

    #[cfg(target_os = "linux")]
    fn blob_for(store: &WallpaperStore, id: &str) -> PathBuf {
        let metadata = cacache::metadata_sync(store.cache_dir(), id)
            .expect("metadata lookup")
            .expect("index row");
        blob_path(&store.cache_dir(), &metadata.integrity)
    }

    #[cfg(target_os = "linux")]
    fn set_blob_times(store: &WallpaperStore, id: &str, accessed: u64, modified: u64) {
        let blob = blob_for(store, id);
        let file = OpenOptions::new()
            .write(true)
            .open(&blob)
            .expect("open blob for timestamps");
        let times = fs::FileTimes::new()
            .set_accessed(UNIX_EPOCH + Duration::from_secs(accessed))
            .set_modified(UNIX_EPOCH + Duration::from_secs(modified));
        file.set_times(times).expect("set explicit timestamps");
    }

    #[cfg(target_os = "linux")]
    fn blob_times(store: &WallpaperStore, id: &str) -> (u64, u64) {
        let meta = fs::metadata(blob_for(store, id)).expect("stat blob");
        (
            meta.accessed()
                .expect("atime")
                .duration_since(UNIX_EPOCH)
                .expect("after epoch")
                .as_secs(),
            meta.modified()
                .expect("mtime")
                .duration_since(UNIX_EPOCH)
                .expect("after epoch")
                .as_secs(),
        )
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn verification_reads_preserve_explicit_blob_atimes_and_ranking() {
        let (dir, store) = temp_store();
        if !require_atime_or_skip(&store) {
            return;
        }
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        let a = store.import_file(&first).expect("import a").content_id;
        let b = store.import_file(&second).expect("import b").content_id;
        let c = store.import_file(&third).expect("import c").content_id;
        // effective = max(accessed, modified): b(300) > a(200) > c(150).
        set_blob_times(&store, &a, 200, 100);
        set_blob_times(&store, &b, 100, 300);
        set_blob_times(&store, &c, 150, 150);

        for _ in 0..3 {
            assert_eq!(store.list().expect("verified list").len(), 3);
            assert!(store.inspect(&a).is_ok());
            let report = store.analyze_recency().expect("recency");
            assert!(report.analyzable, "reason: {:?}", report.reason);
            let order: Vec<&str> = report
                .entries
                .iter()
                .map(|entry| entry.content_id.as_str())
                .collect();
            assert_eq!(order, vec![c.as_str(), a.as_str(), b.as_str()]);
        }
        assert_eq!(blob_times(&store, &a), (200, 100));
        assert_eq!(blob_times(&store, &b), (100, 300));
        assert_eq!(blob_times(&store, &c), (150, 150));

        store
            .set_policy(&policy_with(2_500, Vec::new()))
            .expect("policy");
        let preview = store.preview_gc(2_500, &[]).expect("preview");
        assert_eq!(preview.suggested_candidates.len(), 1);
        assert_eq!(preview.suggested_candidates[0].content_id, c);
        let incoming = write_file(dir.path(), "d.bin", &[4u8; 1_000]);
        let outcome = store.import_file_with_policy(&incoming).expect("admission");
        assert_eq!(outcome.evicted.len(), 2);
        assert_eq!(outcome.evicted[0].content_id, c);
        assert_eq!(outcome.evicted[1].content_id, a);
        assert_eq!(blob_times(&store, &b), (100, 300));
        assert!(store.inspect(&b).is_ok());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn noatime_mounts_and_unknown_mounts_fail_closed() {
        let mountinfo = concat!(
            "1 0 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw\n",
            "2 1 0:30 / /tmp rw,nosuid,noatime shared:2 - tmpfs none rw\n",
            "3 2 0:31 / /tmp/ezw\\040store rw,relatime shared:3 - ext4 /dev/sdb1 rw\n",
            "4 1 0:32 / /var/lib/ezw rw,nosuid shared:4 - ext4 /dev/sdc1 rw,noatime\n"
        );
        // Longest-prefix match: the nested relatime mount overrides /tmp.
        assert!(noatime_mount_reason(Path::new("/tmp/ezw store/cache"), mountinfo).is_none());
        let reason = noatime_mount_reason(Path::new("/tmp/other/cache"), mountinfo)
            .expect("noatime mount detected");
        assert!(reason.contains("noatime"));
        // A superblock noatime option also fails closed.
        assert!(noatime_mount_reason(Path::new("/var/lib/ezw/cache"), mountinfo).is_some());
        // The relatime root mount stays analyzable.
        assert!(noatime_mount_reason(Path::new("/home/user/store/cache"), mountinfo).is_none());
        // A path without any covering mount entry fails closed.
        let partial = "2 1 0:30 / /tmp rw,relatime shared:2 - tmpfs none rw\n";
        assert!(noatime_mount_reason(Path::new("/srv/ezw/cache"), partial).is_some());

        // Stacked mounts at the same mount point keep both rows in mountinfo,
        // bottom first and active top mount last; the later row must win.
        let bottom_relatime_top_noatime = concat!(
            "1 0 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw\n",
            "5 1 0:33 / /srv/stack rw,relatime - tmpfs tmpfs rw\n",
            "6 1 0:34 / /srv/stack rw,noatime - tmpfs tmpfs rw\n"
        );
        let bottom_noatime_top_relatime = concat!(
            "1 0 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw\n",
            "5 1 0:33 / /srv/stack rw,noatime - tmpfs tmpfs rw\n",
            "6 1 0:34 / /srv/stack rw,relatime - tmpfs tmpfs rw\n"
        );
        assert!(
            noatime_mount_reason(Path::new("/srv/stack/cache"), bottom_relatime_top_noatime)
                .is_some()
        );
        assert!(
            noatime_mount_reason(Path::new("/srv/stack/cache"), bottom_noatime_top_relatime)
                .is_none()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn recency_fails_closed_when_platform_atime_is_unavailable() {
        let (dir, store) = temp_store();
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        store.import_file(&first).expect("import a");
        store.import_file(&second).expect("import b");
        let Some(reason) = platform_atime_reason(&store.cache_dir()) else {
            return;
        };
        let report = store.analyze_recency().expect("recency report");
        assert!(!report.analyzable);
        assert_eq!(report.reason.as_deref(), Some(reason.as_str()));
        store
            .set_policy(&policy_with(1_500, Vec::new()))
            .expect("policy");
        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        let err = store
            .import_file_with_policy(&third)
            .expect_err("unanalysable atime must refuse eviction");
        assert!(format!("{}", err).contains("refusing to evict"));
        assert_eq!(store.list().expect("list").len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn windows_store_recency_fails_closed_without_reliable_atime() {
        let (dir, store) = temp_store();
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        store.import_file(&first).expect("import a");
        store.import_file(&second).expect("import b");
        let report = store.analyze_recency().expect("recency report");
        assert!(!report.analyzable);
        assert!(report.reason.unwrap_or_default().contains("access-time"));
        store
            .set_policy(&policy_with(1_500, Vec::new()))
            .expect("policy");
        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        let err = store
            .import_file_with_policy(&third)
            .expect_err("windows must refuse to evict");
        assert!(format!("{}", err).contains("refusing to evict"));
        assert_eq!(store.list().expect("list").len(), 2);
    }

    fn policy_with(max_bytes: u64, pinned: Vec<String>) -> StorePolicy {
        StorePolicy {
            schema_version: 1,
            max_bytes,
            eviction: EvictionPolicy::Lru,
            pinned,
        }
    }

    #[test]
    fn policy_round_trips_and_requires_a_version_marker() {
        let (_dir, store) = temp_store();
        assert!(store.policy().expect("no policy yet").is_none());

        let policy = policy_with(1_500, Vec::new());
        store.set_policy(&policy).expect("set policy");
        assert_eq!(store.policy().expect("read policy"), Some(policy.clone()));

        // Unknown version must be rejected, never migrated.
        fs::write(
            store.root.join(POLICY),
            b"ezwallpaper-store-policy-v9\n{\"schema_version\":1,\"max_bytes\":1,\"eviction\":\"lru\"}",
        )
        .expect("corrupt policy");
        let err = store.policy().expect_err("unknown version rejected");
        assert!(format!("{}", err).contains("unsupported store policy version"));

        // A zero budget is refused rather than meaning "evict everything".
        store.set_policy(&policy).expect("restore policy");
        let err = store
            .set_policy(&policy_with(0, Vec::new()))
            .expect_err("zero budget rejected");
        assert!(format!("{}", err).contains("must be positive"));

        store.clear_policy().expect("clear policy");
        assert!(store.policy().expect("cleared").is_none());
        store.clear_policy().expect("clear is idempotent");
    }

    #[test]
    fn accounting_counts_unique_payload_bytes_only() {
        let (dir, store) = temp_store();
        let first = write_file(dir.path(), "a.bin", &[7u8; 400]);
        let duplicate = write_file(dir.path(), "a-copy.bin", &[7u8; 400]);
        let second = write_file(dir.path(), "b.bin", &[9u8; 600]);

        store.import_file_with_policy(&first).expect("import a");
        let dedup = store
            .import_file_with_policy(&duplicate)
            .expect("import duplicate");
        assert!(dedup.evicted.is_empty());
        store.import_file_with_policy(&second).expect("import b");

        let entries = store.list().expect("list");
        assert_eq!(entries.len(), 2);
        let total: u64 = entries.iter().map(|entry| entry.size_bytes).sum();
        assert_eq!(total, 1_000);

        let report = store.analyze_recency().expect("recency");
        assert_eq!(report.verified_total_bytes, 1_000);
        assert_eq!(report.entries.len(), 2);
    }

    #[test]
    fn store_without_a_policy_never_evicts() {
        let (dir, store) = temp_store();
        let first = write_file(dir.path(), "a.bin", &[1u8; 900]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 900]);
        store.import_file_with_policy(&first).expect("import a");
        let outcome = store
            .import_file_with_policy(&second)
            .expect("import b without policy");
        assert!(outcome.evicted.is_empty());
        assert_eq!(store.list().expect("list").len(), 2);
    }

    #[cfg(not(windows))]
    #[test]
    fn admission_evicts_the_least_recently_used_entry_first() {
        let (dir, store) = temp_store();
        if !require_atime_or_skip(&store) {
            return;
        }
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);

        // Written in order, so write time is the only recency signal available.
        let first_id = store.import_file(&first).expect("import a").content_id;
        let second_id = store.import_file(&second).expect("import b").content_id;
        store
            .set_policy(&policy_with(2_500, Vec::new()))
            .expect("policy");

        let report = store.analyze_recency().expect("recency");
        assert!(report.analyzable, "reason: {:?}", report.reason);
        // Admission must evict exactly what the report ranks first, whatever
        // timestamp granularity this filesystem actually provides.
        let least_recent = report
            .entries
            .iter()
            .find(|entry| !entry.pinned)
            .expect("an unpinned entry exists")
            .content_id
            .clone();
        assert!(least_recent == first_id || least_recent == second_id);

        let outcome = store
            .import_file_with_policy(&third)
            .expect("policy import");
        assert_eq!(outcome.evicted.len(), 1);
        assert_eq!(outcome.evicted[0].content_id, least_recent);
        assert_eq!(outcome.evicted_bytes, 1_000);
        let remaining: Vec<String> = store
            .list()
            .expect("list")
            .into_iter()
            .map(|entry| entry.content_id)
            .collect();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.contains(&outcome.imported.content_id));
        // Index row and blob are both gone, so the inventory stays consistent.
        assert!(store.inspect(&least_recent).is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn pinned_entries_survive_eviction_and_outrank_recency() {
        let (dir, store) = temp_store();
        if !require_atime_or_skip(&store) {
            return;
        }
        let oldest = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let middle = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let newest = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        let oldest_id = store.import_file(&oldest).expect("import a").content_id;
        let middle_id = store.import_file(&middle).expect("import b").content_id;

        store
            .set_policy(&policy_with(2_500, vec![oldest_id.clone()]))
            .expect("policy with pin");
        let report = store.analyze_recency().expect("recency");
        let pinned_entry = report
            .entries
            .iter()
            .find(|entry| entry.content_id == oldest_id)
            .expect("pinned entry present");
        assert!(pinned_entry.pinned);

        let outcome = store
            .import_file_with_policy(&newest)
            .expect("import under pin");
        // The pinned oldest entry stays even though it ranks as least recent.
        assert_eq!(outcome.evicted.len(), 1);
        assert_eq!(outcome.evicted[0].content_id, middle_id);
        assert!(store.inspect(&oldest_id).is_ok());
    }

    #[cfg(not(windows))]
    #[test]
    fn admission_refuses_when_every_unpinned_entry_is_pinned() {
        let (dir, store) = temp_store();
        if !require_atime_or_skip(&store) {
            return;
        }
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let first_id = store.import_file(&first).expect("import a").content_id;
        store.import_file(&second).expect("import b");
        store
            .set_policy(&policy_with(1_500, vec![first_id.clone()]))
            .expect("policy");

        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        let err = store
            .import_file_with_policy(&third)
            .expect_err("cannot admit without evicting a pin");
        assert!(format!("{}", err).contains("cannot admit"));
        // Nothing was evicted by the failed attempt except the unpinned victim,
        // so verify the pinned entry is still present.
        assert!(store.inspect(&first_id).is_ok());
    }

    #[test]
    fn lru_order_uses_access_time_then_content_id() {
        let sample = |id: &str, accessed: u128, modified: u128| RecencySample {
            content_id: id.to_string(),
            size_bytes: 1,
            accessed_nanos: accessed,
            modified_nanos: modified,
        };
        // A read after the write outranks an older write.
        let mut samples = vec![
            sample("bb", 300, 100),
            sample("aa", 200, 200),
            sample("cc", 100, 100),
        ];
        lru_order(&mut samples);
        assert_eq!(
            samples
                .iter()
                .map(|s| s.content_id.as_str())
                .collect::<Vec<_>>(),
            vec!["cc", "aa", "bb"]
        );
        // Equal recency falls back to the content ID so the order is stable.
        let mut tied = vec![sample("zz", 500, 500), sample("yy", 500, 500)];
        lru_order(&mut tied);
        assert_eq!(tied[0].content_id, "yy");
        // A read never ranks older than its own write.
        let mut read_after_write = vec![sample("old", 900, 100), sample("new", 150, 150)];
        lru_order(&mut read_after_write);
        assert_eq!(read_after_write[0].content_id, "new");
    }

    #[test]
    fn unmaintained_access_times_are_detected() {
        let sample = |accessed_secs: u128, modified_secs: u128| RecencySample {
            content_id: format!("{:064x}", modified_secs),
            size_bytes: 1,
            accessed_nanos: accessed_secs * 1_000_000_000,
            modified_nanos: modified_secs * 1_000_000_000,
        };
        // Distinct access seconds: usable ranking.
        assert!(unmaintained_reason(&[sample(10, 10), sample(20, 20)]).is_none());
        // One entry is always usable.
        assert!(unmaintained_reason(&[sample(10, 10)]).is_none());
        // A shared access second older than the newest write means the
        // timestamp stopped advancing while writes continued.
        let reason = unmaintained_reason(&[sample(10, 10), sample(10, 40)])
            .expect("frozen access times detected");
        assert!(reason.contains("does not appear to maintain access times"));
        // A shared access second at or after the newest write is what a normal
        // verification read produces, so it must not be treated as frozen.
        assert!(unmaintained_reason(&[sample(50, 10), sample(50, 40)]).is_none());
        // Same access second and writes in the same second: nothing to rank yet,
        // and the entry-level nanos still order it deterministically.
        assert!(unmaintained_reason(&[sample(50, 50), sample(50, 50)]).is_none());
    }

    #[test]
    fn blob_path_matches_the_cacache_layout() {
        let (dir, store) = temp_store();
        let source = write_file(dir.path(), "a.bin", &[5u8; 64]);
        let saved = store.import_file(&source).expect("import");
        let metadata = cacache::metadata_sync(store.cache_dir(), &saved.content_id)
            .expect("metadata")
            .expect("index row");
        let blob = blob_path(&store.cache_dir(), &metadata.integrity);
        assert!(
            blob.is_file(),
            "derived blob path must exist: {}",
            blob.display()
        );
        assert_eq!(
            fs::read(&blob).expect("read blob"),
            fs::read(&source).expect("read source")
        );
    }

    #[test]
    fn concurrent_imports_are_serialized_by_the_store_lock() {
        let (dir, store) = temp_store();
        store
            .set_policy(&policy_with(10_000, Vec::new()))
            .expect("policy");
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let a = store.clone();
        let b = store.clone();
        let handle_a = std::thread::spawn(move || a.import_file_with_policy(&first));
        let handle_b = std::thread::spawn(move || b.import_file_with_policy(&second));
        handle_a.join().expect("thread a").expect("import a");
        handle_b.join().expect("thread b").expect("import b");
        assert_eq!(store.list().expect("list").len(), 2);
    }

    #[test]
    fn a_leftover_lock_file_does_not_block_imports() {
        let (dir, store) = temp_store();
        // Simulate a crashed process: the file exists but no flock is held.
        fs::write(store.root.join(LOCK), b"").expect("leftover lock file");
        let source = write_file(dir.path(), "a.bin", &[3u8; 100]);
        store
            .import_file_with_policy(&source)
            .expect("leftover lock must not block");
        assert_eq!(store.list().expect("list").len(), 1);
    }

    fn index_bucket_files(store: &WallpaperStore) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut pending = vec![store.cache_dir().join(CACHE_INDEX)];
        while let Some(dir) = pending.pop() {
            if let Ok(items) = fs::read_dir(&dir) {
                for item in items.flatten() {
                    let path = item.path();
                    if path.is_dir() {
                        pending.push(path);
                    } else {
                        found.push(path);
                    }
                }
            }
        }
        found
    }

    #[cfg(not(windows))]
    #[test]
    fn eviction_writes_a_tombstone_and_reclaims_the_blob() {
        let (dir, store) = temp_store();
        if !require_atime_or_skip(&store) {
            return;
        }
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        store.import_file(&first).expect("import a");
        store.import_file(&second).expect("import b");
        store
            .set_policy(&policy_with(2_500, Vec::new()))
            .expect("policy");

        // Ask the report which entry ranks lowest instead of assuming that
        // import order equals recency order on every filesystem.
        let report = store.analyze_recency().expect("recency");
        let victim = report
            .entries
            .first()
            .expect("an entry to evict")
            .content_id
            .clone();
        let survivor = report
            .entries
            .get(1)
            .expect("a surviving entry")
            .content_id
            .clone();
        let victim_metadata = cacache::metadata_sync(store.cache_dir(), &victim)
            .expect("metadata")
            .expect("index row");
        let victim_blob = blob_path(&store.cache_dir(), &victim_metadata.integrity);
        let survivor_metadata = cacache::metadata_sync(store.cache_dir(), &survivor)
            .expect("metadata")
            .expect("index row");
        let survivor_blob = blob_path(&store.cache_dir(), &survivor_metadata.integrity);
        assert!(victim_blob.is_file() && survivor_blob.is_file());

        store
            .import_file_with_policy(&third)
            .expect("evicting import");

        // The strict validator accepts cacache's tombstone, listing still works
        // and the reclaimed blob is really gone.
        let remaining = store.list().expect("store remains listable after a delete");
        assert_eq!(remaining.len(), 2);
        assert!(
            !victim_blob.exists(),
            "evicted blob must be reclaimed: {}",
            victim
        );
        assert!(survivor_blob.is_file(), "surviving blob must be untouched");
    }

    #[test]
    fn a_tombstone_with_a_non_zero_size_is_still_rejected() {
        let (dir, store) = temp_store();
        let source = write_file(dir.path(), "a.bin", &[4u8; 32]);
        store.import_file(&source).expect("import");
        let bucket = index_bucket_files(&store)
            .into_iter()
            .next()
            .expect("index bucket");
        // A row that claims deletion but keeps a size is corruption, not a
        // tombstone, and must not be silently accepted.
        let key = format!("sha256:{}", "0".repeat(64));
        let record = format!(
            "{{\"key\":\"{}\",\"integrity\":null,\"time\":0,\"size\":42,\"metadata\":null,\"raw_metadata\":null}}",
            key
        );
        let hash = format!("{:x}", Sha256::digest(record.as_bytes()));
        let mut file = OpenOptions::new()
            .append(true)
            .open(&bucket)
            .expect("open bucket");
        file.write_all(format!("\n{}\t{}", hash, record).as_bytes())
            .expect("append malformed tombstone");
        let err = store.list().expect_err("malformed tombstone rejected");
        assert!(
            format!("{}", err).contains("tombstone declares a non-zero size"),
            "unexpected error: {}",
            err
        );
    }
    #[cfg(not(windows))]
    #[test]
    fn gc_apply_deletes_the_least_recently_used_candidates() {
        let (dir, store) = temp_store();
        if !require_atime_or_skip(&store) {
            return;
        }
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        store.import_file(&first).expect("import a");
        store.import_file(&second).expect("import b");
        store.import_file(&third).expect("import c");

        let report = store.analyze_recency().expect("recency");
        let victim = report.entries[0].content_id.clone();
        let preview = store.preview_gc(2_500, &[]).expect("preview");
        assert_eq!(preview.suggested_candidates.len(), 1);
        assert_eq!(preview.suggested_candidates[0].content_id, victim);

        let outcome = store.apply_gc(2_500, &[]).expect("apply");
        assert_eq!(outcome.status, "GC_APPLIED");
        assert!(outcome.deletes_performed);
        assert_eq!(outcome.suggested_candidates.len(), 1);
        assert_eq!(outcome.suggested_candidates[0].content_id, victim);
        assert_eq!(outcome.estimated_remaining_bytes, 2_000);
        assert_eq!(outcome.remaining_over_budget_bytes, 0);
        assert!(store.inspect(&victim).is_err());
        assert_eq!(store.list().expect("list").len(), 2);

        // Under budget again: a second call does not delete anything.
        let again = store.apply_gc(2_500, &[]).expect("second apply");
        assert!(!again.deletes_performed);
        assert!(again.suggested_candidates.is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn gc_keeps_policy_and_explicit_pins() {
        let (dir, store) = temp_store();
        if !require_atime_or_skip(&store) {
            return;
        }
        let first = write_file(dir.path(), "a.bin", &[1u8; 1_000]);
        let second = write_file(dir.path(), "b.bin", &[2u8; 1_000]);
        let third = write_file(dir.path(), "c.bin", &[3u8; 1_000]);
        store.import_file(&first).expect("import a");
        store.import_file(&second).expect("import b");
        store.import_file(&third).expect("import c");

        let report = store.analyze_recency().expect("recency");
        let oldest = report.entries[0].content_id.clone();
        let middle = report.entries[1].content_id.clone();
        let newest = report.entries[2].content_id.clone();

        store
            .set_policy(&policy_with(2_500, vec![oldest.clone()]))
            .expect("policy with a durable pin");
        let preview = store
            .preview_gc(2_500, std::slice::from_ref(&middle))
            .expect("preview with explicit pin");
        assert_eq!(preview.supplied_pinned_ids, vec![middle.clone()]);
        let protected = preview.protected_pinned_ids.clone();
        assert!(protected.contains(&oldest) && protected.contains(&middle));
        assert_eq!(preview.suggested_candidates.len(), 1);
        assert_eq!(preview.suggested_candidates[0].content_id, newest);

        let outcome = store
            .apply_gc(2_500, std::slice::from_ref(&middle))
            .expect("apply with pins");
        assert!(outcome.deletes_performed);
        assert_eq!(outcome.suggested_candidates[0].content_id, newest);
        assert!(store.inspect(&oldest).is_ok());
        assert!(store.inspect(&middle).is_ok());
        assert!(store.inspect(&newest).is_err());
    }

    #[test]
    fn gc_apply_rejects_a_missing_explicit_pin_without_deleting() {
        let (dir, store) = temp_store();
        let first = write_file(dir.path(), "a.bin", &[4u8; 1_000]);
        store.import_file(&first).expect("import");
        let before = store.list().expect("list");
        let missing = format!("sha256:{}", "0".repeat(64));
        let err = store
            .apply_gc(1, &[missing])
            .expect_err("missing pin rejected before deletion");
        assert!(format!("{}", err).contains("pinned content ID missing"));
        assert_eq!(store.list().expect("unchanged"), before);
    }

    #[test]
    fn gc_plan_refuses_to_rank_an_unanalysable_report() {
        let (_dir, store) = temp_store();
        let report = RecencyReport {
            schema_version: 1,
            analyzable: false,
            reason: Some("test: access times are not maintained".to_string()),
            verified_total_bytes: 0,
            verified_entry_count: 0,
            entries: Vec::new(),
        };
        let preview = store
            .gc_plan_from_report(&report, 0, &[], false)
            .expect("preview of an unanalysable report");
        assert!(!preview.analyzable);
        assert!(preview.suggested_candidates.is_empty());
        assert!(!preview.deletes_performed);

        let err = store
            .gc_plan_from_report(&report, 0, &[], true)
            .expect_err("apply must refuse an unanalysable report");
        assert!(format!("{}", err).contains("refusing to apply GC"));
    }
}
