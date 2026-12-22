# Agent development contract — ezwallpaper

This is the authoritative map for coding agents, not a substitute for inspecting code. Applicable to every agent and task. Read more-specific AGENTS.md files if any are added later.

## Read first
1. README.md and Cargo.toml: product scope, CLI and dependencies.
2. docs/architecture.md: actual implementation and known gaps.
3. docs/agents/workflow.md: Issue, execution plan, PR, evidence and recovery.
4. docs/agents/testing.md: offline quality gates and platform-specific testing.
5. docs/adr/0001-core-cli-boundaries.md and the Issue-linked active plan.

## Core behavior and safety
- This is a Rust 2018 workspace: headless ezwallpaper-core manages sources and local wallpaper assets, and the ezwallpaper CLI integrates desktop backends. Core MUST NOT depend on wallpaper-rs, inspect GUI sessions or run OS wallpaper commands. Preserve existing flags/defaults unless a user-visible change is approved and tested.
- Bing and Pexels retrieval uses network and writes downloaded files. The wallpaper library changes the user's desktop. Never perform a live download or mutate desktop state during unit or required CI tests.
- Pexels API tokens are credentials. Never commit, display, log, store in fixtures or upload them as CI artifacts. Never send secrets to GitHub PRs or untrusted code.
- Store imports are copy-only; managed store roots must be explicitly initialized and exports must never overwrite original user files. Do not add deletion or auto-import without a new approved ADR.
- Validate paths, URLs and external responses at their boundaries. Do not allow an external image name to escape a configured download directory; make any new network tests deterministic with fixtures.
- OS/DE support includes native APIs and well-defined external ecosystem tools. Distinguish implemented adapters from validated desktop outcomes. Platform compatibility must be established by evidence. README currently reports manual Windows 10/11 usage; Linux CI compilation does not prove successful wallpaper setting on Windows, macOS or Wayland.
- Existing limitations (including unwraps, error handling and absent Cargo.lock) are not evidence of supported behavior. Do not silently rewrite unrelated code to clean up the baseline.

## Mandatory workflow
1. Inspect repository, Issue, tests and current PR/CI status.
2. For non-trivial changes create/continue a real open GitHub Issue and a docs/exec-plans/active/<work-id>.md from TEMPLATE.md **before** implementation.
3. Define measurable acceptance criteria, staged implementation, risks, test plan, and exactly one "Resume from here" action.
4. Implement one coherent slice at a time; keep plan checkpoints and commands current.
5. Run targeted deterministic tests, then all applicable CI-equivalent checks; record observed results instead of assuming success.
6. Open a PR with exactly one Issue: #N and one Plan: docs/exec-plans/active/<work-id>.md metadata line. PRs must not bypass this linkage, including governance PRs.
7. Review code, CI runs, resulting artifacts and user-facing semantics. Do not merge a failing, pending or unverified revision. The maintainer merges, with one exception: the automation merge subagent may merge an eligible docs+tests pull request without confirmation under [the auto-merge policy](docs/agents/auto-merge-policy.md).
8. Complete the plan once its acceptance criteria and final revision evidence are complete: move it to completed/ with Status: COMPLETED and record the verified code revision and its CI run in Completion. The implementation PR may do this itself in a final commit after its required checks pass; include `Closes #N` in the PR body so the merge closes the Issue, and ensure the head that carries the completion commit also passes the required checks. A separate completion PR remains valid when the implementation merged without it.

For work interrupted at any step, keep the plan in active/ and record the exact tested commit, what failed, and the next action. Conversation memory is not an authoritative record. Documentation typo-only edits may omit a detailed plan locally but PRs still require Issue/Plan for consistent CI enforcement.

## Outcome-first delivery contract (Epic #60)

- Before starting work, read [the user-journey goal gates](docs/agents/goal-gates.md) and [Epic #60](https://github.com/pkking/ezwallpaper/issues/60); identify the *highest-priority unfinished acceptance gate*, not merely an open implementation Issue. Product work must map to a specific gate (G-01..G-06), or to an independently approved goal with a linked Issue and priority rationale.
- Prioritize G-01 (real niri+Noctalia controller-to-rendered-pixels hourly journey) and G-02 (opt-in physical dual-output evidence). G-03 is the next user-facing integration. G-05 CI performance and isolated test expansion are support work, not substitutes for the product journey.
- A PR must identify its gate, exact user-visible gap, `Before` and `After` behavior, the acceptance criterion, expected verification, unassessed evidence, contribution type and priority rationale. A list of code changes, passing mocks or green CI checks alone is not a user outcome.
- Permitted contribution types: `USER_JOURNEY`, `BLOCKER`, `SECURITY`, `MAINTENANCE`. A `BLOCKER` must link the concrete Issue and failure evidence preventing a named gate; a credible `SECURITY` fix may take priority. `MAINTENANCE` includes required post-merge plan archiving and must explain why it is necessary now. Never weaken safety gates to prioritize features.
- After **three merged implementation PRs for the same goal** (excluding docs-only plan archival), inspect the parent gate and record what new end-to-end evidence exists before creating the next implementation slice. If the capability is already `IMPLEMENTED`, prefer elevating it to `VIRTUAL_VERIFIED` or `PHYSICAL_VERIFIED` rather than adding another low-risk unit test.
- Do not repeatedly create new PRs solely to satisfy extra self-invented edge cases or improve metrics once the linked gate is otherwise unblocked. An urgent evidenced regression, security exposure or actual failing CI is an exception, not a blank authorization to stall user-facing acceptance.
- Physical displays, released niri, lockscreen, SDDM and Plymouth remain independently `UNASSESSED` until their own opt-in evidence is obtained. Never promote a virtual framebuffer test into a hardware claim. Human review must judge outcome alignment; structural CI alone cannot.
- All new PRs use the `Goal alignment` fields in `.github/PULL_REQUEST_TEMPLATE.md`. The required `Agent plan integrity` job validates their structure and known goal IDs. Repository administrator-managed Rulesets remain necessary because a PR branch may otherwise alter its own CI validator.

## Agent evidence discipline
- FACT: observed in source, a specific command output, CI run, artifact or official API specification.
- ASSUMPTION: labeled in plan or ADR and not claimed as verified.
- UNASSESSED: missing evidence (including not-yet-run OS integrations or CI).
- PROPOSAL: unimplemented design.

Never claim passing Rust tests if Cargo did not run. An HTTP response in a mock proves the mock contract, not the live provider. Failing or skipped checks are not passing checks.

## Source-code evidence requirement for technical analyses

- **All technical analyses, design comparisons, upstream integration selections, claimed capability matrices, compatibility judgments and implementation recommendations must be grounded in actual inspected code.** Cite the exact repository, fixed tag/commit SHA, file and relevant function/line range; show the pertinent call chain and explain precisely what each implementation does and does *not* prove.
- README, Wiki, CLI help, marketing summaries and package matrices are **discovery hints**, not implementation proof. If they conflict with code, use the applicable version's actual implementation; explicitly retract a previous unsupported conclusion instead of silently preserving it.
- For IPC and state-commit claims, trace client request → server handler → state update/renderer → independent readback, including async ordering, error branches, output identity and renderer ownership. A successful command, queued mutation, local cached intent or claimed feature flag is not proof of actual backend path observation or pixels.
- If any material upstream implementation cannot be fetched or version-pinned, mark it **BLOCKED_SOURCE / UNVERIFIED**, state what code remains missing, and do not qualify it for implementation or make affirmative support claims. Treat absence from only the inspected files as **insufficient evidence**, not proof that an interface never exists elsewhere.
- Distinguish **CODE** (verified in source), **CONTRACT** (IDL/XML/schema), **TESTED** (actual specific test/CI evidence), and **UNVERIFIED** (missing runtime/integration proof). Scope each conclusion to the revision and environment actually examined. Include negative evidence and rejected alternatives where they change the selection.


## README architecture diagram invariant

- `README.md` must render `docs/architecture.svg`, the canonical source-controlled diagram. Keep the diagram aligned with `docs/architecture.md`, the accepted ADRs and code; indicate planned components explicitly rather than depicting them as implemented.
- When a PR creates or changes an architecture-affecting ADR, edit `docs/architecture.svg` in **the same PR**, along with any corresponding architecture text/README explanation. Updating the diagram in a later task is not sufficient.
- If an ADR change cannot affect source/core/consumer boundaries, data flows, contracts, or OS/DE setter integration, document the explicit non-impact rationale both in the ADR (`Diagram impact: none - ...`) and the PR (`Architecture diagram: unchanged - ...`). The PR integrity CI verifies the choice. A bare 'not applicable' is not a rationale.
- Before merging, visually inspect the rendered README diagram and run the local offline integrity tests. Never declare the README accurate from SVG validity alone.

## Changes requiring an ADR and human decision
- New privileged integrations, key handling, telemetry or persistent user data.
- Backward-incompatible CLI defaults/flag changes, on-disk file naming and retention.
- Redesign of provider boundaries, desktop side effects, supported OS matrix.
- New dependency/toolchain strategy that materially changes portability or maintenance.

Routine fixes, tests and small refactors inside accepted boundaries do not require separate human approval.

## Repository map
- src/main.rs — backward-compatible CLI parsing, core fetch and local apply/doctor orchestration.
- src/setter.rs — OS/DE/WM detection, wallpaper backend selection and external command glue.
- crates/ezwallpaper-core/src/lib.rs — headless WallpaperManager/WallpaperAsset and JSON WallpaperManifest v1 contract; non-destructive local catalog.
- crates/ezwallpaper-core/src/store.rs — opt-in Core-owned, version-marked CAS; no implicit legacy --dir adoption, deletion/GC, or overwrite on export (ADR 0003).
- crates/ezwallpaper-core/src/wp_provider/ — Bing/Pexels adapters, locale and resolution.
- crates/ezwallpaper-core/src/wp_selector.rs — existing wallpaper provider value type.
- .github/workflows/ci.yml — required checks.
- docs/architecture.svg — canonical README architecture diagram; update in the same PR as architecture-changing ADRs.
- docs/architecture.md — verified architecture and risks.
- docs/agents/ — detailed execution, verification and GitHub governance.
- docs/agents/auto-merge-policy.md — the only merge path without a human: allowlist, additive `ci.yml` rule, eligibility, procedure and limits for the automation merge subagent.
- docs/exec-plans/ — active/completed work state.
- docs/adr/ — durable architecture decisions.
- scripts/validate_agent_plan.py, tests/test_agent_plan.py — local and PR governance checks.

## Definition of done
- Implementation satisfies the linked plan/Issue and adds relevant regression tests.
- Rust fmt, Clippy, tests and offline CLI verification pass for the final revision.
- CI plan integrity and contract self-tests pass; actual CI run URL is recorded.
- Additional Windows and macOS native headless CI jobs pass at the final PR head; these checks do not validate real GUI wallpaper changes.
- Any Windows desktop action is claimed validated only if independent Windows evidence exists.
- Plan, README and ADRs are reconciled; known gaps stay explicit.
- Protected master merges only through the reviewed PR process configured by administrator (see docs/agents/github-merge-gates.md), or through the automation merge subagent for a pull request that satisfies docs/agents/auto-merge-policy.md.
