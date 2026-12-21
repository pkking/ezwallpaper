# Record the automation auto-merge policy

Issue: #354
Status: IMPLEMENTING
Owner: agent
Started: 2026-12-21
Last checkpoint: 2026-12-21

## Objective

Give the repository one written rule for the only merge path that has no human: the automation merge subagent merging a docs+tests pull request.

## Goal alignment

Epic: #60
Goal: G-00
Contribution type: MAINTENANCE
Gap: AGENTS.md, workflow.md and goal-gates.md allow a merge only after human review, but the maintainer has decided that the automation merge subagent may merge docs+tests pull requests unattended, and the repository has no written rule for that path.
Acceptance criterion: docs/agents/auto-merge-policy.md states the allowlist, the additive ci.yml rule, the eligibility conditions, the procedure, the limits and the trust boundary, and every rule that previously required a human merge names this one exception.
Before: At 2083e77 AGENTS.md step 7 and its definition of done, workflow.md lifecycle item 7 and goal-gates.md describe merges by a human reviewer only; nothing defines which pull requests an agent may merge.
After: The policy document exists and the four governance documents link to it as the only merge path without a human; nothing else about merging changes.
Evidence plan: Documentation-only change. Validator self-tests and the repository validator on this PR, plus the required CI at the PR head. This PR performs and claims no auto-merge.
Priority rationale: G-00 governance. The scheduled automation run at 2026-12-22 15:00 UTC will apply the policy from its prompt, so the repository rules must say the same thing before that run. This PR changes no product code.
Remaining unassessed: Whether the automation merge subagent applies the policy correctly in a real run; no unattended merge has happened yet. The policy does not change any goal-gate evidence state.

## Non-goals

No change to the Ruleset, the required checks, the validator, CI, source code or release files. No merge is performed by this PR. No change to what counts as evidence for a goal gate.

## Must-read context

AGENTS.md; docs/agents/workflow.md; docs/agents/goal-gates.md; docs/agents/github-merge-gates.md; .github/PULL_REQUEST_TEMPLATE.md; the `ci.yml` diff of merged PR #353, which is the reference shape for an additive change.

## Current facts

- Repository/head SHA: 2083e77 on master.
- CI checks actually observed: #353 merged at 2083e77 after run 50464001188 succeeded at its head; #352 is open with run 50428510025 success at ea00a52.
- Supported platforms vs unassessed: documentation only; no runtime scope.
- Existing behavior and limitations: Ruleset 25323916 requires the four status checks and no approving review, has no bypass actors and allows squash merges. `gh` is authenticated as `pkking`, the same account that opens automation pull requests.

## Constraints and invariants

Keep the rule that nothing may approve a pull request, bypass or weaken a required CI check, force-push, rewrite protected history or edit the Ruleset. Keep every pull request outside the docs+tests class on the human merge path. Do not present the merge subagent's review as independent of the account that wrote the pull request.

## Acceptance criteria

- [ ] docs/agents/auto-merge-policy.md exists with the allowlist, the additive ci.yml rule, the eligibility conditions, the procedure, the limits and the trust boundary.
- [ ] AGENTS.md, docs/agents/workflow.md, docs/agents/goal-gates.md and docs/agents/github-merge-gates.md name the exception and link to the policy.
- [ ] The validator self-tests are unchanged and green, and the repository validator accepts this PR's plan and goal fields.
- [ ] Required CI passes at the PR head and at the head that carries the completion commit.

## Implementation slices

- [ ] 1. Write docs/agents/auto-merge-policy.md.
- [ ] 2. Reference it from AGENTS.md, workflow.md, goal-gates.md and github-merge-gates.md.
- [ ] 3. Run the offline gates and the required CI at the PR head, then complete the plan in the same PR.

## Verification matrix

| Scope | Command / gate | Expected evidence | Status |
|---|---|---|---|
| Plan contract | `python3 -m unittest discover -s tests -p 'test_agent_plan.py' -v` | 29 tests OK | pending |
| Plan integrity | `python3 scripts/validate_agent_plan.py` with a local pull_request event | accepts this plan and goal fields | pending |
| Rust quality | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::unwrap_used` | clean | pending |
| Code tests | `cargo test --workspace --all-targets --verbose` | all green | pending |
| CLI contract | `cargo run -- --help`; `cargo run -- --version`; `cargo run -- doctor` | exit 0, no desktop change | pending |
| Required CI | CI at the PR head and at the completion head | success | pending |

## Decision gates

None. The maintainer decided the scope on 2026-12-21: the docs+tests class, additive `ci.yml` changes included, and one scheduled run at 23:00 Asia/Shanghai on 2026-12-22. This PR records that decision. The maintainer merges this PR personally, because it changes `AGENTS.md` and `docs/agents/**`, which the policy keeps off the automation merge path.

## Evidence log

- 2026-12-21: the maintainer chose the scope (docs+tests, `ci.yml` included) and asked for the rules to be recorded in the repository through a PR; opened Issue #354.
- 2026-12-21: read Ruleset 25323916 through the GitHub API: active, no bypass actors, `required_approving_review_count` 0, the four required status checks and squash merges allowed.

## Deviations and discoveries

None so far.

## Resume from here

Run the offline gates at the current head, then push the branch and open the PR with `Issue: #354`. Blocker: none.

## Completion

Final commit: pending
CI run: pending
E2E artifact: pending
Remaining unassessed items: pending
