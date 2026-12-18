# Explicit store GC sharing the LRU recency ranking

Issue: #347
Status: COMPLETED
Owner: agent
Started: 2026-12-18
Last checkpoint: 2026-12-18

## Objective

Give the opt-in owned store an explicit GC command whose plan ranks entries by
the same access-recency ordering that admission-time eviction uses, and which
deletes only when explicitly asked.

## Goal alignment

Epic: #60
Goal: G-06
Contribution type: USER_JOURNEY
Gap: After #342 the store can still only preview candidates by size; ADR 0013 requires preview and eviction to share the atime ranking, report reasons and protected pins, and provide a separate explicit GC operation that recomputes under the lock.
Acceptance criterion: `store gc --dry-run` reports candidates in the same LRU order as admission without changing files; `store gc --apply` recomputes under the store lock and deletes only unpinned LRU candidates, refusing when recency is unanalysable.
Before: At c320136 `preview_gc` sorts by descending size, reports neither atime nor reasons, uses no policy pins, and no explicit delete command exists.
After: `preview_gc`/`gc --dry-run` share the LRU ranking and report candidates with atime and reason plus protected pins; `apply_gc`/`gc --apply` deletes under the lock and fails closed.
Evidence plan: Offline cargo tests for preview rank agreement, pin protection, dry-run no-change, apply deletion, fail-closed, and stale-preview recompute; CLI smoke; required CI at the PR head.
Priority rationale: ADR 0013 is accepted and this is the next slice; it changes only the opt-in store and no defaults for stores without a policy.
Remaining unassessed: Real atime behaviour on users' filesystems; rotation still does not read from the store; provenance and reference integration remain open under #57.

## Non-goals

No provenance metadata, no rotation reference integration, no background
collector or daemon, no automatic expiry, no schema migration, no change to
`--dir` or to import/export/inspect, and no deletion outside an initialized
store.

## Must-read context

AGENTS.md; docs/adr/0013-owned-store-retention.md; docs/adr/0003-owned-content-store.md;
crates/ezwallpaper-core/src/store.rs; src/main.rs (`StoreOperation`, `run_store`);
docs/examples/store-gc-preview.md; README.md store section.

## Current facts

- Repository/head SHA: c320136 on master.
- `StoreGcPreview` reports `suggested_candidates: Vec<StoredWallpaper>` sorted by size descending, with `status: READ_ONLY_UNSAFE_TO_DELETE_PREVIEW`; no atime or reason field and no policy pins.
- `analyze_recency` returns entries sorted least-recently-used first (effective time = max(atime, mtime)); `import_file_with_policy` uses it for admission.
- cacache 13.1.0 deletes by appending a tombstone row; `remove_entry` removes the index row then the blob.
- Supported platforms vs unassessed: Linux local build verified; CI Linux/macOS/Windows remain the platform evidence.

## Constraints and invariants

Preview is read-only. Apply must hold the store-scoped lock and recompute the
plan under it; never execute a stale preview. Pinned entries (policy pins and
explicit `--pin`) always outrank recency. Refuse to rank or delete when access
times are unanalysable. Reuse the existing ranking helper; do not add a second
ordering. Never touch unmarked directories, legacy `--dir` or user exports.
Tests are offline and never touch a desktop.

## Acceptance criteria

- [x] Preview and apply use the single LRU ranking from `analyze_recency`.
- [x] The report includes candidates with atime values and a reason, plus protected pins.
- [x] `gc --dry-run` changes no files or index rows.
- [x] `gc --apply` deletes only unpinned LRU candidates, index then blob, and reports what it removed.
- [x] Apply recomputes under the lock and refuses when recency is unanalysable.
- [x] Explicit and policy pins survive a GC.
- [x] The legacy `gc-preview` uses the same ranking.
- [x] Docs describe the dry-run/apply contract and the atime caveat.
- [x] Required CI passed at the verified head dec127a (run 50302838406); the squash merge is bd4eb33.

## Implementation slices

- [x] 1. Added `GcCandidate` and richer `StoreGcPreview`; `preview_gc` uses the recency ranking.
- [x] 2. Added `apply_gc` (lock, recompute, delete, fail closed).
- [x] 3. Added the `store gc` CLI with explicit `--apply`, policy defaults and JSON output.
- [x] 4. Updated README, the example doc, architecture text and the diagram.
- [x] 5. Offline tests for each acceptance criterion (4 new GC tests; 100 core tests total).

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Rust quality | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings` | clean | clean locally; CI pending |
| Code tests | `cargo test --workspace --all-targets --offline` | all green | pass locally: 122 + 6 + 100 (228 total) |
| CLI smoke | `store gc`, `store gc --apply`, `store gc-preview` | stdout and exit codes recorded | pass locally: dry-run left 3 entries; apply removed 1; policy pin protected |
| Plan integrity | CI `Agent plan integrity` | success at PR head | pending |

## Decision gates

None. ADR 0013 approved the explicit GC operation. This slice must not add a
background collector or change defaults for stores without a policy.

## Evidence log

- 2026-12-18: implemented `GcCandidate`, richer `StoreGcPreview`, `preview_gc`/`apply_gc` over the shared recency ranking, `store gc`, and docs. Local gates: fmt/clippy clean; `cargo test --workspace --all-targets` 122 + 6 + 100 pass; CLI smoke: dry-run left 3 entries, apply removed the LRU entry, policy pin survived.
- 2026-12-18: CI at head 267a592 failed only `Platform tests (macos-latest)`: the new fail-closed test asserted
  on hand-set atime values, and on macOS the verification read in `list` refreshed them so the test
  could see different access seconds. Replaced it with `gc_plan_refuses_to_rank_an_unanalysable_report`,
  which feeds a constructed `RecencyReport` to the new internal `gc_plan_from_report`; the atime
  heuristic itself stays covered by `unmaintained_access_times_are_detected`. Also corrected ADR 0013's
  risk text: `list`/`inspect` verify by reading blobs, so the earlier claim that only `export` reads
  them was wrong, and verification reads may themselves refresh atime.
- 2026-12-18: second CI failure (head 456d3bd) was `admission_refuses_when_every_unpinned_entry_is_pinned`
  on macOS: verification reads refresh atime to a common recent second, so `unmaintained_reason` treated
  a normal store as frozen and admission refused with a different error. The heuristic now flags only a
  shared access second older than the newest write; the unit test covers both cases. Admission and GC
  now proceed on macOS instead of failing closed for that artificial reason.
- 2026-12-18: PR #348 merged as bd4eb33; all ten checks success at final head
  dec127a (run 50302838406). Plan completed in a follow-up PR because the
  inline-completion rule (#349) landed after this implementation merged.
- Gate review (after #335, #336, #342 for G-06): the offline store policy/eviction tests are the new evidence; real 4K composition and live provider conformance remain UNASSESSED. This slice completes the explicit-GC step of the already-accepted ADR 0013 and makes no claim about the G-06 end-to-end gate.
- 2026-12-18: read `store.rs` — `preview_gc` sorts by size descending and has no atime/reason/policy-pin fields; `analyze_recency` is the shared LRU source; `remove_entry` deletes index row then blob.

## Deviations and discoveries

- 2026-12-18: the implementation PR #348 merged as bd4eb33 before the inline
  completion rule (#349) existed, so this plan was completed in a follow-up
  completion PR as the rule still allows for that case.
- 2026-12-18: the macOS platform job was cancelled by the runner several times
  during the PR's CI; reruns passed. Unrelated to the change.

## Resume from here

Nothing remains for this plan. Merge this completion PR; `Closes #347` in its
body closes the Issue. Blocker: none.

## Completion

Final commit: bd4eb33 (squash merge of PR #348; verified head dec127a)
CI run: https://github.com/pkking/ezwallpaper/actions/runs/50302838406 (success at dec127a)
E2E artifact: not applicable
Remaining unassessed items: real atime behaviour on users' filesystems; rotation still does not read from the store; provenance and reference integration remain open under #57
