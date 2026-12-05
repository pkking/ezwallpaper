# Executable evidence documents for execution plans (showboat pilot)

Issue: #337
Status: COMPLETED
Owner: agent
Started: 2026-12-02
Last checkpoint: 2026-12-05

## Objective

Make offline, deterministic verification evidence in execution plans
re-executable and diffable by any reviewer or CI run, so that a recorded
command output in an evidence document is a reproducible FACT rather than a
self-declared one. The plan file remains the validated/linked unit; an
evidence document is an optional companion artifact.

## Goal alignment

Epic: #60
Goal: G-00
Contribution type: MAINTENANCE
Gap: Plan integrity CI proves declarations exist but cannot falsify author-written Evidence log lines; a fabricated "all pass" line is indistinguishable from a true one in the reviewed diff.
Acceptance criterion: A tampered recorded output in a docs/exec-plans/evidence document makes the advisory CI job fail with a diff, and an untampered document verifies with exit 0 at the PR head SHA.
Before: At 7b3999c78e7dead3b8dc2fb2e194891b5d607e17 the Evidence log and Verification matrix of every plan are prose; validate_agent_plan.py only rejects placeholder labels such as pending/tbd/todo.
After: A PR may attach a docs/exec-plans/evidence document whose code blocks are re-executed by an advisory CI job; a mismatched recorded output fails that job, and the plan's Verification matrix links the document.
Evidence plan: scripts/validate_agent_plan.py self-tests stay green; new unittest for the evidence-path allowlist; one pilot evidence document verified locally and in CI at the PR head SHA; negative test (tampered output) must fail verify.
Priority rationale: G-01 and G-02 are PHYSICAL_VERIFIED within their accepted M3 scope and G-05 is support work; this governance gap G-00 itself names as open, is opt-in, reversible, touches no product code and adds no required check in the pilot.
Remaining unassessed: Whether the pilot format is adopted by future PRs; tamper resistance against a PR editing its own workflow (unchanged trust boundary); any evidence that is non-deterministic, networked or hardware-bound is out of scope by design.

## Non-goals

No change to the four required status checks or the administrator Ruleset in
this pilot. No replacement of CI run URLs, goal-gate state vocabulary or
physical evidence channels. No in-house doctest runner. No evidence document
for network, desktop, compositor or hardware outcomes. No change to
validate_agent_plan.py's required sections.

## Must-read context

AGENTS.md; docs/agents/workflow.md; docs/agents/testing.md;
docs/agents/github-merge-gates.md; docs/adr/0012-executable-evidence-documents.md
(this decision); scripts/validate_agent_plan.py; tests/test_agent_plan.py;
.github/workflows/ci.yml; https://github.com/simonw/showboat README.

## Current facts

- Repository/head SHA: 7b3999c78e7dead3b8dc2fb2e194891b5d607e17 (clean master
  apart from this draft pair).
- CI checks actually observed: `Agent plan integrity` and `Agent contract
  self-tests` completed/success on the head SHAs of merged #329-#334 (GitHub
  check-runs API, 2026-12-02); 29 validator self-tests pass locally in 0.019s.
- Supported platforms vs unassessed: showboat ships Go binaries and PyPI
  wheels; Linux CI compatibility UNASSESSED until the pinned wheel is
  installed in a workflow run.
- Existing behavior and limitations: validator is structural by design;
  `showboat pop` permits curation, so verify proves "what is shown
  reproduces", not "nothing was hidden".

## Constraints and invariants

Every exec block is offline, deterministic and credential-free (inherits
AGENTS.md CI safety). The new job is advisory, paths-filtered and read-only.
The tool is pinned to an exact release; floating tags are forbidden. Evidence
documents never elevate an UNASSESSED claim. Security note: `showboat verify`
executes code blocks authored by the PR; it runs only under the existing
read-only `pull_request` trigger with the same trust boundary as the current
Rust/Python CI, and never under `pull_request_target`.

## Acceptance criteria

- [x] ADR 0012 approved by the human maintainer (dependency/toolchain decision).
- [x] A real open Issue replaces #TBD in the ADR, this plan and the PR (Issue #337).
- [x] Workflow `.github/workflows/evidence.yml` runs `showboat verify` on
      changed evidence documents with an exact pinned version (run 46931272007).
- [x] One pilot evidence document for an existing offline check verifies
      locally and at head 683a9a1 in CI (run 46931272007, job 143640260958).
- [x] Negative test: tampering a recorded output makes `showboat verify` exit
      non-zero (local probe and local replay of the workflow step logic).
- [x] Validator self-tests and all four required checks pass at final head
      ebd4cf0337e78d3f8ebc611d1b37d4f64dbce0a3 (run 47537123637).
- [x] Ruleset promotion explicitly deferred to a later human decision (ADR 0012, item 8).

## Implementation slices

- [x] 1. Create Issue #337; replace #TBD; ADR 0012 approved (option A, 2026-12-02).
- [x] 2. Added pinned install step and `.github/workflows/evidence.yml`
      (paths-filtered, read-only, advisory).
- [x] 3. Pilot evidence document authored (positive self-test block with time
      normalized to `<time>`; negative block asserts a metadata-less PR body is
      rejected); local verify exit 0.
- [x] 4. Negative tamper test recorded in Evidence log (exit 1, diff).
- [x] 5. Pilot document linked from the Verification matrix;
      docs/agents/workflow.md updated with the opt-in format and scope limits.
- [x] 6. PR #338 opened with Goal G-00 / MAINTENANCE (head be0f75f, then 27c232f).
- [x] 7. Required checks and Executable evidence verify obtained at final head
      ebd4cf03 (runs 47537123637 and 47537123630); URLs recorded.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Plan integrity | CI `Agent plan integrity` | success at PR head | success at ebd4cf03 (run 47537123637) |
| Validator self-tests | `python3 -m unittest discover -s tests -p 'test_agent_plan.py'` | 29 tests OK | OK (local and CI) |
| Evidence verify (positive) | `showboat verify docs/exec-plans/evidence/2026-12-02-executable-evidence-pilot.md` | exit 0, no diff | success at ebd4cf03 (run 47537123630) |
| Evidence verify (negative) | edit one recorded output line, re-run verify | exit 1 with expected/actual diff | local exit 1 (probe and step-logic replay) |
| Diagram sync | `Architecture diagram: unchanged - <reason>` + ADR `Diagram impact: none - <reason>` | validator `_specific_reason` passes | success (CI Agent plan integrity at ebd4cf03) |
| Required checks | Rust quality; Rust tests and CLI smoke | success at PR head | success at ebd4cf03 (run 47537123637) |

## Decision gates

Human decision required (AGENTS.md: new dependency/toolchain strategy):
approve or reject adopting showboat as an opt-in evidence format. Options:
(A) approve pilot as drafted; (B) reject and keep prose evidence logs;
(C) defer pending a different tool. Recommendation: A, because it is opt-in,
advisory and reversible. Consequence of rejection: no change; the
declared-vs-truth gap stays a documented limitation.

## Evidence log

- 2026-12-02: 7b3999c78e7dead3b8dc2fb2e194891b5d607e17 / local
  `python3 -m unittest discover -s tests -p 'test_agent_plan.py'` -> Ran 29
  tests in 0.019s OK.
- 2026-12-02: GitHub check-runs API for head SHAs of merged #329, #330, #331,
  #333, #334 -> `Agent plan integrity` and `Agent contract self-tests`
  completed/success each.
- 2026-12-02: showboat README (fetched) -> `verify` re-runs every code block
  and exits 1 on any output diff; `pop` removes the most recent entry.
- 2026-12-02: local probe, `uv run --no-project --with showboat==0.6.1 showboat`,
  PyPI latest 0.6.1 (uploaded 2026-02-23, manylinux_2_17_x86_64 wheel) ->
  `--version` prints 0.6.1; clean `verify` exit 0; after editing the recorded
  output line, `verify` exit 1 with `block 1: expected: hello tampered /
  actual: hello`.
- 2026-12-02: pilot evidence document
  docs/exec-plans/evidence/2026-12-02-executable-evidence-pilot.md -> two exec
  blocks (validator self-tests normalized; negative metadata rejection); local
  `showboat verify` exit 0. Determinism note: the raw `Ran N tests in X.XXXs`
  line is normalized with `sed` to `in <time>s` because the duration varies.
- 2026-12-02: push via HTTPS with `gh auth git-credential` after the maintainer
  added the `workflow` scope (SSH was rejected by the sandbox; the first HTTPS
  push was rejected for missing `workflow` scope). PR #338 opened at head
  be0f75f56ce015967f3d51cc96046e83adb48b8c; empty commit 27c232f pushed to
  re-emit `pull_request`.
- 2026-12-02: `gh api .../actions/runs?head_sha=<both heads>` -> 0 runs for
  each. Actions permissions enabled, workflows active, PR not cross-repository.
  https://www.githubstatus.com/api/v2/components.json -> Actions
  `major_outage`, Webhooks `degraded_performance`. Evidence for the final head
  is therefore UNASSESSED; status set to BLOCKED_EVIDENCE, not COMPLETED.
- 2026-12-05: Actions recovered (githubstatus: Actions operational).
  https://github.com/pkking/ezwallpaper/actions/runs/46931271971 (CI) and
  https://github.com/pkking/ezwallpaper/actions/runs/46931272007 (Executable
  evidence) both completed/success at 683a9a1. Four required checks success;
  advisory job installed showboat-0.6.1 and ran `showboat verify` on one
  document. Observation: the verify group was empty because showboat prints
  nothing on success; a local marker test confirmed verify re-executes blocks
  (0 bytes stdout, marker file created). The job now logs the block count and
  exit code so an empty log can no longer be mistaken for a skipped run.
- 2026-12-05: documentation revision 71734aac5fbbce0dee397902dbac379d4cdd6d3f
  recorded the verify honesty limitation and the surveyed alternatives;
  https://github.com/pkking/ezwallpaper/actions/runs/47549921325 (CI) and
  https://github.com/pkking/ezwallpaper/actions/runs/47549921322 (Executable
  evidence) success. Merged as 8d54172 by squash; plan archived.
- 2026-12-05: final head ebd4cf0337e78d3f8ebc611d1b37d4f64dbce0a3 (logging fix).
  https://github.com/pkking/ezwallpaper/actions/runs/47537123637 (CI) and
  https://github.com/pkking/ezwallpaper/actions/runs/47537123630 (Executable
  evidence) completed/success. Required checks success; advisory log shows
  `verify OK: ... (2 blocks re-executed, exit 0)`. Status READY_FOR_REVIEW.
- 2026-12-02: maintainer decision -> option A (approve opt-in pilot) recorded in
  Issue #337; ADR 0012 Status set to Accepted.

## Deviations and discoveries

The ADR was drafted before Issue #337 existed; the placeholder was replaced
in slice 1. The sandbox blocks `uvx` (read-only tools dir), so local probes use
`uv run --no-project --with` with UV_CACHE_DIR inside the workspace; CI uses
plain `pip install showboat==0.6.1`. showboat Linux CI behaviour is unverified
until slice 2 records the installed version in a workflow run.

## Resume from here

A maintainer reviews and merges PR #338 at head
ebd4cf0337e78d3f8ebc611d1b37d4f64dbce0a3, where mergeState is CLEAN and all
checks pass. After merge, archive this plan to completed/ in a MAINTENANCE PR
and close Issue #337 only after that PR merges. Blocker: none.

## Completion

Final commit: 8d54172 (squash merge of PR #338; verified head 71734aac5fbbce0dee397902dbac379d4cdd6d3f)
CI run: https://github.com/pkking/ezwallpaper/actions/runs/47549921325 (CI) and https://github.com/pkking/ezwallpaper/actions/runs/47549921322 (Executable evidence), both success at 71734aa
E2E artifact: not applicable (governance-only change; no desktop or CLI behaviour)
Remaining unassessed items: adoption by future PRs; Ruleset promotion of the advisory job remains a separate human decision; tamper resistance against a PR that edits both a command and its output is documented as an accepted limitation in ADR 0012
