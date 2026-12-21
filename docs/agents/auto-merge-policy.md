# Automation auto-merge policy (docs+tests class)

Decision: maintainer, 2026-12-21, recorded in [#354](https://github.com/pkking/ezwallpaper/issues/354).
Applies to: the unattended automation that advances one Issue slice per run and opens pull requests as the `pkking` account.

## Decision

The automation's merge subagent may merge a pull request **without human confirmation** only when every rule in this document holds. Every other pull request keeps the previous rule: the maintainer reviews and merges it. This policy is the only merge path that has no human.

It never allows approving a pull request, bypassing or weakening a required CI check, force-pushing, rewriting protected history, or editing branch protection or Rulesets. The administrator-managed Ruleset in [github-merge-gates.md](github-merge-gates.md) stays unchanged.

## Eligible change set

Every changed path of the pull request must match one row of this allowlist:

| Allowed path | Condition |
| --- | --- |
| `docs/**` | None, except the three excluded directories below |
| `tests/**` | None |
| `README.md`, `ROADMAP.md` | None |
| `.github/workflows/ci.yml` | Only under the additive rule in the next section |

Excluded even though they sit under an allowed directory: `docs/adr/**`, `docs/agents/**` and `docs/releases/**`.

One path outside the allowlist makes the pull request ineligible. This always includes Rust or other source, `Cargo.toml`, `Cargo.lock`, `scripts/`, every workflow other than `ci.yml`, `.github/PULL_REQUEST_TEMPLATE.md`, `AGENTS.md`, `CHANGELOG.md`, ADRs and release notes. An ineligible pull request is not a failed pull request: it waits for the maintainer.

## Additive rule for `.github/workflows/ci.yml`

A change to `ci.yml` is eligible only when all of these hold:

1. `git diff --numstat origin/master...<head SHA> -- .github/workflows/ci.yml` shows zero deleted lines. Nothing existing is removed or edited.
2. Every added line only registers or runs additional offline verification, or is a comment or blank line.
3. No added line contains any of these strings: `continue-on-error`, `if:`, `timeout-minutes`, `needs:`, `runs-on`, `container`, `services:`, `strategy`, `environment:`, `permissions`, `secrets.`, `GITHUB_TOKEN`, `token`, `pull_request_target`, `workflow_run`, `schedule`, `cron`, `on:`, `push:`, `pull_request:`, `branches:`, `paths:`, `id:`, `outputs:`, `uses:`, `|| true`, `set +e`, `cache/save`.
4. An added test fails its job when the test fails.

The first three rules keep the four required checks, the triggers, the permissions, the runners and the cache logic exactly as the maintainer approved them. The fourth keeps an added test from becoming decoration. Merged PR #353 is the reference shape: two comment lines and one `python3 -m unittest ... | tee ...` invocation inside the existing `Offline CLI acceptance` step.

## Eligibility conditions

All of these must hold for the exact head SHA that will be merged:

- The pull request is open, is not a draft and targets `master`.
- The latest CI run for the head SHA has conclusion `success`, and `gh pr checks` shows no failed and no pending check.
- The four required checks (`Agent plan integrity`, `Agent contract self-tests`, `Rust quality`, `Rust tests and CLI smoke`) each pass at that head. Jobs that the change classifier skipped are acceptable; a missing or skipped required check is not.
- `gh pr view` reports `mergeable` as `MERGEABLE` and `mergeStateStatus` as `CLEAN`, and no review requests changes.
- The latest CI run on `origin/master` has conclusion `success`.

## Procedure

1. For each eligible open pull request, in number order, the lead agent delegates to one new subagent that did not implement the pull request. The subagent receives this document, the pull request number and the head SHA, and verifies everything itself.
2. The subagent re-checks every eligibility condition, including the `ci.yml` line count and keyword scan when `ci.yml` changed. It then reads `gh pr diff`, the pull request body, the linked Issue and the linked plan. It refuses when the change:
   - deletes or weakens a test or assertion, for example removed or loosened checks, new skips or expected failures, or lower thresholds;
   - removes a documented limitation or an `UNASSESSED` label to claim more than the evidence shows;
   - contains a secret or credential; or
   - changes anything outside the eligible change set.
3. When everything holds, the subagent posts one pull request comment that records the reviewed head SHA, the CI run URL, the allowlist and `ci.yml` scan results, its review conclusion and the words "auto-merge under the maintainer's docs+tests policy". It then merges exactly that head:

       gh pr merge N --repo pkking/ezwallpaper --squash --match-head-commit <head SHA>

   The branch is not deleted. If the head has moved or any command fails, the subagent stops. It never retries with `--admin` or any other bypass.
4. The subagent confirms that the pull request is `MERGED` and returns the merge commit SHA. The lead agent waits up to 20 minutes for the `master` CI run of that merge commit and records its URL and conclusion.

## Limits

- At most two auto-merges per run: first the eligible pull requests that were already open, then at most one pull request opened by the run itself. An eligible pull request whose CI is still pending at the end of a run stays open for the next run.
- When a `master` CI run after an auto-merge fails, the run reports that failure first and merges nothing else. Later runs merge nothing automatically until `master` CI is green again.
- The policy is never widened by an agent. A pull request that changes `AGENTS.md`, `docs/agents/**`, `scripts/`, any workflow other than an additive `ci.yml` change, an ADR or a release note always waits for the maintainer, even when the automation opened it.
- An auto-merged test or document never promotes a goal-gate evidence state in [goal-gates.md](goal-gates.md).

## Trust boundary

The account that writes a pull request is the account that merges it, and the pull request branch defines its own CI. The merge subagent's review is a fresh context, not an independent trust anchor: it reduces careless mistakes, not deliberate misuse. The allowlist, the additive `ci.yml` rule, the green-`master` condition and the one-comment audit trail bound what an unattended merge can do. Source, workflow logic, the validator, the agent rules and release material stay behind the maintainer because that is where a mistake or misuse would be hardest to undo. A wrong merge is reverted with a normal pull request. The maintainer revokes this policy by editing this document and the scheduled prompt.

## Where the rules live

The scheduled automation prompt carries the same rules and is what the harness executes; this document is the repository's record of them. Where the two differ, the stricter rule applies until the maintainer reconciles them.
