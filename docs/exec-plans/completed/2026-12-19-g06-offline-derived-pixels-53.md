# 2026-12-19-g06-offline-derived-pixels-53: G-06 offline pool, per-output selection and derived pixels

Issue: #53
Status: COMPLETED
Owner: agent
Started: 2026-12-19
Last checkpoint: 2026-12-19

## Objective

Produce the named next G-06 acceptance evidence with one offline, end-to-end CLI
journey that any machine can rerun: a local landscape/portrait pool is filtered
by per-output decoded pixel floors through the real `ezwallpaper rotate next
--dry-run --json`, each selected candidate becomes an exact per-output
physical-pixel asset through the real `ezwallpaper derive`, and an independent
pure-Python decoder (not image-rs) reads the derived pixels back to prove
dimensions, crop and letterbox geometry.

## Goal alignment

Epic: #60
Goal: G-06
Contribution type: USER_JOURNEY
Gap: G-06's next acceptance step is "End-to-end offline local 4K/portrait candidate selection and per-output derived pixels" (docs/agents/goal-gates.md). At b2a8c70 no test drives a local pool through candidate selection and derivation: `src/rotation_cli.rs` tests per-output floors with 2x1/1x2 PNG bytes, `crates/ezwallpaper-core/src/image_assets.rs` tests derive with 8x4..16x8 fixtures, and no test reads derived pixels back with a decoder independent of image-rs.
Acceptance criterion: One offline CLI journey proves, for a 3840x2160 landscape output and a 1080x1920 portrait output, that only decoded-floor-eligible local files are selected, that each selected file is derived to the exact output size without squeezing or stretching (center crop, scaled crop, letterbox), and that sources, state and desktop stay untouched.
Before: At b2a8c70 `rotate next` floor filtering and `derive` are covered only by unit tests on tiny fixtures; the full-size 4K/portrait path is UNASSESSED, and the last G-06 gate review (docs/exec-plans/completed/2026-12-18-store-explicit-gc-57.md) records "real 4K composition ... remain UNASSESSED".
After: A CI job runs the real debug CLI on synthetic 4K/portrait pools and an independent decoder verifies the derived pixels; the result is reproducible offline evidence for the offline half of the G-06 step.
Evidence plan: `tests/test_g06_pool_derivation_cli.py` against the built binary with a stub-only PATH; run locally and in the CI `Offline CLI acceptance` step at the PR head; record the run URL below.
Priority rationale: P0 G-01 needs a real hourly/24h session and G-02 needs physical displays, neither available here (BLOCKED_EVIDENCE). P1 G-03's next step needs real lockscreen/SDDM/Plymouth sessions and a privileged root-owned importer, which requires an ADR and a human decision (BLOCKED_EVIDENCE / BLOCKED_DECISION). G-06 is the highest-priority gate whose next step is offline. After four merged G-06 implementation PRs (#335, #336, #342, #348) that added isolated store/budget evidence, the catalog asks for higher-level end-to-end evidence rather than another unit test.
Remaining unassessed: Rendering a derived 4K/portrait asset on a compositor or physical output; live provider responses and quotas; EXIF-rotated, transparent WebP and JPEG sources through this journey; Windows and macOS (the Python journey runs only on the Ubuntu CI job).

## Non-goals

- No change to CLI flags, defaults, Core/CLI boundaries, store behavior or desktop side effects.
- No compositor, niri/Noctalia, GPU, physical monitor or 4K rendering claim; derived-file pixels are not screen pixels.
- No network access, provider call, token or live download.
- No EXIF/JPEG/WebP fixtures, derivative cache keys or new dependencies (Python standard library only).
- No state elevation of G-06 in the goal catalog; only the observed evidence boundary is recorded.

## Must-read context

- `crates/ezwallpaper-core/src/image_assets.rs`: `probe_image`, `derive_image` (cover/contain, staged no-clobber publish).
- `crates/ezwallpaper-core/src/rotation.rs`: pure `plan_rotation` (content-ID shuffle bag).
- `src/rotation_cli.rs`: `load_profile`, `selected_candidates` (decoded floors), `run_rotation` (dry-run stays offline).
- `src/main.rs`: `Probe`, `Derive`, `Rotate Next` JSON output shapes.
- `tests/test_desktop_adapter_contract.py`: existing real-CLI subprocess pattern and `EZ_WALLPAPER_TEST_BINARY`.
- `scripts/png_integrity.py`: bounded 8-bit RGB/RGBA PNG structure validator (no pixels).
- `docs/agents/goal-gates.md`, `docs/agents/testing.md`, `.github/workflows/ci.yml` (`Offline CLI acceptance`).

## Current facts

- Repository/head SHA: `b2a8c70fd81532ee724f7a32a62f42ccf836e12c` (origin/master == master after the 2026-12-19 fetch).
- CI checks actually observed: master push [run 50332783894](https://github.com/pkking/ezwallpaper/actions/runs/50332783894) concluded `success` at b2a8c70. Open PR #352 (docs-only plan completion for #343) is mergeable with all selected checks green at `ea00a52`; its only remaining action is a human merge, so it is not reworked here.
- Gate triage on this machine (2026-12-19): G-01 next step needs a real scheduled niri session (24h soak NOT TESTED) -> BLOCKED_EVIDENCE. G-02 next step needs opt-in physical reconnect/HPD -> BLOCKED_EVIDENCE. G-03 next step needs same-epoch desktop/lockscreen/SDDM sessions and a root-owned importer -> BLOCKED_EVIDENCE / BLOCKED_DECISION. G-04 is P2. G-05 is support work. G-06 next step is offline -> executable.
- G-06 gate review: #335 (CLI batch budget), #336/#342 (store quota and LRU admission), #343/#344 (niri SHA pin, CI) and #348 (explicit GC) added budget, store and CI evidence. None of them exercised a local pool through selection and full-size derivation; the completed GC plan keeps real 4K composition UNASSESSED. The higher-level test requested by the review cadence is this journey.
- Existing behavior and limitations (FACT from source at b2a8c70): `selected_candidates` decodes every pool file with `probe_image`, skips undecodable files with a stderr warning, applies optional `min_width`/`min_height` floors on EXIF-adjusted dimensions and keys candidates by SHA-256 content ID. A dry-run passes `backend: None` and writes no state. `derive_image` refuses to overwrite, applies `resize_to_fill` (cover) or `resize` + centered RGBA overlay (contain), and reports `source_content_id` and the derived `content_id`.
- Local measurement (debug build of b2a8c70 on this machine, 16 cores; not CI evidence): encoding a 3840x2160 PNG fixture in pure Python takes 0.07 s; `derive` 3840x2160 -> 3840x2160 and 4096x2160 -> 3840x2160 take 1.3 s each and are pixel-exact (stripe edges at x=896/1920/2944, i.e. a center crop); `derive` 1080x1920 -> 1080x1920 takes 0.3 s; `derive` 5120x2880 -> 3840x2160 takes 14.8 s (Lanczos3 resampling in an unoptimized build). The derived PNG has one Paeth scanline and Up scanlines thereafter. A per-byte pure-Python readback of a 4K image takes about 1.1 s.
- Supported platforms vs unassessed: `probe`/`derive`/`rotate next` are headless Core/CLI code on Linux, Windows and macOS; this journey runs only in the Ubuntu CI job.

## Constraints and invariants

- Core stays headless; nothing here changes Rust code. The journey calls the CLI only as a subprocess.
- Only `rotate next --dry-run` is used, so no wallpaper IPC, state file or lock is created; `derive` writes only inside the test's temporary directory.
- The subprocess PATH contains no executable, so no desktop command can be invoked even by mistake.
- No secret, token or network access; fixtures are generated deterministically from the Python standard library.
- Pool sources must stay byte-identical; an existing derived destination must never be replaced.

## Acceptance criteria

- [x] Selection: for a profile with floors DP-1 3840x2160 and HDMI-A-1 1080x1920, `rotate next --dry-run --json` reports `select` for both outputs, each selected path is a floor-eligible file, each reported content ID equals an independently computed SHA-256, undersized (1920x1080, 720x1280) and corrupt pool files are never selected and are reported on stderr, `applied_path_observed` and `visually_verified` are false, and no state/lock file appears. A pool whose files each fail one floor axis reports `empty_pool` with floors and `select` without them.
- [x] Derived pixels: `derive --fit cover --format png` of the eligible candidates at 3840x2160 and 1080x1920 reports those dimensions and the source `source_content_id`; an independent decoder confirms exact dimensions, interior source colors, a 4096x2160 source center-cropped to 3840x2160 (stripe edges at x=896/1920/2944 within 1 px) and a 1440x2560 portrait scaled to 1080x1920 (tone edge at y=960 within 4 px).
- [x] Letterbox: a 1080x540 source derived with `--fit contain` into 1080x1920 is RGBA, opaque and source-colored in rows 690..1229, and fully transparent elsewhere.
- [x] Non-destructive: a second `derive` to an existing destination exits non-zero and leaves its bytes unchanged; every pool file keeps its original SHA-256.
- [x] Isolation: the journey passes with a PATH containing no executable and never invokes `rotate next` without `--dry-run`.
- [x] CI `Offline CLI acceptance` runs the test after `cargo build --bin ezwallpaper` and keeps its log under `artifacts/ci/`; `docs/agents/testing.md` states the test and its evidence boundary.
- [x] Final required CI passed at the PR head: run 50463309857 at 61d4a74 concluded `success` (8 jobs success, 2 Noctalia jobs skipped because not selected). The completion commit after it changes only this plan and `docs/agents/goal-gates.md`; its own run is recorded in the PR body.

## Implementation slices

- [x] 1. Add `tests/test_g06_pool_derivation_cli.py`: deterministic PNG fixture writer, independent scanline reconstruction reusing `scripts/png_integrity.py` for structure, a decoder self-test over all five scanline filters, and the offline journey (selection, per-axis floors, cover, scaled cover, contain, no-overwrite, untouched sources).
- [x] 2. Run the test in the CI `Offline CLI acceptance` step and document it in `docs/agents/testing.md`.
- [x] 3. Record the local and PR-head CI results in this plan and in the G-06 row of `docs/agents/goal-gates.md` without changing the gate's state label.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Decoder self-test | `python3 -m unittest discover -s tests -p 'test_g06_pool_derivation_cli.py' -v` (after `cargo build --bin ezwallpaper`) | all filter types round-trip; journey assertions pass | PASS locally 2026-12-19: 7 tests OK |
| Journey timing | same command | completes in bounded time with the debug binary | PASS locally: 11.8 s and 12.3 s on two runs (debug binary, 16 cores) |
| Plan validator self-tests | `python3 -m unittest discover -s tests -p 'test_agent_plan.py' -v` | OK | PASS locally: 29 tests OK |
| Plan integrity | `python3 scripts/validate_agent_plan.py` with a local `pull_request` event | `PLAN INTEGRITY OK` | PASS locally (exit 0, online Issue check) and in the `Agent plan integrity` job of run 50463309857 |
| CI selector tests | `python3 -m unittest discover -s tests -p 'test_ci_integration_scope.py' -v` | OK (ci.yml edit selects native wpaperd E2E) | PASS locally: 6 tests OK; `test_ci_native_cache.py` 45 OK; `test_ci_native_cache_report.py` 15 OK; `test_png_integrity.py` 7 OK |
| Rust quality | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used` | exit 0 (no Rust change) | PASS locally: exit 0 and exit 0 |
| Rust unit tests | `cargo test --workspace --all-targets --verbose` | all passed (no Rust change) | PASS locally: 228 passed, 0 failed (122 + 0 + 6 + 100) |
| Offline CLI smoke | `cargo run -- --help`; `cargo run -- --version`; `cargo run -- doctor` | exit 0; no wallpaper change | PASS locally: exit 0 each; `ezwallpaper 0.3.0`; `doctor` printed `verified_desktop_change: false` |
| PR head CI | all required jobs at the PR head | success or honestly reported | PASS: run 50463309857 at 61d4a74, 8 success and 2 skipped (Noctalia jobs not selected); the journey ran in `Offline CLI acceptance` (7 tests in 13.1 s) |

## Decision gates

None. The slice adds a test, one CI invocation line and documentation; it changes no CLI default, dependency, on-disk naming, provider boundary or desktop effect.

## Evidence log

- 2026-12-19: `git fetch origin` via `GIT_SSH_COMMAND='ssh -F /dev/null -o BatchMode=yes'` exit 0; origin/master = b2a8c70fd81532ee724f7a32a62f42ccf836e12c = master.
- 2026-12-19: master push run 50332783894 at b2a8c70 concluded `success` (observed with `gh run list`).
- 2026-12-19: local debug build of b2a8c70 succeeded; `/tmp` timing probe produced the measurements in Current facts. No repository file was changed by the probe.
- 2026-12-19: `EZ_WALLPAPER_TEST_BINARY=target/debug/ezwallpaper python3 -m unittest discover -s tests -p 'test_g06_pool_derivation_cli.py' -v` -> 7 tests OK in 11.8 s (second run 12.3 s) with the working tree that becomes the first commit of this branch.
- 2026-12-19: mutation check (scratch script, not committed): a squeezed stripe layout, a left-aligned instead of centred crop, a wrong band colour, a stretched source without letterbox and a letterbox at the wrong offset are each rejected by the journey's own checkers, while the genuine centred crop and 0.75x downscale are accepted.
- 2026-12-19: required offline commands on the same tree, each exit 0: `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used`; `cargo test --workspace --all-targets --verbose` (228 passed, 0 failed); `cargo run -- --help`; `cargo run -- --version` (`ezwallpaper 0.3.0`); `cargo run -- doctor` output includes `verified_desktop_change: false`. Local Cargo used the scratch `CARGO_HOME` described below.
- 2026-12-19: `python3 -m unittest discover -s tests -p 'test_agent_plan.py' -v` -> 29 OK. `test_ci_integration_scope.py` 6 OK, `test_ci_native_cache.py` 45 OK, `test_ci_native_cache_report.py` 15 OK, `test_png_integrity.py` 7 OK.
- 2026-12-19: `python3 scripts/validate_agent_plan.py` with a local `pull_request` event (base b2a8c70, the intended PR body and a GitHub token for the open-Issue check) -> exit 0, `PLAN INTEGRITY OK: Issue #53 -> docs/exec-plans/active/2026-12-19-g06-offline-derived-pixels-53.md (active)`. `requires_wpaperd_native` on the changed paths -> True.
- 2026-12-19: `python3 -m unittest discover -s tests` (full discovery, binary present) -> 376 tests, 2 failures, both the pre-existing `test_adapter_boundaries.py` cases described below.
- 2026-12-19: PR #353 opened from `g06-offline-derived-pixels-53`. Run [50463309857](https://github.com/pkking/ezwallpaper/actions/runs/50463309857) at `61d4a748abe8e622e7e4604b290bee9a4433cb7f`: `success`. Jobs success: Rust quality, Agent plan integrity, Classify affected integration tests, Rust tests and CLI smoke, Platform tests (windows-latest), Platform tests (macos-latest), Agent contract self-tests, Sway headless visual E2E (native wpaperd selected by the `ci.yml` edit). Skipped, not passed: Noctalia live-verification safety tests and Noctalia v5.2.1 + Sway dual-render E2E (not selected for these paths). The `Offline CLI acceptance` log shows the journey command and `Ran 7 tests in 13.116s` followed by `OK`.

## Deviations and discoveries

- The sandbox mounts `~/.cargo/registry` read-only, and the repository tracks no Cargo.lock, so a plain `cargo build` tried to download newly resolved crate versions and failed (exit 101). Workaround used only for local verification: a scratch `CARGO_HOME=/tmp/ezw-cargo-home-g06` seeded with a copy of the already-cached crate archives and the same mirror config. Nothing in the repository or the owner's Cargo home was modified. CI resolves its own dependencies and does not depend on this.
- `cargo` generated an untracked `Cargo.lock` in the worktree; it is not part of this change and is not committed.
- More than 80 older plans under `docs/exec-plans/active/` still say "inspect PR CI and merge" for PRs that no longer exist as open. They are archival work (MAINTENANCE) and are intentionally untouched by this product slice.
- `tests/test_adapter_boundaries.py` (not selected by any CI job) has two failing tests at b2a8c70 because it greps `src/backend/noctalia.rs` for the older call text `noctalia_ipc(&set_args)?`; the code now uses the injected `ipc(&set_args)?` seam. The Noctalia adapter is still isolated, so this is a stale test expectation, not a boundary violation. It is outside this slice and is reported for a separate MAINTENANCE change.
- Design correction during implementation: the first floor fixture put a 1920x2160 file in a pool also used for the 1080x1920 output and expected `empty_pool`. The CLI correctly selected it, because `min_width`/`min_height` are independent per-axis minima, not an aspect check. The test now uses one pool per output whose files each fail exactly one axis.
- This machine runs a live niri Wayland session (`doctor`: `desktop: niri`, `session: Wayland`). The journey therefore never calls `rotate next` without `--dry-run`, passes an explicit `--state` path inside its temporary directory and strips desktop variables from the child environment.

## Resume from here

A maintainer reviews and merges PR #353; after the merge, confirm that the master push run for the merge commit succeeds. Expected result: master contains the journey and the updated G-06 evidence row. Blocker: human review only.

## Completion

Final commit: 61d4a748abe8e622e7e4604b290bee9a4433cb7f (all code, test, workflow and testing-document changes); the completion commit after it changes only this plan and docs/agents/goal-gates.md
CI run: https://github.com/pkking/ezwallpaper/actions/runs/50463309857 at 61d4a74 (success; 8 jobs success, 2 Noctalia jobs skipped because not selected); the completion commit's own run is recorded in the PR #353 body
E2E artifact: not applicable for this slice; the Sway/wpaperd native artifact of the same run belongs to the G-01/G-02 virtual-compositor evidence, not to G-06 derived pixels
Remaining unassessed items: a compositor or physical display rendering a derived 4K/portrait asset; live provider responses and quotas; EXIF, JPEG and WebP sources through this journey; the journey on Windows and macOS (it runs only in the Ubuntu CI job)
