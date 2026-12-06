# Define owned-store retention policy

Issue: #57
Status: IMPLEMENTING
Owner: agent
Started: 2026-11-26
Last checkpoint: 2026-11-26

## Objective

Define the safe quota/retention contract before implementing mutating GC.

## Goal alignment

Epic: #60
Goal: G-06
Contribution type: USER_JOURNEY
Gap: The verified owned CAS has only a read-only preview; there is no durable retention policy or reference-aware deletion.
Before: ADR 0003 and store gc-preview explicitly exclude deletion.
After: Proposed ADR defines opt-in admission, reference ownership, GC eligibility and crash/concurrency requirements.
Evidence plan: source review and documentation CI; actual deletion remains unimplemented.
Priority rationale: Persistent pool management is distinct from #79 acquisition limits.
Remaining unassessed: implementation, storage backend deletion behavior, concurrent and crash recovery.

## Non-goals

No store schema migration, deletion, automatic adoption, changes to defaults, or desktop effects.

## Must-read context

AGENTS.md; docs/adr/0003-owned-content-store.md; docs/adr/README.md; docs/architecture.md; crates/ezwallpaper-core/src/store.rs; Issue #57.

## Current facts

- Repository baseline when this plan started: master after #331 and #334; stability release v0.3.0 published at `8fb4f1b`.
- `crates/ezwallpaper-core/src/store.rs` implements copy-only import, verified listing and a read-only GC preview; no deletion, quota or admission logic exists.
- ADR 0003 states that deletion, quotas, retention and migrations need a separately reviewed ADR and human decision, so this work is documentation only until that decision.
- The proposed ADR was renumbered from 0012 to 0013 in this PR because ADR 0012 was taken by `docs/adr/0012-executable-evidence-documents.md` (merged as `8d54172`). ADR numbers are not enforced unique by CI, so this was corrected manually.
- Local Rust execution was not possible in the authoring environment (read-only cargo registry); no implementation tests apply to a proposal.

## Acceptance criteria

- [x] Document the proposed admission, protection, accounting, recovery and dry-run semantics.
- [ ] ADR reviewed and explicitly approved before implementation.

## Implementation slices

- [x] 1. Write the proposed ADR covering admission, protection, accounting, recovery and dry-run semantics.
- [ ] 2. Obtain explicit human approval of ADR 0013, including reference authority and opt-in deletion.
- [ ] 3. Only after approval, implement admission and accounting in a separate PR with its own plan.
- [ ] 4. Implement reference-aware deletion last, behind the approved opt-in, with crash and concurrency tests.

## Verification matrix

| Scope | Status |
| --- | --- |
| Source inspection | complete |
| Documentation CI | pending |
| Implementation tests | not applicable |

## Decision gates

Explicit approval of ADR, especially reference authority and opt-in deletion.

## Evidence log

- 2026-11-26: existing CAS supports copy import, verified listing and read-only GC preview. ADR 0003 requires a separate decision for deletion, quotas and retention.
- 2026-12-05: `Agent plan integrity` at head 189a876 failed with "Plan missing section: Current facts"; this plan also lacked Implementation slices. Added both, and renumbered the ADR to 0013 after ADR 0012 was consumed by the merged executable-evidence decision. Documentation only; no code or default changed.

## Resume from here

Run `gh pr checks 336` at the head containing this plan edit. Expected: every
check success. Then request the human decision recorded under Decision gates;
do not implement deletion before it. Blocker: the ADR approval, not CI.

## Completion

Final commit: pending
CI run: pending
Remaining unassessed items: all mutating GC behavior.
