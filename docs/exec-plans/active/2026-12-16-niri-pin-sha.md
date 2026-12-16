# Pin the experimental niri commit by SHA instead of a branch

Issue: #343
Status: IMPLEMENTING
Owner: agent
Started: 2026-12-16
Last checkpoint: 2026-12-16

## Objective

Make the native dual-render E2E check out the exact experimental niri commit it
already demands, so an upstream branch force-push cannot break the gate.

## Goal alignment

Epic: #60
Goal: G-02
Contribution type: MAINTENANCE
Gap: The G-02 E2E gate fails before any test runs because it follows `wip/virtual-outputs`, which the fork now points at 48d5da26 instead of the required 7fd585dd.
Acceptance criterion: The checkout step fetches 7fd585dd by SHA and the E2E job reaches its test steps again; the contract test rejects the branch form.
Before: At 41e2362 the job clones the branch, then greps HEAD against 7fd585dd, so every PR fails at that step.
After: The job initialises a repo, fetches the pinned SHA with depth 1, checks it out and still asserts the HEAD equals 7fd585dd.
Evidence plan: Local contract tests; CI at the PR head showing the E2E job passing its checkout step and exercising the native evidence again.
Priority rationale: The E2E gate is shared evidence for G-01/G-02 and is currently red for all PRs, blocking verification of unrelated work.
Remaining unassessed: Whether the underlying virtual-output evidence still holds on the new upstream code; this PR only restores the gate to the previously validated commit.

## Non-goals

No upgrade to the new upstream commit, no change to Noctalia pinning, no new
E2E coverage and no relaxation of the SHA assertion.

## Must-read context

.github/workflows/ci.yml (noctalia-sway-visual-e2e job); tests/test_ci_native_cache.py;
docs/agents/testing.md.

## Current facts

- Repository/head SHA: 41e2362 on master.
- The fork `willybarret/niri` branch `wip/virtual-outputs` is at 48d5da26e426fc5068bcaba15e8167cdf5407b46.
- The pinned commit 7fd585dd44ed67644977dd9561bb6e8b3837f8f7 is still served by GitHub in both the fork and niri-wm/niri; a local `git fetch --depth 1 origin <sha>` succeeded.
- Supported platforms vs unassessed: Linux CI only; no hardware evidence involved.

## Constraints and invariants

Keep the independent checkout and SHA assertion mandatory on both cache hit and
cold build. Do not trust the branch name. No network at test time; only the CI
job fetches.

## Acceptance criteria

- [x] The workflow fetches the pinned commit by SHA with depth 1.
- [x] The branch-name clone form is gone and a contract test forbids it.
- [x] The HEAD assertion against 7fd585dd remains.
- [ ] Required CI and the E2E job pass at the PR head.

## Implementation slices

- [x] 1. Replace the branch clone with init + fetch + checkout.
- [x] 2. Update the contract test for the new shape.
- [ ] 3. Verify the E2E job at the PR head.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Contract tests | `python3 -m unittest discover -s tests -p 'test_ci_native_cache.py'` | 45 tests OK | pass locally |
| Required CI | `Agent plan integrity`, `Agent contract self-tests`, `Rust quality`, `Rust tests and CLI smoke` | success | pending |
| Native E2E | `Noctalia v5.2.1 + Sway dual-render E2E` | checkout passes, job runs | pending |

## Decision gates

None.

## Evidence log

- 2026-12-16: `git ls-remote` shows the fork branch at 48d5da26; GitHub still serves 7fd585dd; local shallow fetch of that SHA returned it exactly.
- 2026-12-16: patched ci.yml and tests/test_ci_native_cache.py; the modified test asserts the fetch and forbids `--branch wip/virtual-outputs`; 45 tests pass.

## Deviations and discoveries

A full local `python3 -m unittest discover -s tests` reports 21 failures in
desktop adapter contract tests. They fail identically on clean master 41e2362,
so they are pre-existing and unrelated to this change.

## Resume from here

Push the branch, open the PR and run `gh pr checks` at its head. Then merge,
and merge master into PR #342 so its E2E job picks up the fixed checkout.
Blocker: none.

## Completion

Final commit: pending
CI run: pending
E2E artifact: pending
Remaining unassessed items: pending
