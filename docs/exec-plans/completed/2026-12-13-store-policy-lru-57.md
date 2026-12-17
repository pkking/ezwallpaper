# Opt-in store quota with LRU admission and atime recency

Issue: #341
Status: COMPLETED
Owner: agent
Started: 2026-12-13
Last checkpoint: 2026-12-17

## Objective

Give an explicitly initialized owned store an opt-in retention policy that
accounts unique verified payload bytes, ranks entries by access recency and
evicts least-recently-used entries only when an import would exceed the
configured limit. Stores without a policy file keep today's behaviour exactly.

## Goal alignment

Epic: #60
Goal: G-06
Contribution type: USER_JOURNEY
Gap: ADR 0013 is accepted but unimplemented: the store still has only a read-only, largest-first preview and no admission control, so a persistent pool budget cannot be enforced.
Acceptance criterion: With a policy file present, an import that would exceed max_bytes evicts the least-recently-used unpinned entry first and commits only after the store fits; without the policy file no entry is ever evicted.
Before: At 41e2362 `WallpaperStore::import_file` always commits and `preview_gc` only suggests largest-first candidates with status READ_ONLY_UNSAFE_TO_DELETE_PREVIEW.
After: `store policy set` writes a versioned policy; `store recency` reports verified access-recency analysis; `store import` honours the policy, evicting LRU entries under a store lock and failing closed when timestamps look unmaintained.
Evidence plan: Offline cargo tests covering accounting, dedup, LRU order, pin protection, fail-closed refusal, lock serialization and stale-lock recovery; required CI at the PR head.
Priority rationale: The quota contract is approved and blocks the persistent-pool work under #57; it touches only the opt-in store, no CLI defaults and no desktop state.
Remaining unassessed: Real atime behaviour on users' filesystems is unverified; rotation still does not read from the store, so recency reflects export access rather than display.

## Non-goals

No explicit `store gc --apply`, no background daemon, no automatic expiry, no
schema migration, no change to `--dir`, no change to import/export/inspect
semantics for stores without a policy, and no deletion of unmarked directories
or user exports.

## Must-read context

AGENTS.md; docs/adr/0013-owned-store-retention.md; docs/adr/0003-owned-content-store.md;
crates/ezwallpaper-core/src/store.rs; src/main.rs (`run_store`);
tests/test_agent_plan.py; .github/workflows/ci.yml.

## Current facts

- Repository/head SHA: 41e2362 (`design: accept owned CAS quota with LRU retention and atime analysis (#57) (#336)`).
- CI checks actually observed: all four required checks success at 41e2362.
- cacache 13.1.0 exposes `remove_sync(cache, key)` for the index row only and `remove_hash_sync(cache, sri)` for the content blob only; reading its `rm.rs` shows neither removes both.
- `Metadata` has no path field, but `Integrity::to_hex()` is public and cacache lays blobs out at `cache/content-v2/<algo>/<hex[0..2]>/<hex[2..4]>/<hex[4..]>`, so the blob path is derivable.
- The store imports with key = SHA-256 hex of the bytes, so one key maps to one blob; dedup collapses identical bytes onto the same key.
- Local `cargo test` works only with a writable `CARGO_HOME` inside the workspace; the default `~/.cargo/registry` is read-only here.
- Supported platforms vs unassessed: Linux local build verified; CI Linux/macOS/Windows jobs remain the platform evidence.

## Constraints and invariants

Never adopt or delete legacy `--dir` contents, external exports or unmarked
directories. Deletion only inside an initialized store with a policy file.
Index row must be removed before its blob so a crash cannot leave an index row
pointing at absent content. Every removal re-verifies the entry first.
Timestamps that look unmaintained make eviction refuse, never guess. The
policy file is atomic (tempfile + persist_noclobber) and version-marked; an
unknown version is rejected, not migrated. Tests are offline and must not
touch a desktop or user files.

## Acceptance criteria

- [x] A policy file is written atomically, version-marked, and rejected when unknown.
- [x] Accounting sums unique verified payload bytes and ignores duplicates.
- [x] Recency analysis reports per-entry access time in eviction order, pins outranking it.
- [x] Eviction refuses when access times are unreadable or evidently unmaintained.
- [x] Admission evicts least-recently-used unpinned entries until the store fits, then imports.
- [x] A store without a policy file never evicts, preserving today's behaviour.
- [x] Concurrent imports are serialized by the store lock; a leftover lock file does not block.
- [x] Required CI and all jobs pass at the final head d1eafa3 (run 49856583303).

## Implementation slices

- [x] 1. Policy type, versioned file, atomic set/read, pinned IDs.
- [x] 2. Recency analysis with derivable blob paths and fail-closed heuristic.
- [x] 3. Admission-time LRU eviction with index-then-blob removal and store lock.
- [x] 4. CLI surface (`store policy set/show/clear`, `store recency`) and README/architecture text.
- [x] 5. Offline tests for every acceptance criterion above (11 new store tests).

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Rust quality | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` | clean locally | pass in CI at 6683b8e |
| Code tests | `cargo test --workspace --all-targets --offline` | all green | pass locally (122 + 6 + 96 = 224) and in CI `Rust tests and CLI smoke` at 6683b8e |
| Offline CLI | `store policy set/show/clear`, `store recency`, evicting `store import` | stdout/exit codes recorded | pass locally: evicted the older blob, list 2, `policy show` exit 1 after clear |
| Plan integrity | CI `Agent plan integrity` | success at PR head | success at 6683b8e |

## Decision gates

None. The ADR decision is closed (#336); this plan implements the accepted
option. Any proposal to change the recency authority away from atime needs a
new ADR.

## Evidence log

- 2026-12-13: read `cacache-13.1.0/src/rm.rs` and `src/content/path.rs`. Confirmed `remove_sync` deletes only the index row and `remove_hash_sync` only the blob, and that blob paths are derivable from `Integrity::to_hex()` because `content` is a private module.
- 2026-12-13: baseline `cargo test --offline` with a workspace `CARGO_HOME` -> 122 + 6 tests pass.
- 2026-12-13: `serve` probe of cacache 13.1.0 `rm.rs` and `index.rs`: `remove_sync` appends a
  tombstone row (`integrity: null`, `size: 0`) instead of rewriting the bucket, and
  `list_sync`/`metadata_sync` already skip tombstones. The repository's strict v5 index
  preflight rejected every tombstone, which meant **no deletion was possible at all** before
  this change. The preflight now accepts exactly that shape and still rejects a tombstone with
  a non-zero size.
- 2026-12-13: local gates with a writable `CARGO_HOME`: `cargo fmt --all -- --check` clean;
  `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used`
  reported one real defect (`create(true)` without `truncate`), fixed; `cargo test --workspace
  --all-targets` -> 122 + 0 + 6 + 96 tests pass.
- 2026-12-13: CLI smoke in a scratch store: `policy set --max-bytes 2500` then importing a third
  1000-byte file evicted the entry with the smaller `effective_millis` and left two entries;
  `policy clear` succeeded and `policy show` then exited 1.
- 2026-12-17: PR #342 merged as 5f97849. All ten checks success at final head
  d1eafa3 (run 49856583303); macOS platform tests passed after a runner-cancelled
  attempt was re-run. Plan archived.
- 2026-12-16: the shared E2E failure was fixed separately in PR #344 (merged as
  ed64a30): the job now fetches the pinned experimental niri commit by SHA instead of a
  moveable branch, and the E2E job passed at that PR's head. Master was merged into
  this branch so this PR's E2E job uses the fixed checkout.
- 2026-12-13: `Rust quality` failed in CI on the `Format` step for a line in the new
  eviction test; local stable rustfmt accepted both forms, CI uses nightly. The line now
  carries the nightly form and local stable `cargo fmt --all -- --check` still passes.
- 2026-12-16: head 6683b8e92207aeff130f7d94f7f7b155cfd7a805, CI run
  https://github.com/pkking/ezwallpaper/actions/runs/49840996223: `Agent plan integrity`,
  `Agent contract self-tests`, `Rust quality`, `Rust tests and CLI smoke`,
  `Platform tests (windows-latest)` and `Platform tests (macos-latest)` success. The
  macOS job was first cancelled by the runner and passed after `gh run rerun --failed`.
  The non-required `Noctalia v5.2.1 + Sway dual-render E2E` job failed again at the same
  upstream checkout step, still because the pinned fork branch moved; it is an
  environment failure that this PR neither caused nor can fix.
- 2026-12-13: `Noctalia v5.2.1 + Sway dual-render E2E` also failed in the same run, at
  the upstream checkout step: the pinned branch of the experimental niri fork now points
  at `48d5da26e426fc5068bcaba15e8167cdf5407b46` instead of the required
  `7fd585dd44ed67644977dd9561bb6e8b3837f8f7`. Unrelated to this PR's code and recorded
  as an environment issue, not evidence about this change.
- 2026-12-13: two tests were initially flaky because they assumed import order equals recency
  order. Ordering is now unit-tested with synthetic timestamps and the integration tests derive
  the expected victim from `analyze_recency`, so they pass regardless of filesystem timestamp
  granularity.

## Deviations and discoveries

- Deletion needs two cacache calls, so a half-failure is possible. The
  implementation removes the index row first, then the blob, and reports a
  blob-removal failure instead of claiming reclaimed space.
- Under Linux `relatime` a fresh blob keeps atime equal to mtime until a read
  after 24 hours, so "atime" alone would rank entries by write time. The
  implementation uses `max(atime, mtime)` as the effective recency so a read
  never ranks older than a write, and documents that reads within the first day
  are still invisible under relatime.

## Resume from here

Open the PR and run `gh pr checks <PR>` at its head. Expected: all four
required checks success, including `Rust tests and CLI smoke` on Linux, macOS
and Windows. Then record the run URL in Completion. Blocker: none.

## Completion

Final commit: 5f97849 (squash merge of PR #342; verified head d1eafa3)
CI run: https://github.com/pkking/ezwallpaper/actions/runs/49856583303 (all ten checks success at d1eafa3; macOS job passed after a re-run of the runner-cancelled attempt)
E2E artifact: CI-only virtual evidence for this change; no desktop or provider network run
Remaining unassessed items: real atime behaviour on users' filesystems; rotation still does not read from the store, so recency reflects export access; an explicit gc apply and a background collector are not implemented
