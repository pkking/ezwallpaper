# ADR 0012: Executable evidence documents for execution plans

Status: Accepted (maintainer decision 2026-12-02: option A, opt-in pilot)
Date: 2026-12-02
Issue: #337
Extends: none (governance/tooling decision; complements ADR 0001 boundaries
unchanged)

Diagram impact: none - executable evidence documents and their advisory CI
verification operate entirely inside the governance/documentation layer; they
add no Core or CLI module, no source/consumer data flow, no public contract,
no OS/DE/WM setter integration and no new dependency direction between the
depicted components, so docs/architecture.svg remains accurate.

## Context

The plan-integrity validator is deliberately structural: it proves that a PR
declares exactly one open Issue, one matching plan, goal fields and non-placeholder
evidence labels. Its own docstring and docs/agents/workflow.md state that it
"checks existence of the declaration, not its truth". Inside a plan, the
Evidence log and Verification matrix remain author-written prose: a line such
as "cargo test @ <sha> -> all pass" is a self-declared FACT that the validator
cannot falsify. AGENTS.md forbids claiming unexecuted results, but that rule is
discipline, not mechanism.

Meanwhile the hardest evidence in this repository (PHYSICAL_VERIFIED gates,
virtual-compositor pixel runs) already has well-defined, separately governed
channels (CI run URLs at a pinned head SHA, opt-in hardware sessions,
goal-gates.md state vocabulary). What is missing is a replayable format for the
middle layer: deterministic, offline verification commands whose recorded
outputs anyone can re-execute and diff.

showboat (https://github.com/simonw/showboat) is a small Go tool distributed
as PyPI wheels. It builds markdown documents that interleave commentary, code
blocks, captured output and images, and provides `showboat verify`, which
re-executes every code block and diffs actual vs recorded output, plus
`showboat extract` to emit the commands that recreate a document.

## Decision

1. Adopt showboat as an **opt-in evidence artifact format** for deterministic
   offline verification evidence in execution plans. It supplements, and never
   replaces, the plan file as the validated/linked unit, and never replaces CI
   run URLs, goal-gate states or physical evidence channels.
2. Evidence documents live at `docs/exec-plans/evidence/<work-id>.md`, one per
   work-id, referenced from the plan's Verification matrix. The existing
   validator is unchanged in v1: the `Plan:` line keeps pointing at the plan
   file, not the evidence document.
3. A new **advisory (non-required) CI job** `Executable evidence verify` runs
   `showboat verify` on every evidence document changed by a PR. It lives in its
   own workflow file with a paths filter (`docs/exec-plans/evidence/**`), so
   PRs that do not opt in pay zero cost and no existing required check changes.
4. Every `exec` block in an evidence document must be deterministic and
   offline: no network, no desktop mutation, no credentials, no live provider
   requests (consistent with existing CI safety rules). Outputs must be
   normalized where needed (e.g. strip timing digits) so `showboat verify` is
   byte-stable across machines.
5. Scope limits are explicit: physical and virtual-compositor evidence,
   network provider conformance and any non-deterministic timing remain
   outside this format. An evidence document may only support reproducible
   FACT claims for offline checks; it must never silently elevate an
   UNASSESSED item (goal-gates.md state vocabulary applies unchanged).
6. The honesty weakness is accepted and documented: verify proves that **what
   is shown reproduces**, not that **nothing was hidden or invented**. No
   machinery is added for it; see "Accepted limitation" under Consequences.
7. The tool is version-pinned in CI to PyPI release `0.6.1` (never `@latest`
   or floating tags). The pinned artifact is installed from PyPI at run time;
   its wheel digest is recorded in the implementing plan's Evidence log.
8. Promotion of the new job to a required status check is a separate human
   decision on the administrator-owned Ruleset after the pilot's acceptance
   criteria (including a deliberate negative test) are recorded.

## Alternatives

- Do nothing (keep prose evidence logs): rejected — the declared-vs-truth gap
  is the acknowledged weakest link of an otherwise enforced system, and the
  pilot is small, opt-in and reversible.
- Require CI-run URLs only (status quo): insufficient — a run URL attests that
  CI executed something at a head SHA, but the plan's evidence log still
  paraphrases outcomes; a replayable document binds command-to-output inside
  the reviewed diff itself.
- Build an in-house doctest-style runner: deferred — showboat already provides
  init/note/exec/verify/extract; duplication adds maintenance burden before
  the format proves useful.
- Make the new job required immediately: rejected — it would break every
  concurrently open PR workflow and touch the admin Ruleset before pilot data
  exists.

Surveyed alternatives (2026-12-05, by reading each project's own documentation;
not an exhaustive market scan): `runkids/mdproof` asserts on exit code, regex,
`jq` and snapshots and is closer to this use case, but was at v0.0.9, last
pushed 2026-04, and defaults to a Docker sandbox; `docattest/docattest` checks
that values stated in prose match code, which is a different question from
whether a command's output reproduces, and was a pre-release project created
2026-11; `pawamoy/markdown-exec` executes blocks to render a documentation
site rather than to fail a build on changed output. Simon Willison's
`simonw/rodney` is a companion (browser automation for screenshots), not a
substitute; he describes Jupyter/marimo notebooks as a "much thinner, less
feature-rich alternative" that cannot build a document one section at a time
and that only runs Python. Agent benchmarks (SWE-bench, Terminal-Bench,
inspect_ai) answer a different question — scoring a model or harness — and are
not evidence for a single PR. A hand-written runner was reconsidered and still
deferred: this decision is about a replayable artifact format, not about
re-implementing execution.

## Consequences

Positive: evidence-log lines for offline checks become re-executable and
diffable; a fabricated recorded output is caught mechanically by CI (verify
diff fails); interrupted agents get a chronological transcript that reinforces
the "Resume from here" contract; human reviewers can replay any evidence doc
locally with one command.

Negative/costs: a new external tool dependency (Go binary shipped as PyPI
wheels) enters the governance pipeline and must be pinned and reviewed;
authors must learn the determinism discipline (normalization, no network);
non-deterministic outputs require exclusion or normalization; and the check is
not tamper-proof against a PR that edits its own workflow — the same trust
boundary already documented in docs/agents/github-merge-gates.md, still
mitigated by read-only `pull_request` triggers, the admin Ruleset and human
review.

### Accepted limitation: verify proves reproduction, not honesty

`showboat verify` proves that what the document shows reproduces. It does not
prove that nothing was hidden or invented. Three paths remain: `showboat pop`
removes a failed entry; an author may edit the Markdown directly, which the
upstream maintainer has observed in practice and which remains open as
[simonw/showboat#12](https://github.com/simonw/showboat/issues/12); and a
command plus its output can be replaced together, so the command itself is
fake.

This ADR deliberately does not add machinery for those paths. The residual
cost is borne by inspection rather than infrastructure: commands and outputs
appear in the reviewed diff, a fabricated command is usually self-evident, and
the checks that CI also runs independently remain authoritative. Most pilot
evidence duplicates an existing CI job, so CI at the head SHA is the real
assertion and the document is a replayable convenience. Documenting the limit
is preferred over an external receiver (`SHOWBOAT_REMOTE_URL`) or a signature
scheme, both of which would add a service or a protocol for a threat the
review process already covers.

## Implementation status

Accepted; implementation in progress under Issue #337, staged in
docs/exec-plans/active/2026-12-02-executable-evidence-pilot.md. The pilot is
implemented by a PR that must pass all existing required checks; the new
evidence job stays advisory until a separate Ruleset decision.

## Evidence

- showboat repository and README (verify/extract semantics, wheel distribution):
  https://github.com/simonw/showboat
- Structural-only validation boundary: scripts/validate_agent_plan.py
  docstring; docs/agents/workflow.md ("checks existence of the declaration,
  not its truth")
- Required-check set and Ruleset ownership: docs/agents/github-merge-gates.md
  (Ruleset 25323916; exactly four required status checks)
- Offline-CI safety rules that evidence documents inherit: AGENTS.md ("never
  perform a live download or mutate desktop state during unit or required CI
  tests")
- Goal-gate state vocabulary that remains authoritative:
  docs/agents/goal-gates.md
