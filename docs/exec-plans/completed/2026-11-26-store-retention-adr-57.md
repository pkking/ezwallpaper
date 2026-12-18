# Define owned-store retention policy

Issue: #57
Status: COMPLETED
Owner: agent
Started: 2026-11-26
Last checkpoint: 2026-12-18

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
- [x] ADR reviewed and explicitly approved 2026-12-13 (D1 as proposed, D2 LRU eviction, D3 atime analysis).

## Implementation slices

- [x] 1. Write the proposed ADR covering admission, protection, accounting, recovery and dry-run semantics.
- [x] 2. Obtained explicit human approval of ADR 0013 on 2026-12-13; the approved options differ from the original proposal and are recorded in the ADR.
- [x] 3. Implemented admission, atime analysis and accounting in PR #342 (merged as 5f97849) under Issue #341.
- [x] 4. Implemented admission-time LRU eviction behind the opt-in policy, with lock, stale-lock and accounting tests, in PR #342.

## Verification matrix

| Scope | Status |
| --- | --- |
| Source inspection | complete |
| Documentation CI | success at 41e2362 and later heads |
| Implementation tests | pass: cargo test 224 tests at PR #342 head |

## Decision gates

Decided 2026-12-13 by the maintainer: D1 logical quota as proposed; D2 the
store evicts least-recently-used entries when an import would exceed the limit
(opt-in policy only); D3 recency is the CAS blob's atime, analysed by GC, with
explicit pins outranking it. The ADR records that atime is a weak authority on
the current architecture and requires fail-closed behaviour when timestamps
look unmaintained.

## Evidence log

- 2026-11-26: existing CAS supports copy import, verified listing and read-only GC preview. ADR 0003 requires a separate decision for deletion, quotas and retention.
- 2026-12-13: source inspection at 43f3c21 for the recency decision. The CAS
  blob is read only by `WallpaperStore::export`, reachable only from the
  explicit `store export` command; rotation runs `rotation_cli::run_rotation`
  against download-directory files and never opens the store. A blob's atime
  therefore tracks last export, not current display. Recorded as a risk in the
  ADR with the `relatime`/`noatime`/NTFS caveats and the fail-closed rule.
- 2026-12-17: PR #342 merged as 5f97849; all ten checks success at head d1eafa3
  (run 49856583303). Slices 3 and 4 of this plan are therefore complete.
- 2026-12-18: archived by a MAINTENANCE PR; Issue #57 remains open for the
  explicit GC, provenance and rotation-reference work.
- 2026-12-05: `Agent plan integrity` at head 189a876 failed with "Plan missing section: Current facts"; this plan also lacked Implementation slices. Added both, and renumbered the ADR to 0013 after ADR 0012 was consumed by the merged executable-evidence decision. Documentation only; no code or default changed.

## Resume from here

Nothing remains for this plan: ADR 0013 is accepted and implemented by PR #342.
The remaining Issue #57 scope (explicit gc apply, provenance, rotation reference
integration) needs a new plan and Issue.


## Completion

Final commit: 5f97849 (implementation PR #342; ADR itself merged at 41e2362 via PR #336)
CI run: https://github.com/pkking/ezwallpaper/actions/runs/49856583303 (all ten checks success at d1eafa3)
E2E artifact: not applicable (documentation and Core unit tests)
Remaining unassessed items: explicit gc --apply, provenance, rotation reference integration and background collection remain out of scope for this plan and open under Issue #57
