# 2026-12-28-store-atime-verification-357: Store verification reads must not refresh atime

Issue: #357
Status: COMPLETED
Owner: agent
Started: 2026-12-28
Last checkpoint: 2026-12-31

## Objective

Make owned-store recency analysis rank by genuine blob access time instead of
the verification read that checks the blob, and fail closed when the platform
or mount options do not maintain access times (Linux `noatime`, Windows).

## Goal alignment

Epic: #60
Goal: G-06
Contribution type: USER_JOURNEY
Gap: Opt-in store retention (Issue #57) ranks blobs by atime, but verification reads refresh that atime, so repeated recency/preview/admission calls can disagree and the LRU tests fail on strictatime/tmpfs; noatime mounts and Windows rank by write time instead of refusing.
Before: At 8103b40 `analyze_recency` calls `list()` and `inspect()` (full blob reads) before sampling atime; `import_file_with_policy` runs the full verified inventory twice; `unmaintained_reason` only rejects a shared old access second.
After: Linux verification opens blobs with O_NOATIME, keys are verified in deterministic order, `import_file_with_policy` verifies once, and recency analysis reports `analyzable=false` for Linux noatime mounts and Windows; preview, admission and repeated recency agree.
Evidence plan: Offline `cargo test --workspace --all-targets`, `cargo fmt --check` and strict Clippy in required CI; explicit-timestamp regression tests run on the Ubuntu job; no compositor or physical-display evidence is claimed.
Priority rationale: This fixes a deterministic-safety regression in already implemented G-06 store retention (ADR 0013) without changing its approved atime authority; it is smaller and lower risk than a new gate journey and must land before the retention behaviour is relied on.
Remaining unassessed: macOS/other Unix filesystems without O_NOATIME still rely on the ADR 0013 atime limitation; no physical or compositor evidence applies.

## Non-goals

- No replacement of atime with application-recorded access timestamps; that
  needs a new ADR per ADR 0013.
- No change to CLI JSON schemas, policy file format, GC ordering contract or
  `export` semantics.
- No background collector, daemon, or automatic expiry.

## Must-read context

- `crates/ezwallpaper-core/src/store.rs` (`list`, `inspect`, `analyze_recency`,
  `import_file_with_policy`, `unmaintained_reason`, `lru_order`).
- `docs/adr/0013-owned-store-retention.md` (D3 atime authority, fail-closed
  rule, Risks 1-3).
- `docs/adr/0003-owned-content-store.md` (verified inventory contract).
- `docs/architecture.md` owned-store paragraph; `docs/examples/store-gc-preview.md`.
- `docs/agents/testing.md` required offline commands.

## Current facts

- Repository/head SHA: `8103b40d44be62b51c1d3e8de1a637ae649ada30` on `master`.
- CI checks actually observed: `master` CI green at the pinned revision per
  public runs; local reproduction below.
- Supported platforms vs unassessed: Linux CI runs the store tests; Windows and
  macOS run `cargo test --workspace --all-targets` in the platform matrix.
- Existing behavior and limitations: on `/tmp` (tmpfs, strictatime) repeated
  `cargo test -p ezwallpaper-core --lib store::` failed 1-3 tests per run
  (`store.rs:1478`, `:1636`, `:1869`, `:1921`, `:1927`); single tests pass and
  ext4/relatime passes. ADR 0013 Risks 3 records verification-read atime refresh.

## Constraints and invariants

- Preserve ADR 0013 D3: recency authority stays the CAS blob's filesystem atime,
  ordered by `max(atime, mtime)` with content-ID tie-break.
- Preserve verified inventory semantics (`validate_cache_index` + full SHA-256
  blob verification) for every store operation that accounts bytes.
- Never modify user exports, legacy directories or unmarked stores.
- Fail closed rather than rank on untrustworthy timestamps.
- No new network access, desktop side effects or credentials in tests.

## Acceptance criteria

- [x] Linux verification reads in `list`/`inspect`/`analyze_recency`/`preview_gc`/`apply_gc` leave blob atime unchanged; `export` still performs a normal read.
- [x] `import_file_with_policy` verifies the existing inventory once and reuses the admitted content ID when committing.
- [x] Repeated `analyze_recency`, `preview_gc` and admission eviction agree on the same victim with explicit timestamps on Linux.
- [x] Linux `noatime` mount options and Windows cause `analyzable=false` and eviction refusal.
- [x] Regression tests for explicit timestamps, mount-option parsing and platform fail-closed; existing store tests pass repeatedly on tmpfs and ext4/relatime.
- [x] `cargo fmt --all -- --check`, strict Clippy and `cargo test --workspace --all-targets` pass at the final revision.

## Implementation slices

- [x] 1. Add no-atime blob verification helper and deterministic verified inventory used by `list`/`inspect`.
- [x] 2. Refactor `analyze_recency` and `import_file_with_policy` to share one verified inventory pass and one admission hashing path.
- [x] 3. Add platform/mount fail-closed detection (Linux mountinfo `noatime`, Windows) and tests.
- [x] 4. Add explicit-timestamp regression tests and update store docs wording.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Rust quality | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used` | CI logs | local pass |
| Code tests | `cargo test --workspace --all-targets` | all tests pass | local pass (122 + 6 + 102) |
| Repeated tmpfs | `for i in $(seq 1 10); do cargo test -p ezwallpaper-core --lib store::; done` | 10/10 pass | local 10/10 + 12/12 pass |
| Relatime ext4 | `TMPDIR=/var/tmp cargo test -p ezwallpaper-core --lib store::` | all pass | local pass (38/38) |
| CLI contract | `cargo run -- --help`; `cargo run -- doctor` | unchanged offline output | covered by existing CI step |

## Decision gates

None: implementation stays inside the accepted ADR 0013 decision (atime
authority and fail-closed rule). Replacing atime with application-recorded
timestamps would require a new ADR and is explicitly out of scope.

## Evidence log

- 2026-12-28: At 8103b40, `cargo test -p ezwallpaper-core --lib store::` on
  `/tmp` (tmpfs) failed 1-3 of the LRU/GC tests per run; `TMPDIR=/var/tmp`
  (ext4 relatime) passed; single tests passed. Plan created from TEMPLATE.md.
- 2026-12-28: Implemented slices 1-4 on branch `fix/store-atime-verification-357`.
  `cargo test -p ezwallpaper-core --lib store::` passed 10/10 runs on tmpfs and
  once on `/var/tmp` (ext4 relatime); full `cargo test --workspace --all-targets`
  passed (122 + 6 + 102); `cargo fmt --all -- --check` and strict Clippy passed;
  `cargo check --workspace --all-targets --target x86_64-pc-windows-gnu` passed
  with 0 errors (one pre-existing dead-code warning).
- 2026-12-30: Final-head CI run 52754855517 passed at 17a78c2: Agent contract
  self-tests, Agent plan integrity, Classify affected integration tests, M2/M3
  source package validation, Rust quality, Rust tests and CLI smoke, Sway
  headless visual E2E, Platform tests (windows-latest, macos-latest; macOS was
  cancelled once in the GitHub runner queue and passed on rerun). Plan archived
  in the implementation PR after required checks passed.

- 2026-12-31: Independent review on PR #358 (head 96c4561) reproduced two gaps:
  (1) `noatime_mount_reason` used strict `>` for mount-point component depth, so
  for stacked/over-mounted paths with the same mount point it kept the covered
  bottom row instead of the later active row (fail-open when bottom is relatime
  and top is noatime); (2) 7 `#[cfg(not(windows))]` LRU/GC tests plus
  `verification_reads_preserve_explicit_blob_atimes_and_ranking` failed when
  `TMPDIR` was on a Linux `noatime` mount (reproduced: 8 failed, 30 passed in
  `unshare -rm` with `noatime` tmpfs). Fixed by using `>=` (later equal-depth
  mountinfo entry wins), gating those tests with `require_atime_or_skip` based
  on `platform_atime_reason`, adding stacked-mount parser cases and a runtime
  fail-closed test for unanalysable atime mounts, and syncing ADR 0013 Risks 1/3
  with `open_blob_for_verification` (`O_NOATIME` with fallback). Verified:
  `cargo fmt --all -- --check`, strict Clippy (`-D warnings -W
  clippy::unwrap_used`), `cargo test --workspace --all-targets` (122 + 6 + 103
  passed), `cargo check --workspace --all-targets --target
  x86_64-pc-windows-gnu`, and mount-namespace runs on (A) plain `noatime`
  `TMPDIR`, (B) stacked bottom `relatime` + top `noatime`, and (C) stacked
  bottom `noatime` + top `relatime` all passed (39/39 store tests each; A/B skip
  the 8 atime-dependent tests and exercise the runtime fail-closed test).

## Deviations and discoveries

- ADR 0013 Risks 3 already records that verification reads refresh atime and
  that the implementation cannot distinguish consumer access from its own
  verification read; this plan mitigates the self-inflicted part where the
  platform allows it and closes the known fail-open gaps.

## Resume from here

No further implementation action: review follow-up fixes are verified at
9b7e6c65cb6f97e43098535623b9a242c6671f5d with all required CI checks green.
The final plan-evidence commit on PR #358 must also pass required checks;
merge remains with the maintainer (store code and ADR changes are outside the
docs+tests auto-merge allowlist).

## Completion

Final commit: 9b7e6c65cb6f97e43098535623b9a242c6671f5d
CI run: https://github.com/pkking/ezwallpaper/actions/runs/52940489648
E2E artifact: not applicable (offline store correctness; Sway headless visual E2E job passed)
Remaining unassessed items: macOS and other Unix filesystems without O_NOATIME still rely on the documented ADR 0013 atime approximation; Windows runtime behaviour is compile-checked and covered by a platform-gated unit test, not executed on Linux
