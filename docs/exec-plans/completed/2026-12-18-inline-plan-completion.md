# Complete the plan in its implementation PR

Issue: #349
Status: COMPLETED
Owner: agent
Started: 2026-12-18
Last checkpoint: 2026-12-18

## Objective

Remove the separate completion/archive PR per task by allowing the
implementation PR to complete its own plan once its required checks pass.

## Goal alignment

Epic: #60
Goal: G-00
Contribution type: MAINTENANCE
Gap: AGENTS.md and workflow.md force a second bookkeeping PR for every task; that PR adds no evidence and doubles review and CI cycles.
Acceptance criterion: The written rules allow the implementation PR to move its plan to completed/ and fill Completion after its required checks pass, with `Closes #N` closing the Issue on merge; the validator and its self-tests remain unchanged and green.
Before: At bd4eb33 AGENTS.md step 8 and workflow.md require a follow-up completion PR and close the Issue only after that PR merges.
After: The rules recommend completing the plan in the implementation PR as a final commit whose head must still pass the required checks; a completion-only PR remains allowed for the interrupted case.
Evidence plan: Documentation-only edit; local validator self-tests; required CI at the PR head.
Priority rationale: G-00 is open; this removes recurring friction from every future task without touching product code or weakening any evidence rule.
Remaining unassessed: Whether reviewers enforce `Closes #N`; the fallback completion-PR path is kept.

## Non-goals

No validator change, no new workflow, no change to required checks or the
Ruleset, no change to evidence requirements, and no bulk re-archiving of
existing plans.

## Must-read context

AGENTS.md; docs/agents/workflow.md; docs/exec-plans/TEMPLATE.md;
docs/agents/goal-gates.md; .github/PULL_REQUEST_TEMPLATE.md;
scripts/validate_agent_plan.py; tests/test_agent_plan.py.

## Current facts

- Repository/head SHA: bd4eb33.
- `validate_plan` already accepts a completed plan in any PR and requires the
  PR to edit its linked plan; no code change is needed for the new flow.
- Files referencing the old rule: AGENTS.md:29, docs/agents/workflow.md:27 and
  57-58, docs/exec-plans/TEMPLATE.md:86, docs/agents/goal-gates.md:34,
  .github/PULL_REQUEST_TEMPLATE.md.
- Supported platforms vs unassessed: documentation; no runtime scope.

## Constraints and invariants

Keep every evidence requirement: the head that carries the completion commit
must still pass the required checks, and `Final commit` records the verified
code revision and its CI run. Issue closure still happens only through a merged
PR. Validation still requires the linked plan to be edited by its PR.

## Acceptance criteria

- [x] AGENTS.md step 8 allows completing the plan in the implementation PR.
- [x] workflow.md plan states and PR lifecycle describe the same flow.
- [x] TEMPLATE.md and PR template mention the completion commit and `Closes #N`.
- [x] goal-gates.md review-cadence wording no longer assumes archive PRs.
- [x] Validator and its self-tests unchanged and green.
- [x] Required CI passes at the head of the change: success at 7070c02; the completion commit's head must still pass before merge.

## Implementation slices

- [x] 1. Rewrite the rules in AGENTS.md and workflow.md.
- [x] 2. Update TEMPLATE.md, goal-gates.md and the PR template.
- [x] 3. Run validator self-tests and the required CI at the head.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Contract tests | `python3 -m unittest discover -s tests -p 'test_agent_plan.py'` | 29 tests OK | pass locally |
| Plan integrity | CI `Agent plan integrity` | success at PR head | success at 7070c02 |
| Required checks | CI `Agent contract self-tests`, `Rust quality`, `Rust tests and CLI smoke` | success | success at 7070c02 (run 50321211606) |

## Decision gates

The maintainer chose option A (inline completion) on 2026-12-18 after
comparing inline completion, batch archiving and a bot. No further decision
is needed.

## Evidence log

- 2026-12-18: read AGENTS.md:29 and workflow.md:27,57-58; confirmed the
  validator accepts a completed plan in any PR (`validate_plan` completed
  branch) and needs no change.
- 2026-12-18: the completion-head run failed `Agent plan integrity` after the
  plan moved to completed/, because the `pull_request` event payload carries the
  PR body as of the push and the `Plan:` line was edited only afterwards; a rerun
  reuses the same payload. Documented the ordering in workflow.md and pushed
  again. A later body edit without a push is invisible to CI.
- 2026-12-18: edited AGENTS.md step 8, docs/agents/workflow.md, TEMPLATE.md,
  goal-gates.md and the PR template; 29 validator self-tests OK; all checks
  success at 7070c02 (run 50321211606).

## Deviations and discoveries

- 2026-12-18: the macOS platform job was cancelled twice by the runner while
  queued (each attempt about 15 minutes); reruns passed. Not caused by this
  documentation-only change.
- 2026-12-18: applied the new rule to this PR itself: the plan is completed in
  the same PR that changes the rules. The rule in force for this PR came from
  this PR, which is acceptable because the maintainer chose the flow.

## Resume from here

Merge this PR: the body carries `Closes #349`, so the merge closes Issue #349.
The head carrying this completion commit must still pass the required checks
before merging. Blocker: none.

## Completion

Final commit: 7070c0207bb21762e27eeaf67904cc1cca46e5e4 (verified code revision; the completion commit is docs-only)
CI run: https://github.com/pkking/ezwallpaper/actions/runs/50321211606 (success at 7070c02)
E2E artifact: not applicable
Remaining unassessed items: reviewer discipline for adding `Closes #N`; the fallback completion-PR path remains for interrupted work
