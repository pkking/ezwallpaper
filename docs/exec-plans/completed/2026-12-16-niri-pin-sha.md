# Pin the experimental niri commit by SHA instead of a branch

Issue: #343
Status: COMPLETED
Owner: agent
Started: 2026-12-16
Last checkpoint: 2026-12-18

## Objective

Make the native dual-render E2E check out the exact experimental niri commit it
already demands, so an upstream branch force-push cannot break the gate.

## Goal alignment

Epic: #60
Goal: G-02
Contribution type: MAINTENANCE
Gap: The G-02 E2E gate failed before any test ran because it followed `wip/virtual-outputs`, which the fork pointed at 48d5da26 instead of the required 7fd585dd. PR #344 closed that gap and merged as ed64a30, but this plan stayed in active/ with a stale resume action and Issue #343 stayed open.
Acceptance criterion: The checkout step fetches 7fd585dd by SHA and the E2E job reaches its test steps again; the contract test rejects the branch form.
Before: At 41e2362 the job clones the branch, then greps HEAD against 7fd585dd, so every PR fails at that step.
After: The job initialises a repo, fetches the pinned SHA with depth 1, checks it out and still asserts the HEAD equals 7fd585dd. Observed in CI at PR head 1887ff0 and at the master merge ed64a30.
Evidence plan: Local contract tests; CI at the PR head showing the E2E job passing its checkout step and exercising the native evidence again.
Priority rationale: The E2E gate is shared evidence for G-01/G-02 and was red for all PRs, blocking verification of unrelated work.
Remaining unassessed: Whether the underlying virtual-output evidence still holds on the new upstream code; this plan only restores the gate to the previously validated commit. The job verifies virtual outputs only: released niri, physical displays, hotplug, lockscreen and GPU/4K are not verified by it.

## Non-goals

No upgrade to the new upstream commit, no change to Noctalia pinning, no new
E2E coverage and no relaxation of the SHA assertion.

## Must-read context

.github/workflows/ci.yml (noctalia-sway-visual-e2e job); tests/test_ci_native_cache.py;
docs/agents/testing.md.

## Current facts

- Repository/head SHA: 41e2362 on master when the plan started; b2a8c70 when it was completed.
- The fork `willybarret/niri` branch `wip/virtual-outputs` is at 48d5da26e426fc5068bcaba15e8167cdf5407b46.
- The pinned commit 7fd585dd44ed67644977dd9561bb6e8b3837f8f7 is still served by GitHub in both the fork and niri-wm/niri; a local `git fetch --depth 1 origin <sha>` succeeded.
- Supported platforms vs unassessed: Linux CI only; no hardware evidence involved.
- CI checks actually observed: PR #344 head 1887ff0, run 49851852704, all ten jobs success; master push ed64a30, run 49856506266, nine jobs success and the PR-only `Agent plan integrity` skipped.
- The fork branch was still at 48d5da26 on 2026-12-18 (`git ls-remote`), so a branch-following checkout would still miss the required commit.

## Constraints and invariants

Keep the independent checkout and SHA assertion mandatory on both cache hit and
cold build. Do not trust the branch name. No network at test time; only the CI
job fetches.

## Acceptance criteria

- [x] The workflow fetches the pinned commit by SHA with depth 1.
- [x] The branch-name clone form is gone and a contract test forbids it.
- [x] The HEAD assertion against 7fd585dd remains.
- [x] Required CI and the E2E job pass at the PR head: run 49851852704 at 1887ff0.

## Implementation slices

- [x] 1. Replace the branch clone with init + fetch + checkout.
- [x] 2. Update the contract test for the new shape.
- [x] 3. Verify the E2E job at the PR head.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Contract tests | `python3 -m unittest discover -s tests -p 'test_ci_native_cache.py'` | 45 tests OK | pass locally at 41e2362 and at b2a8c70 (2026-12-18) |
| Required CI | `Agent plan integrity`, `Agent contract self-tests`, `Rust quality`, `Rust tests and CLI smoke` | success | success at PR head 1887ff0 (run 49851852704) and at master merge ed64a30 (run 49856506266; the PR-only integrity job is skipped on push) |
| Native E2E | `Noctalia v5.2.1 + Sway dual-render E2E` | checkout passes, job runs | success at 1887ff0 (job 153613091126) and ed64a30 (job 153629724576): pinned SHA fetched and asserted, niri 26.04 (7fd585dd) built from source, dual-output framebuffer verdict PASS |

## Decision gates

None.

## Evidence log

- 2026-12-16: `git ls-remote` shows the fork branch at 48d5da26; GitHub still serves 7fd585dd; local shallow fetch of that SHA returned it exactly.
- 2026-12-16: patched ci.yml and tests/test_ci_native_cache.py; the modified test asserts the fetch and forbids `--branch wip/virtual-outputs`; 45 tests pass.
- 2026-12-18: PR #344 (head 1887ff0f3a9a7c3b11679092668ae1f547944a43) merged as ed64a3034bcf4ac35a5e24504c873c0f8e80e0a8 at 2026-12-16T17:14:32Z without completing this plan. The plan stayed in active/ with Status IMPLEMENTING and a resume action that reopened work already merged.
- 2026-12-18: run 49851852704 (`pull_request`, head 1887ff0) is success for all ten jobs. In E2E job 153613091126 the checkout step logged `* branch 7fd585dd44ed67644977dd9561bb6e8b3837f8f7 -> FETCH_HEAD`, `rev-parse HEAD` printed `7fd585dd44ed67644977dd9561bb6e8b3837f8f7` and the `grep -Fx` assertion passed. The job then logged `niri native cache MISS; compiled pinned source` and `niri 26.04 (7fd585dd44ed67644977dd9561bb6e8b3837f8f7)`, and the framebuffer step printed a verdict with `"status": "PASS"` and `"compositor": "niri PR #3800 experimental headless virtual outputs"`. The same verdict sets `released_niri_verified`, `physical_displays_verified`, `hotplug_verified`, `lockscreen_verified` and `gpu_4k_verified` to `false`.
- 2026-12-18: master push run 49856506266 (head ed64a30) is success. Its E2E job 153629724576 fetched 7fd585dd by SHA, compiled it (cache MISS) and printed the same PASS verdict, then ran the trusted-master cache save steps. Artifact `experimental-niri-pr3800-native-noctalia-dual-evidence` exists for both runs (ids 17024604867 and 17028489636) and is not expired.
- 2026-12-18: at b2a8c70 the checkout step is `.github/workflows/ci.yml:691-709` and the contract test is `test_niri_warm_cache_requires_independent_pinned_checkout` in `tests/test_ci_native_cache.py:388-414`; `python3 -m unittest discover -s tests -p 'test_ci_native_cache.py'` ran 45 tests OK. `git ls-remote` still shows the fork branch at 48d5da26, so the SHA pin remains necessary.
- 2026-12-18: offline gates at 55027c14c5c64e53436327c7faeb93b7ab781c5a (docs-only; code tree identical to b2a8c70). `python3 -m unittest discover -s tests -p 'test_agent_plan.py' -v` ran 29 tests OK. `python3 scripts/validate_agent_plan.py`, run with a local `pull_request` event, base b2a8c70 and a GitHub token passed through the environment, printed `PLAN INTEGRITY OK: Issue #343 -> docs/exec-plans/completed/2026-12-16-niri-pin-sha.md (completed)`. `cargo fmt --all -- --check` exited 0. `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used` exited 0. `cargo test --workspace --all-targets --verbose` passed 122 + 0 + 6 + 100 tests with 0 failures. `cargo run -- --help`, `cargo run -- --version` (`ezwallpaper 0.3.0`) and `cargo run -- doctor` exited 0; `doctor` reported `verified_desktop_change: false`.

## Deviations and discoveries

- 2026-12-16: a full local `python3 -m unittest discover -s tests` reported 21 failures in desktop adapter contract tests. They failed identically on clean master 41e2362, so they were pre-existing and unrelated to this change.

- 2026-12-18: PR #344 merged before the inline plan-completion rule (#349, merged 2026-12-18 as 9e90494) existed, so this plan is completed in a follow-up completion PR, which `docs/agents/workflow.md` still allows for that case.

- 2026-12-18: `~/.cargo` is read-only on this machine, so Cargo ran with `CARGO_HOME` pointing at a copy of the registry inside the ignored `target/` directory. No `Cargo.lock` is committed, so the local dependency versions come from the configured sparse mirror and may differ from CI.
- 2026-12-18: with the CLI built, a full `python3 -m unittest discover -s tests` ran 369 tests with 2 failures, both in `tests/test_adapter_boundaries.py` (`test_controller_contains_no_concrete_desktop_protocol` and `test_protocol_and_registry_are_isolated`). That file is not selected by `.github/workflows/ci.yml`, and its source-text assertions are unrelated to this plan. They fail on the unchanged master code and were left alone.

## Resume from here

Merge this completion PR. Its body carries `Closes #343`, so the merge closes
Issue #343. The head carrying this completion change must still pass the
required checks before merge. Blocker: none.

## Completion

Final commit: 1887ff0f3a9a7c3b11679092668ae1f547944a43 (verified PR head of #344, squash-merged as ed64a3034bcf4ac35a5e24504c873c0f8e80e0a8; this completion change is docs-only)
CI run: https://github.com/pkking/ezwallpaper/actions/runs/49851852704 (success at 1887ff0); master push https://github.com/pkking/ezwallpaper/actions/runs/49856506266 (success at ed64a30)
E2E artifact: `experimental-niri-pr3800-native-noctalia-dual-evidence`, id 17024604867 from run 49851852704 and id 17028489636 from run 49856506266
Remaining unassessed items: released niri, physical displays, connector hotplug/HPD, lockscreen and GPU/4K, which the verdict JSON marks unverified; the newer fork head 48d5da26, which was never built or tested; whether later PRs hit the niri cache saved on master, which is a G-05 measurement
