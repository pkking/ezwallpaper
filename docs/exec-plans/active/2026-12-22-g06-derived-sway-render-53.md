# 2026-12-22-g06-derived-sway-render-53: G-06 derived 4K/portrait assets rendered on an isolated compositor

Issue: #53
Status: IMPLEMENTING
Owner: agent
Started: 2026-12-22
Last checkpoint: 2026-12-22

## Objective

Produce the named next G-06 acceptance evidence with one end-to-end journey in
the repository's isolated headless Sway CI job: a synthetic local pool is
filtered by per-output decoded pixel floors through the real `ezwallpaper
rotate next --dry-run --json`, each selected candidate is derived to the exact
pixel size of its output through the real `ezwallpaper derive`, the real CLI
applies the derived file (`ezwallpaper apply`, real swaybg) on a virtual Sway
output of exactly that mode, and the compositor framebuffer read back with grim
shows the derived geometry (centre crop / scaled crop), not the source
stretched to the output.

## Goal alignment

Epic: #60
Goal: G-06
Contribution type: USER_JOURNEY
Gap: The G-06 row of docs/agents/goal-gates.md at 1d10ad8 names "Render a derived 4K/portrait asset on an isolated compositor or physical output" as the next acceptance step. No test does this: `tests/e2e/sway/run.py` and `dual.py` render 320x240 solid-colour fixtures that are never selected or derived, and the derived-file journey of PR #353 stops before any compositor (docs/agents/testing.md: "It does not show a compositor or a physical display rendering the asset").
Acceptance criterion: In the CI `Sway headless visual E2E` job, for a 3840x2160 output and a 1080x1920 portrait output, the real CLI selects only a floor-eligible file, derives it to exactly that size, applies the derived file on an isolated virtual Sway output of that mode, and at least 99% of interior framebuffer samples match the centred-crop model within 4 levels while every band edge sits at its cropped position and not at the position a stretched source would give. The framebuffer returns to the compositor baseline after the wallpaper process stops.
Before: At 1d10ad8 a derived 3840x2160 or 1080x1920 file is verified only by decoding the file (PR #353, run 50463309857). No compositor has been shown to render such a derived asset, and no test distinguishes a cropped derivative from the source stretched onto the output.
After: Every PR and master push renders the CLI-derived 3840x2160 and 1080x1920 assets on isolated 3840x2160 and 1080x1920 virtual Sway outputs, reads the framebuffer back with grim and fails when the pixels are not the derived geometry. A verdict JSON and PNG screenshots are uploaded as CI artifacts.
Evidence plan: `python3 -m unittest discover -s tests -p 'test_sway_g06_helpers.py' -v` proves the framebuffer checker offline, including rejection of stretched, shifted and mis-coloured frames. `tests/e2e/sway/g06_derived_render.py` runs the journey in the `Sway headless visual E2E` job; its job log and the `sway-headless-visual-e2e` artifact at the PR head are the evidence. Record the run URL below.
Priority rationale: P0 G-01 needs a real 24-hour niri session and P0 G-02 needs physical connector unplug/HPD; neither can be produced here without a live session, so both are BLOCKED_EVIDENCE. P1 G-03 needs real lockscreen/SDDM/Plymouth sessions and a privileged root-owned importer, which is a human decision (BLOCKED_EVIDENCE / BLOCKED_DECISION). G-04 is P2 and G-05 is support work. G-06 is therefore the highest-priority gate whose next step this machine's CI can evidence honestly, and after #353's derived-file evidence the catalog asks for rendering rather than another file-level test.
Remaining unassessed: niri or Noctalia rendering a derived asset, physical 4K/portrait monitors, GPU rendering, live providers, EXIF-rotated/JPEG/WebP sources through this journey, derivative cache keys, and Windows/macOS (the job runs on Ubuntu 24.04 with the pixman software renderer).

## Non-goals

- No change to CLI flags, defaults, Core/CLI boundaries, store behavior, rotation state or production desktop side effects. No Rust change.
- No niri/Noctalia, GPU, physical monitor or 4K-hardware claim: a virtual pixman Sway output is not a display.
- No network access, provider call, token or live download.
- No change to `docs/agents/**`: the G-06 evidence row and testing.md stay for a maintainer-reviewed change, and this slice does not promote any goal-gate state.
- No EXIF/JPEG/WebP fixtures, derivative cache keys or new dependencies (Python standard library only).

## Must-read context

- `tests/e2e/sway/run.py`: isolated single-output Sway harness, `apply_wallpaper`, `wait_for_sway`, `parse_ppm`, `stop_group`.
- `tests/e2e/sway/dual.py`: custom output modes through a Sway config and `swaymsg -t get_outputs` topology checks.
- `tests/e2e/sway/sway.conf`, `sway-dual.conf`: `output HEADLESS-n resolution WxH` on headless outputs.
- `tests/test_g06_pool_derivation_cli.py` and `docs/exec-plans/completed/2026-12-19-g06-offline-derived-pixels-53.md`: the derived-file journey this slice continues.
- `src/backend/swaybg.rs`: the one-shot launcher runs `swaybg -i <path>` with no mode argument (swaybg default `stretch`), so an asset that is already the output size is drawn 1:1.
- `src/main.rs` (`Apply`, `Derive`, `Rotate Next`), `src/rotation_cli.rs` (`selected_candidates`, dry-run), `src/setter.rs` (`doctor` adapter report).
- `.github/workflows/ci.yml`: `Sway headless visual E2E` job and the `change-scope` classifier.
- `docs/agents/goal-gates.md`, `docs/agents/testing.md`.

## Current facts

- Repository/head SHA: `1d10ad886ce9760a5f9d708c45355c479f779436` (origin/master after the 2026-12-22 fetch; the owner's checkout stays at b2a8c70 and is not modified).
- CI checks actually observed: master CI run [50847793880](https://github.com/pkking/ezwallpaper/actions/runs/50847793880) at 1d10ad8 concluded `success`. Open PR #355 changes `AGENTS.md` and `docs/agents/**`, so it is outside the automation merge path and stays open for the maintainer.
- Gate triage on this machine (2026-12-22): G-01 next step needs a real scheduled niri session (24h soak NOT TESTED) -> BLOCKED_EVIDENCE. G-02 next step needs opt-in physical reconnect/HPD -> BLOCKED_EVIDENCE. G-03 next step needs same-epoch desktop/lockscreen/SDDM sessions and a root-owned importer -> BLOCKED_EVIDENCE / BLOCKED_DECISION. G-04 is P2. G-05 is support work. G-06 next step is an isolated compositor render -> executable in CI.
- More than 90 older plans under `docs/exec-plans/active/` still say "inspect PR CI and merge" for PRs that are no longer open, or wait for a maintainer decision. None has a resume step this run can execute; they are archival work (MAINTENANCE) and are untouched.
- Existing behavior and limitations (FACT from source at 1d10ad8): `ezwallpaper apply <file>` selects the swaybg adapter for a Wayland `XDG_CURRENT_DESKTOP=sway` session when `swaybg` is on PATH, spawns `swaybg -i <file>`, reports `LaunchedUnverified` and warns that the desktop application cannot be independently verified. `tests/e2e/sway/run.py` already proves that path at 320x240 with solid fixtures. `rotate next --dry-run --json` reports `decision`, `path` and `content_id` per output without state, and `derive --fit cover` centre-crops after a uniform scale (PR #353).
- swaybg, sway and grim are not installed on this machine, which runs a live niri Wayland session. The compositor half of the journey therefore runs only in CI; the framebuffer checker, the fixture model and the offline CLI half (selection and derivation) run locally.
- Supported platforms vs unassessed: the journey is a Python test harness around the Linux CLI; it proves nothing about Windows or macOS.

## Constraints and invariants

- Core stays headless; nothing here changes Rust code. The journey calls the CLI only as a subprocess.
- Selection uses only `rotate next --dry-run` with an explicit `--state` path and an environment without desktop variables; `derive` and the pool live in a temporary directory. Sources stay byte-identical.
- The compositor is private: its own `XDG_RUNTIME_DIR`, HOME and XDG directories, `WLR_BACKENDS=headless`, no inherited `WAYLAND_DISPLAY`, `SWAYSOCK` or `DISPLAY`. The test never connects to an ambient session and never changes a user's wallpaper.
- Only the derived file is ever applied. The journey applies nothing without a running isolated compositor it started itself.
- A frame that is wrong, missing, mis-sized or not the derived geometry fails the job; no retry turns a mismatch into a pass.

## Acceptance criteria

- [x] Journey: for profile outputs with floors 3840x2160 (landscape) and 1080x1920 (portrait), `rotate next --dry-run --json` selects the floor-eligible file of each pool, never the undersized or corrupt decoy, and reports its SHA-256 content ID; `derive --fit cover --format png` reports the output size and the source content ID.
- [ ] Render: `ezwallpaper apply` of each derived file on an isolated headless Sway output of exactly 3840x2160 or 1080x1920 is followed by a grim framebuffer of that size in which at least 99% of interior samples are within 4 levels of the centred-crop model and each band edge is within 1 px (unscaled crop) or 4 px (0.75x downscale) of its derived position.
- [x] Discrimination: the checker rejects, offline, a frame that shows the source stretched to the output, a left- or top-aligned crop, a wrong band colour, a wrong framebuffer size and a frame with only a few matching pixels.
- [ ] Restoration: after the wallpaper process stops, each output shows the captured compositor baseline again.
- [ ] CI: the helper test and the journey both run in `Sway headless visual E2E`, with the journey's verdict and screenshots under `artifacts/sway-g06-e2e/` uploaded by the existing artifact step.
- [ ] Final required CI passed at the PR head, with the journey's job result recorded below.

## Implementation slices

- [x] 1. Add `tests/e2e/sway/g06_derived_render.py`: fixtures with off-centre bands, offline selection and derivation through the real CLI, one isolated Sway per output mode, real `apply`, grim readback and the centred-crop framebuffer check with a verdict JSON.
- [x] 2. Add `tests/test_sway_g06_helpers.py` for the pure checker and topology functions, including the rejection cases.
- [ ] 3. Register both in `.github/workflows/ci.yml` by adding steps and one artifact path only; add the evidence note to `docs/architecture.md`; run the offline commands; record CI evidence.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Framebuffer checker | `python3 -m unittest discover -s tests -p 'test_sway_g06_helpers.py' -v` | accepted model frames pass; stretched, shifted, mis-coloured, mis-sized and sparse frames fail | PASS locally 2026-12-22: 9 tests OK |
| Offline half of the journey | `python3 tests/e2e/sway/g06_derived_render.py --binary target/debug/ezwallpaper --artifact-dir <tmp> --prepare-only` | selects the eligible files and derives 3840x2160 and 1080x1920 assets | PASS locally 2026-12-22: `PREPARED`, exit 0, 6.2 s; derived band edges 512/1408/3072 and 528/1296 equal the model |
| Existing Sway helpers | `python3 -m unittest discover -s tests -p 'test_sway_e2e_helpers.py' -v`; `test_sway_dual_helpers.py`; `test_ci_integration_scope.py`; `test_ci_native_cache.py` | OK after the ci.yml edit | PASS locally 2026-12-22: 4, 4, 6, 45 tests OK; also `test_ci_native_cache_report.py` 15, `test_wpaperd_native_helpers.py` 18 |
| Plan validator self-tests | `python3 -m unittest discover -s tests -p 'test_agent_plan.py' -v` | OK | PASS locally 2026-12-22: 29 tests OK |
| Plan integrity | `python3 scripts/validate_agent_plan.py` with a local `pull_request` event | `PLAN INTEGRITY OK` | PASS locally 2026-12-22: exit 0, `PLAN INTEGRITY OK: Issue #53 -> docs/exec-plans/active/2026-12-22-g06-derived-sway-render-53.md (active)`, including the online open-Issue check |
| Rust quality | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used` | exit 0 (no Rust change) | PASS locally 2026-12-22: exit 0 and exit 0 |
| Rust unit tests | `cargo test --workspace --all-targets --verbose` | all passed (no Rust change) | PASS locally 2026-12-22: exit 0, 228 passed, 0 failed (122 + 0 + 6 + 100) |
| Offline CLI smoke | `cargo run -- --help`; `cargo run -- --version`; `cargo run -- doctor` | exit 0; no wallpaper change | PASS locally 2026-12-22: exit 0 each; `ezwallpaper 0.3.0`; `doctor` printed `verified_desktop_change: false` |
| Compositor half of the journey | `Sway headless visual E2E` job at the PR head | job success; `g06-derived-render-result.json` status PASS for both outputs | pending |

## Decision gates

None. The slice adds a test harness, two CI steps, one artifact path and one documentation note; it changes no CLI default, dependency, on-disk naming, provider boundary or desktop effect.

## Evidence log

- 2026-12-22: `GIT_SSH_COMMAND='ssh -F /dev/null -o BatchMode=yes' git fetch origin` exit 0; origin/master = `1d10ad886ce9760a5f9d708c45355c479f779436` (was b2a8c70 in the owner's checkout).
- 2026-12-22: `gh issue list`, `gh pr list`: 19 open Issues; one open PR, #355 (head `26e4998`), which changes `AGENTS.md`, `docs/agents/auto-merge-policy.md`, `docs/agents/github-merge-gates.md`, `docs/agents/goal-gates.md` and `docs/agents/workflow.md`. Those paths are outside the docs+tests class, so #355 is not eligible for the automation merge and no comment was added.
- 2026-12-22: `gh run list --branch master`: CI run 50847793880 at 1d10ad8 `success`. (Run 50862648112 at the same commit is the separate `OpenWiki documentation` workflow and failed; it is not the CI workflow.)
- 2026-12-22: local debug build of 1d10ad8 plus this slice succeeded (exit 0) with the scratch `CARGO_HOME` described below.
- 2026-12-22: `python3 -m unittest discover -s tests -p 'test_sway_g06_helpers.py' -v` -> 9 tests OK. `test_sway_e2e_helpers.py` 4 OK, `test_sway_dual_helpers.py` 4 OK, `test_ci_integration_scope.py` 6 OK, `test_ci_native_cache.py` 45 OK, `test_ci_native_cache_report.py` 15 OK, `test_wpaperd_native_helpers.py` 18 OK, `test_agent_plan.py` 29 OK, `test_g06_pool_derivation_cli.py` 7 OK in 11.7 s.
- 2026-12-22: `python3 tests/e2e/sway/g06_derived_render.py --binary target/debug/ezwallpaper --artifact-dir <scratch> --prepare-only` -> exit 0, status `PREPARED` in 6.2 s. DP-1 selected `landscape-4096x2160.png` (not the 1920x1080 or corrupt file) and HDMI-A-1 selected `portrait-1440x3200.png` (not the 540x960 or corrupt file); `derive` reported 3840x2160 and 1080x1920 with matching source and derived SHA-256 content IDs.
- 2026-12-22: model check (scratch script, not committed): decoding the two derived files with the independent decoder from `tests/test_g06_pool_derivation_cli.py` and running `frame_report`/`judge` on the decoded pixels gives interior coverage 1.0 (1200 and 1120 samples) and band edges at exactly 512/1408/3072 and 528/1296, equal to the centred-crop model and different from the stretched positions 600/1440/3000 and 614/1229.
- 2026-12-22: `git diff --numstat -- .github/workflows/ci.yml` -> 8 added, 0 deleted; none of the added lines contains a workflow control keyword.
- 2026-12-22: `cargo fmt --all -- --check` exit 0; `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used` exit 0; `cargo test --workspace --all-targets --verbose` exit 0 with 228 passed and 0 failed; `cargo run -- --help`, `cargo run -- --version` (`ezwallpaper 0.3.0`) and `cargo run -- doctor` (`verified_desktop_change: false`) exit 0 each.
- 2026-12-22: `python3 scripts/validate_agent_plan.py` with a local `pull_request` event (base 1d10ad8, the intended PR body and a GitHub token for the open-Issue check) -> first attempt failed only in the network call to the GitHub API (SSL/connection reset); `gh api repos/pkking/ezwallpaper/issues/53` on retry reports the Issue as open, and the validator's second run exited 0 with `PLAN INTEGRITY OK: Issue #53 -> docs/exec-plans/active/2026-12-22-g06-derived-sway-render-53.md (active)`. The token was passed in the environment and not printed.

## Deviations and discoveries

- The sandbox gives each shell command a private `/tmp`, so the scratch Cargo home and all scratch output live under the git-ignored `target/ezw-scratch/` of the worktree. `~/.cargo/registry` is mounted read-only and the repository tracks no `Cargo.lock`, so a plain `cargo build` cannot resolve dependencies; verification used `CARGO_HOME=target/ezw-scratch/cargo-home`, a copy of the owner's Cargo home. Nothing in the repository or in the owner's Cargo home was modified, and the generated untracked `Cargo.lock` is not committed.
- Design correction during implementation: the first landscape fixture put a band edge at the exact centre of the 4096-wide source. A centred crop and a stretched source both keep the centre in place, so that edge could not distinguish them; the journey's own fixture guard (`assert_fixtures_discriminate`) refused it. The edges now sit at 640/1536/3200, which a crop moves to 512/1408/3072 and a stretch to 600/1440/3000.
- sway, swaybg and grim are not installed here, so the compositor half was exercised only for Python control flow with stand-in executables under `target/ezw-scratch/` (never committed). That run reached `PASS` for both outputs and a stand-in reporting a wrong mode failed closed, but it is not rendering evidence and is not recorded as such. The rendering evidence is the CI job below.
- `docs/agents/testing.md` and the G-06 evidence row of `docs/agents/goal-gates.md` are intentionally unchanged: `docs/agents/**` is outside the automation merge path, and an automation-merged test must not promote a gate's evidence state. The evidence note for this slice is in `docs/architecture.md`, this plan and the PR; the maintainer decides any catalog update.

## Resume from here

Run `gh pr checks` for the PR from branch `g06-derived-sway-render-53` and open the `Sway headless visual E2E` job log at its exact head. Expected result: the job passes and `artifacts/sway-g06-e2e/g06-derived-render-result.json` reports `status: PASS` with a render result for DP-1 (3840x2160) and HDMI-A-1 (1080x1920). Blocker: the compositor half runs only in CI because sway is not installed on this machine.

## Completion

Final commit: pending
CI run: pending
E2E artifact: pending
Remaining unassessed items: pending
