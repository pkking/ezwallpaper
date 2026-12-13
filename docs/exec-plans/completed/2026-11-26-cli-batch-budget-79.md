# Expose provider batch budget in CLI

Issue: #79
Status: COMPLETED
Owner: agent
Started: 2026-11-26
Last checkpoint: 2026-12-13

## Objective

Allow unattended acquisition to explicitly limit the completed image payload in one sequential CLI fetch, reusing existing Core provider budgets.

## Goal alignment

Epic: #60
Goal: G-06
Contribution type: USER_JOURNEY
Gap: CLI exposes only per-image cap; users cannot select the existing Core per-batch budget.
Before: master `7b3999c7` has provider builders with `with_max_batch_download_bytes` but no CLI wiring.
After: positive `--max-batch-download-bytes` reaches all three providers; non-acquisition commands reject the option.
Evidence plan: offline CLI argument/context tests, existing Core budget fixtures, required final-head CI.
Priority rationale: M3 is published with approved scope exclusions; cap unattended downloads before integrating the persistent pool budget (#57).
Remaining unassessed: failed-read accounting, shared/concurrent quotas, actual stage-space peak, live providers, physical desktop.

## Non-goals

No changes to default limits, manifests, CAS, deletion, system services or provider protocol. The budget is not a persistent pool quota and does not count failed reads or metadata.

## Must-read context

AGENTS.md; docs/agents/goal-gates.md; src/main.rs; crates/ezwallpaper-core/src/wp_provider/{mod,bing,pexel,wallhaven}.rs; Issue #79; ADR 0003.

## Current facts

- All three providers already accept a positive optional sequential batch budget.
- Each provider checks the remaining budget before requesting another image and bounds staged writes.
- #79's locally reported accounting commit is not reachable through GitHub; this slice does not claim to reproduce it.

## Constraints and invariants

Opt-in only. No real network or desktop mutation in tests; no token output. Preserve existing manifest and legacy defaults.

## Acceptance criteria

- [x] Positive CLI flag reaches all three provider builders; zero rejected.
- [x] Non-provider invocation rejects the flag before side effects.
- [x] Offline tests and exact final-head required CI pass at head b1a8568.

## Implementation slices

- [x] Wire CLI and provider builders; add parser/context tests.
- [x] Reviewed final diff and required checks; merged as 43f3c21.

## Verification matrix

| Scope | Command / gate | Status |
| --- | --- | --- |
| CLI | cargo test --workspace | pass: `Rust tests and CLI smoke` at b1a8568 |
| Core | Existing batch and streaming tests | pass: `Rust tests and CLI smoke` at b1a8568 |
| Quality | fmt, clippy, required PR CI | pass: `Rust quality` at b1a8568; all four required checks success |

## Decision gates

No quota/GC schema or changed defaults; ADR required separately for #57.

## Evidence log

- 2026-11-26: inspected current master provider and CLI source; stable release published; #334 and #331 merged. No local Rust execution. CLI wiring, documentation and offline test source committed; CI pending.
- 2026-12-05: `cargo fmt --check` at head d9646e0 reported two diffs in `src/main.rs` (batch budget tests), failing `Rust quality`. Ran `cargo fmt`; the resulting change only collapses two `Args::try_parse_from` array literals, with identical arguments and assertions. Local `cargo test` could not run because the workspace cargo registry is read-only, so CI at the new head is the verification path. Local `cargo fmt --check` now clean. Removed the `Cargo.lock` cargo generated, since the repository intentionally has none.
- 2026-12-05: base SHA was stale at 7b3999c after #338/#339 merged, so CI's merge
  commit carried docs/adr/0012 into this PR's diff and demanded diagram
  synchronization. Merging master into the branch refreshed the base to
  4c72efc and `Agent plan integrity` passed. The native
  `Noctalia v5.2.1 + Sway dual-render E2E` succeeded after about 26 minutes.
- 2026-12-13: merged as 43f3c21 by squash; all ten checks success at b1a8568,
  including the four required checks.
- 2026-12-05: head c84194f -> `Rust quality` success; `Agent plan integrity` failed because the formatting commit did not touch this plan. This entry exists so the PR's diff carries its own plan update, as the validator requires.

## Deviations and discoveries

Core batch cap is already implemented; only expose it, not reimplement streaming.

## Resume from here

Run `gh pr checks 335` after the head that includes this plan edit. Every check
must be success; then the maintainer reviews and merges PR #335. Blocker: none
known; the prior `Rust quality` failure was formatting only and is fixed.

## Completion

Final commit: 43f3c21 (squash merge of PR #335; verified head b1a8568)
CI run: https://github.com/pkking/ezwallpaper/actions/runs/47647046931 (CI, all ten checks success at b1a8568)
E2E artifact: not applicable (CLI flag exposure; no desktop or provider network run)
Remaining unassessed items: failed-read accounting, live provider behaviour, concurrent or persistent quota enforcement
