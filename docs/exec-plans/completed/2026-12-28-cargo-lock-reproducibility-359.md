# 2026-12-28-cargo-lock-reproducibility-359: Track Cargo.lock and enforce --locked builds

Issue: #359
Status: COMPLETED
Owner: agent
Started: 2026-12-28
Last checkpoint: 2026-12-30

## Objective

Make workspace dependency resolution reproducible by committing `Cargo.lock`,
running project Cargo commands with `--locked`, and documenting the locked
offline test commands including the feature-gated simulated-clock suite.

## Goal alignment

Epic: #60
Goal: G-00
Contribution type: MAINTENANCE
Gap: The binary workspace has no tracked Cargo.lock even though .gitignore states it should be tracked, so CI and local builds resolve dependencies afresh and can drift; the testing guide also omits the test-clock command so the default test run reports zero tests for the simulated-clock suite.
Before: At 8103b40 no Cargo.lock is tracked, project CI cargo test/clippy/check/build commands run without --locked, and docs/agents/testing.md lists only the default workspace test command.
After: Cargo.lock is tracked, project Cargo commands in CI, platform tests and release workflows pass --locked, docs/architecture.md and AGENTS.md reflect the tracked lockfile, and docs/agents/testing.md documents the test-clock command.
Evidence plan: Offline cargo test --workspace --all-targets --locked, the feature-gated simulated-clock command, cargo fmt --check and strict Clippy in required CI; no product behaviour or platform/hardware evidence is claimed.
Priority rationale: This is a small governance/build-maintenance change that removes dependency-resolution drift for every future G-01/G-02/G-06 evidence run and fixes an incomplete local verification command, without changing product behaviour or touching an acceptance gate implementation.
Remaining unassessed: No physical or compositor evidence applies; external pinned wpaperd/Noctalia source builds keep their existing independent lockfiles.

## Non-goals

- No dependency upgrades, feature changes or source-code behaviour changes.
- No changes to external pinned upstream build recipes or their caches.
- No release notes rewrite; historical releases stay as published.

## Must-read context

- `.gitignore:3` comment about tracking Cargo.lock.
- `docs/architecture.md` operational boundaries paragraph.
- `AGENTS.md` existing-limitations paragraph.
- `.github/workflows/ci.yml`, `release-preview.yml`, `release-stable.yml`.
- `docs/agents/testing.md` required offline commands.
- `tests/rotation_simulated_clock_cli.rs:1` feature gate.

## Current facts

- Repository/head SHA: `8103b40d44be62b51c1d3e8de1a637ae649ada30` on `master`.
- CI checks actually observed: master CI green at the pinned revision.
- Supported platforms vs unassessed: Ubuntu CI runs the offline suite;
  Windows/macOS platform jobs run `cargo test --workspace --all-targets`.
- Existing behavior and limitations: `git cat-file -e HEAD:Cargo.lock` fails;
  `docs/architecture.md` says "Cargo.lock is not committed yet and dependency
  resolution is not fully pinned"; the simulated-clock integration test is
  gated by `#![cfg(all(feature = "test-clock", target_os = "linux"))]`.

## Constraints and invariants

- Keep the existing strict fmt/Clippy gates and test scope unchanged.
- Do not commit credentials, generated target artifacts or scratch Cargo homes.
- Keep external pinned wpaperd/Noctalia build invocations unchanged.
- Documentation edits must match actual commands; no passing claim without a
  run.

## Acceptance criteria

- [x] `Cargo.lock` is tracked at the repository root and resolves the current workspace.
- [x] Project cargo commands in `.github/workflows/ci.yml` use `--locked` (clippy, test, check, build, run), and release workflows use `--locked` for package/publish/install.
- [x] `docs/architecture.md`, `AGENTS.md` and `.gitignore` reflect the tracked lockfile.
- [x] `docs/agents/testing.md` documents the `--locked` commands and the `test-clock` simulated-clock command.
- [x] `cargo test --workspace --all-targets --locked`, the simulated-clock command, fmt and strict Clippy pass at the final revision.

## Implementation slices

- [x] 1. Generate and commit Cargo.lock; add --locked to workflow Cargo commands.
- [x] 2. Update architecture, AGENTS, gitignore and testing docs.
- [x] 3. Verify locked workspace tests and simulated-clock command locally.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Rust quality | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings -W clippy::unwrap_used` | CI logs | local pass |
| Code tests | `cargo test --workspace --all-targets --locked` | all tests pass | local pass with `TMPDIR=/var/tmp` (ext4 relatime) |
| Simulated clock | `cargo test --locked --features test-clock --test rotation_simulated_clock_cli -- --nocapture` | integration tests run and pass | local pass (2 tests) |
| CLI contract | `cargo run --locked -- --help`; `cargo run --locked -- doctor` | unchanged offline output | covered by existing CI step |

## Decision gates

None: committing a lockfile and using `--locked` is maintenance of the existing
workspace build, not a dependency or toolchain strategy change.

## Evidence log

- 2026-12-28: At 8103b40 `git ls-files Cargo.lock` is empty; `.gitignore:3`
  says Cargo.lock should be tracked; `docs/architecture.md` records it is not
  committed. Plan created from TEMPLATE.md.
- 2026-12-28: Committed generated Cargo.lock, added --locked to project Cargo
  commands in ci.yml/release workflows, updated docs and .gitignore.
  `cargo fmt --all -- --check` and strict Clippy `--locked` passed;
  `cargo test --workspace --all-targets --locked` passed with
  `TMPDIR=/var/tmp` (ext4 relatime; on `/tmp` tmpfs the pre-existing store
  atime flake from #358 reproduces until #358 merges); the feature-gated
  simulated-clock command passed with 2 tests. The base branch has no direct
  libc dependency; if #358 merges first, Cargo.lock must record that edge.
- 2026-12-30: Final-head CI run 52755133527 passed at c51d564: Agent contract
  self-tests, Agent plan integrity, Classify affected integration tests, M2/M3
  source package validation, Rust quality, Rust tests and CLI smoke, Sway
  headless visual E2E, Noctalia v5.2.1 + Sway dual-render E2E, Platform tests
  (macos-latest, windows-latest). Plan archived in the implementation PR after
  required checks passed.

## Deviations and discoveries

- `tests/rotation_simulated_clock_cli.rs` is compiled only with feature
  `test-clock` and target Linux; CI runs it explicitly at `ci.yml:234`, but the
  required offline commands in `docs/agents/testing.md` omitted it.

## Resume from here

No further implementation action: PR #360 final-head CI passed at c51d564 and
the plan is archived. The completion commit only moves this plan to
`docs/exec-plans/completed/` and updates its Completion evidence; if #358
merges first, regenerate Cargo.lock for the direct libc edge before merging.

## Completion

Final commit: c51d5640872f67410563813bf9b868b2b3d7e197
CI run: https://github.com/pkking/ezwallpaper/actions/runs/52755133527
E2E artifact: not applicable (build maintenance; Sway headless visual E2E and Noctalia v5.2.1 + Sway dual-render E2E jobs passed)
Remaining unassessed items: No physical or compositor evidence applies; external pinned wpaperd and Noctalia source builds keep their own independent locked recipes
