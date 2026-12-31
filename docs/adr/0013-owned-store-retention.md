# ADR 0013: Owned-store admission and reference-aware retention

Status: Accepted (maintainer decision 2026-12-13: D1 logical quota as
proposed, D2 LRU eviction on admission, D3 atime-based recency analysis)
Date: 2026-11-26
Revised: 2026-12-13
Issue: #57
Extends: ADR 0003

## Context

The opt-in Core-owned CAS deduplicates content by SHA-256 and supports import, inspect, export, verified inventory and read-only GC preview. Preview protects only explicitly supplied pins; it does not establish safety for deletion. The legacy download directory is user-owned. Issue #57 and dotfiles#84 request a persistent pool budget of 500,000,000 bytes, independent of provider transfer budgets (#79).

## Decision

- Reuse the existing version-marked CAS and its verified inventory. Require an explicit store root and opt-in retention policy. Never adopt or delete legacy download directories or user exports.
- Account quota as the sum of unique verified payload bytes, not filesystem allocation, index overhead, temporary bytes or network traffic. Deduplicated imports consume no additional logical payload quota. (D1, as proposed.)
- Admission is **LRU-evicting when the policy is enabled**: an import that would exceed the limit first selects least-recently-used eligible entries until the new content fits, then imports. Existing protected content stays readable and rotation continues. This deliberately replaces the earlier "reject instead of delete" default; see Risks. The policy stays opt-in per store, and a store without it never evicts. (D2, maintainer decision.)
- Keep provenance (provider, acquisition time, source URL when available, and original/derived relationships) separate from immutable bytes. Multiple origins may point to one content ID. Never persist tokens or authorization headers. Define versioned metadata and migration before rollout.
- Recency authority is the **filesystem access time (atime) of the CAS blob**, analysed by GC itself ("active detection"). Explicit pins remain supported and always outrank atime. GC orders candidates by atime ascending, with content ID as a deterministic tie-breaker, so "least recently used" and "oldest access" are the same ranking. A copy exported outside the store is not owned by GC. (D3, maintainer decision; the limits of this authority are recorded under Risks and must be respected by implementations.)
- atime must never be trusted blindly. If the blob's atime cannot be read, is clearly not maintained by the filesystem (for example all entries share a coarse timestamp while the store has a longer history), or the platform is known to disable atime updates, GC must **fail closed**: report the store as unanalysable and evict nothing rather than ranking on meaningless timestamps.
- GC remains available as a separate explicit operation. Preview lists candidate IDs, reclaimable logical bytes, reasons, atime values and protected pins without changing files. Both the explicit GC and the admission-time eviction share one ranking implementation so preview and real eviction can never disagree.
- Serialize quota admission, import commit, reference updates and deletion with a store-scoped lock shared by all cooperating processes. Recalculate eligibility under the lock immediately before deletion; never execute a stale preview blindly.
- Before enabling deletion, verify cacache's index and blob removal semantics against the pinned dependency, including deduplicated content and interrupted operations. Do not directly unlink internal paths or accept deletion paths from metadata. A failed operation must not silently corrupt inventory or release a live reference; journal/reconcile partial operations and fail closed on uncertainty.
- Implement in independent slices: non-mutating policy/metadata, atime analysis and preview; locked quota admission; admission-time LRU eviction behind the opt-in policy; explicit GC. The same backend verification gate applies before the first eviction, not only before the explicit GC command. No daemon and no background expiry are required.

## Risks

- **atime is a weak authority on this architecture.** Two independent reasons, both verified in source at `43f3c21`:
  1. The CAS blob is read by `WallpaperStore::export` through `SyncReader` and `hash_copy`, which refreshes atime. Verification paths (`list`, `inspect`, `analyze_recency`, `preview_gc` and `gc`) use `open_blob_for_verification` in `crates/ezwallpaper-core/src/store.rs` (Linux `O_NOATIME` with a normal-open fallback when the flag is denied or unsupported) and sort keys before verifying. On Linux, verification reads therefore do not refresh atime unless the fallback path is taken; on other Unix platforms (such as macOS) they can still refresh atime. Rotation runs `rotation_cli::run_rotation` against files in the download directory and never touches the store. Atime is therefore not "currently displayed": it primarily tracks exports, so an entry in active use outside export can look stale.
  2. Filesystem support varies: Linux commonly mounts `relatime` (updates only when the previous atime predates mtime or is over a day old) or `noatime` (never updates), and Windows NTFS disables last-access updates by default. Under `noatime` an atime ranking is arbitrary, so Linux mountinfo `noatime` detection (preferring the later entry for stacked mounts at the same mount point) and Windows fail closed (`analyzable=false`, eviction refused).
  3. Where verification opens cannot avoid atime updates (non-Linux platforms or the Linux `O_NOATIME` fallback), verification reads can still refresh atime and the implementation cannot distinguish a consumer's access from its own verification read. The unmaintained-access-time check flags a shared access second that predates the newest write; a common fresh access time at or after the newest write is not treated as a frozen timestamp.
- Consequence: until rotation reads from the store or the app records access timestamps itself, atime-based LRU is an approximation that can evict content the user still wants. Implementations must surface this in `doctor`-style output and must honour the fail-closed rule above. A later ADR may replace atime with an application-recorded access timestamp, which would give the same LRU semantics without depending on mount options.
- **LRU eviction on admission removes content without a separate user action.** A user who imports past the limit can lose entries they never chose to delete. This is accepted by the maintainer decision above, but it must stay behind an explicit opt-in policy and must never apply to unmarked directories, legacy download dirs or user exports.

## Alternatives

- Reuse legacy --dir for retention: rejected because ownership and external references cannot be established.
- Evict on every import (LRU): **chosen** by the maintainer on 2026-12-13, reversing the earlier rejection, on the condition that it stays opt-in and never touches unmarked or legacy directories. The reversal is recorded so a later reader does not treat the original rejection as current.
- Application-recorded access timestamps instead of atime: deferred, not rejected. It gives the same LRU ordering without depending on mount options and is the recommended follow-up if atime proves unreliable in practice.
- New database/CAS: defer; evaluate only if existing backend and versioned metadata cannot satisfy verified transaction/recovery requirements.

## Consequences

Existing default behavior stays unchanged; only a store that explicitly enables the policy evicts. With the policy enabled, a full pool evicts least-recently-used eligible entries instead of refusing the import, so acquisition can remove content the user never selected for deletion. Persistent logical capacity, in-flight transfer limits and physical disk usage remain separate metrics. Recency quality is bounded by the OS atime behaviour described under Risks, and a store whose timestamps look unmaintained is reported as unanalysable rather than cleaned.

## Acceptance

Offline fixtures must prove deduplication accounting, exact/over-limit admission, LRU ordering by atime with content-ID tie-break, pin protection outranking atime, preview/eviction ranking agreement, fail-closed behaviour when atime is unreadable or evidently unmaintained, stale preview rejection, concurrent mutation serialization and crash recovery. Actual deletion remains gated on backend-specific verification and independent review. Tests must never mutate a real desktop or user files.

Diagram impact: none - the existing architecture figure already depicts the isolated Core-owned CAS and future garbage collection; this proposed policy introduces no new component, dependency direction or implemented data flow. Update the figure when an approved implementation changes its depicted contracts.

## Evidence/References

- ADR 0003: independent opt-in content store
- Issue #57 and downstream dotfiles#84: persistent pool retention requirements
- Issue #79: separate provider streaming and batch limits
- `crates/ezwallpaper-core/src/store.rs`: verified inventory and read-only preview
