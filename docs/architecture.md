# Architecture and supported capability boundaries

Baseline: ADR 0001; ADR 0004 documents Noctalia v5 IPC selection (docs/adr/0004-noctalia-v5-ipc.md). (docs/adr/0001-core-cli-boundaries.md). Approved future storage boundary: ADR 0003 (docs/adr/0003-owned-content-store.md). The [README architecture diagram](architecture.svg) is the canonical visual view of the split, with dashed items explicitly planned. This document describes the code currently implemented, not a claim of OS desktop validation. Architecture-affecting ADRs must update the SVG in the same PR.

## Cargo workspace

- Root package `ezwallpaper` is the CLI. Its `src/main.rs` handles flags and user flow, and `src/setter.rs` owns runtime OS/DE/WM integration.
- `crates/ezwallpaper-core` is a reusable Rust library that does not depend on a desktop session or the `wallpaper` crate.
- `core/src/wp_provider` implements bounded Bing recent-history batches, Pexels search filters and Wallhaven SFW source, with provider-specific orientation/size capabilities and URL validation; `core/src/lib.rs` exports `WallpaperManager` and `WallpaperAsset`.
- Core returns local absolute paths with source provenance after checking regular-file existence. It also provides file byte size, a sorted ephemeral nonrecursive local catalog, a versioned JSON manifest, and on-demand streaming SHA-256 content IDs for comparison across paths/sources. It now also supports an **opt-in independently version-marked content-addressed store** (`store.rs`) backed by `cacache`, with import/verified inspect/no-overwrite export and an **opt-in capacity policy** (ADR 0013) that evicts least-recently-used unpinned entries at admission time. It does not decode images, auto-import legacy downloads, run a background collector, or evict from an unmarked directory. IDs hash current file bytes and are not atomic snapshots when other processes modify files.
- `src/setter.rs` selects native / LXQt / Wayland swaybg / X11 feh wallpaper integration, providing `doctor` for side-effect-free discovery and `apply` for local files.

## Existing user journeys

1. `ezwallpaper [old flags]`: select Bing/Pexels, perform provider request, save image to configured directory, resolve an existing local asset. Apply unless `--download-only`.
2. `ezwallpaper doctor`: inspect available OS/DE prerequisites and print selected adapter; no download or wallpaper modification.
3. `ezwallpaper apply <local-file>`: canonicalize and verify a local regular file, select an adapter and request wallpaper application without contacting providers.
4. Other Rust programs can call `WallpaperManager` or provider adapters directly. They need not depend on any desktop backend.

## Support model

"Supported" means a repository-implemented integration path exists to set the wallpaper, including through a system-ecosystem program. Each path requires its appropriate OS, desktop session, binaries and privileges. "Validated" requires real platform-specific wallaper-setting evidence, not Rust compilation or command-only mocks.

- Windows: Win32 via wallpaper-rs.
- macOS: AppleScript via wallpaper-rs.
- Named Linux DE: GNOME/Unity/Pantheon/Budgie via gsettings (GNOME dark variant where writable); KDE/Plasma including multi-ID XDG via qdbus6 or qdbus scripted DBus. Older wallpaper-rs adapters remain for exact Cinnamon/MATE/XFCE/LXDE/Deepin identifiers.
- LXQt: pcmanfm-qt -w.
- Explicit Noctalia v5 on Linux Wayland: opt-in `--setter noctalia` plus optional `--output DP-1` invokes `noctalia msg wallpaper-set`, then confirms the path with `wallpaper-get`; five-second timeout and no swaybg fallback. `doctor` checks binary presence and read-only `msg status` reachability. Path readback does not prove rendered pixels; niri dual-screen outcomes remain unassessed.
- Unknown Wayland compositor: swaybg fallback, **launch does not prove application**.
- Unknown X11 window manager: feh --bg-fill fallback.
- No session: desktop adapter intentionally unavailable; core still works.
- Plasma 6 and GNOME light/dark have explicit code paths but still require real desktop outcome validation. XDG multi-value KDE/GNOME IDs are detected; other DE ID variants, Wayland process lifecycle and third-party tools need real integration validation. Other Unix OSs are unassessed.

## Visual integration evidence

The dedicated Ubuntu 24.04 `Sway headless visual E2E` CI job provides compositor-framebuffer color assertions for the real CLI → swaybg → virtual Sway output path, with an isolated one-output Wayland session and saved screenshots. This is stronger than fake-command contract tests, but remains limited to the tested headless compositor: hardware displays, GNOME/Plasma and niri compositor results still require their own independently grounded tests. It does not change the implemented Core/CLI architecture or the `LaunchedUnverified` production-side reporting.

The same job renders assets that the real CLI derived from a local pool. `tests/e2e/sway/g06_derived_render.py` selects the floor-eligible file of each pool with `rotate next --dry-run --json`, derives it to 3840x2160 and 1080x1920 with `derive --fit cover`, applies each derived file with `ezwallpaper apply` on an isolated virtual Sway output of exactly that mode, and requires the grim framebuffer to show the derived centred-crop geometry rather than the source stretched onto the output. This is derived-file rendering on a virtual pixman output through the one-shot swaybg adapter. It is not niri/Noctalia, GPU or physical 4K/portrait monitor evidence.

## Operational and test boundaries

- Download endpoints and file bytes are untrusted. No live requests, Pexels tokens or desktop mutation in required CI; fake providers and detection tests must remain deterministic.
- Bing/Pexels download filenames are validated as single portable path components and existing symlink output targets are refused. The HTTP response is checked before writing, then the stream is staged to a temporary file in the destination directory and published by replacement only after a successful full copy. A streaming error or empty body leaves the existing pathname intact and discards the staging file. **Replacement changes the inode, metadata and hardlink identity**, unlike the previous in-place overwrite. This is not a race-free filesystem sandbox or a crash-durability guarantee; symlink checks can race and filesystems may differ in rename behavior.
- Core's initial asset check only validates existence and regular-file status. File format validation, path-safe provider downloads, sandboxing, cache history/retention and atomicity are future work.
- External program availability alone is not a guarantee of a valid GUI session, compatible compositor or successful rendered wallpaper.
- Ubuntu GitHub Actions compile/tests and offline CLI smoke are distinct from Windows/macOS/Linux-desktop integration evidence.
- Keep old CLI flags functioning. Cargo.lock is not committed yet and dependency resolution is not fully pinned.

5. `ezwallpaper --dir <directory> list [--json]`: enumerate direct regular files matching image-like extensions (no network or wallpaper setter) and optionally emit JSON v1.
6. `ezwallpaper [source flags] fetch [--json]`: request one source wallpaper and return its local asset manifest without setting desktop. External consumers should prefer this over legacy fetch-and-apply.

## Opt-in Core-owned store (implemented)

ADR 0003 governs `crates/ezwallpaper-core/src/store.rs`. `WallpaperStore::init(root)` creates a version-marked, isolated directory; `open(root)` refuses unknown markers. A `cacache`-backed synchronous, streaming store accepts copies of local files under verified `sha256:<hex>` keys; inspect checks bytes and internal CAS integrity; export uses no-clobber staged publishing. The existing `--dir`, legacy command paths and JSON manifest v1 are unchanged. The verified owned-store `list` supports optional `--json` output with its own `schema_version: 1` and content ID/size `entries` for scripts and non-Rust integrations. This is not path-oriented WallpaperManifest v1. Human text remains the default; inventory never changes managed files. Deletion is implemented **only** inside an initialized store (ADR 0013): admission evicts least-recently-used unpinned entries when an opt-in, version-marked policy file is set, and an explicit `store gc --apply` performs the same LRU ranking under the same store lock; both refuse when access times are unreadable or evidently unmaintained, and `store gc` (the default, read-only) reports candidates with atime values, reasons and protected pins. On Linux, verification reads open blobs with `O_NOATIME` so `list`, `inspect`, recency analysis and GC checks do not refresh the atime they rank by; `export` remains a real access. Recency analysis fails closed when the store filesystem is mounted `noatime` or on Windows, where access-time updates are disabled by default. There is no background collector, no daemon, no expiry, no auto-import and no migration. Recency is the CAS blob's access time, which tracks explicit export access rather than on-screen use because rotation never opens the store. Existing files' ownership and global power-loss durability are not guaranteed for hostile concurrent filesystem actors.

## Provider source capability expansion (ADR 0005)

`src/main.rs` configures a bounded Core provider request using `--count`, `--orientation`, `--query`, `--page`, `--bing-offset` and `--min-width/--min-height`; existing flag-only defaults still acquire one image. Bing supports only recent entries and cannot honor search/orientation/min-size; Pexels and Wallhaven use provider-reported dimensions to filter before image download, not decoded pixels. Wallhaven requests SFW purity and general category; live upstream conformance and exact image dimensions remain unassessed. Fetch subcommand always avoids desktop side effects and uses the unmodified JSON v1 manifest; local content-ID de-duplication is available separately. Network retries are bounded, source URL origins are restricted to HTTPS provider CDNs, and downloads keep staged publish behavior. Key/file env credentials do not enter logs.

Future content decoding, orientation-aware transformations and virtual/physical pixel verification remain Issue #53/#59. Hourly no-repeat selection is Issue #54; this provider work does not imply that repeated Bing fetches change image content.

## Optional sequential provider batch byte budget (Issue #79)

Bing, Pexels and Wallhaven retain the existing **64 MiB per-response streaming cap** by default. A Core caller may additionally set `with_max_batch_download_bytes(positive_u64)` on any of the three builders. During one synchronous `get_img(count)` invocation, each completed image contributes its **actual transferred bytes** to the cumulative counter. Before the next image request the effective stream limit is `min(per_download_limit, remaining_batch_bytes)`. An exhausted budget rejects a further download; an oversized, empty or interrupted stream is never published and its temporary stage is removed. Already completed images from earlier in the same batch remain published on a later-image failure, matching existing per-file behavior.

This is **not** a global or concurrently shared in-flight reservation: a second `get_img` invocation, a different provider or another process has a separate budget. It also does not count interrupted staging attempts toward future calls. The CLI `--max-download-bytes` sets the per-response cap; optional `--max-batch-download-bytes` sets the sequential completed-image budget. Neither flag imposes Core-owned-store retention or Issue #57's 500 MB persistent pool quota. JSON manifests, defaults, deletion and desktop behavior remain unchanged.


## Explicit recursive local catalog (ADR 0007)

The legacy `WallpaperManager::list_local` and CLI `list` remain immediate-directory, link-skipping, extension-filtered views. Opt-in `list_local_recursive(root, follow_symlinks)` and `ezwallpaper --dir ROOT list --recursive [--follow-symlinks] [--json]` walk nested directories inside a canonical allowed root. Links are ignored unless explicitly enabled; outside-root/broken targets fail the enumeration, canonical directory identities break cycles, and canonical file paths are deduplicated and sorted. Limits: 4,096 distinct directories and 100,000 entries. The output remains non-decoded `WallpaperAsset` or JSON manifest v1. Symlink resolution is best-effort against concurrent filesystem mutation, not suitable as a privileged sandbox; no network, desktop or storage side effect is introduced.

## Optional bounded image probing and static derivatives (ADR 0006)

`crates/ezwallpaper-core/src/image_assets.rs` provides explicit opt-in `probe_image` and `derive_image` APIs. The CLI exposes `probe <file> --json` and `derive <source> <new-destination> --width/--height --fit cover|contain --format png|jpeg --json`. Input is content-sniffed/actually decoded with image-rs, limited to PNG/JPEG/WebP/BMP; EXIF orientation is applied before display dimensions and cover/contain transformations. Core does not need a desktop session or modify originals; outputs are staged and published without overwriting an existing destination.

New JSON probe/derivative contracts have their own schema version, separate from WallpaperManifest v1. Input bound: 64 MiB, 16,384 edge, 32 million pixels. Output bound: 8,192 edge, 16 million pixels. Decoder `max_alloc` is best-effort; hostile filesystem races and deterministic derivative cache/history remain unassessed. No default catalog decoding, default symlink-follow recursion or privileged background export is implied. Optional rooted recursion is implemented separately by ADR 0007. SDDM/Plymouth consumer policy remains Issue #56.

## Headless content-ID rotation proposals (ADR 0008)

Core now exposes `plan_rotation` for pure per-output, content-ID-based UTC epoch selection. It accepts candidate IDs and an explicit `RotationState` (JSON schema_version 1), removes duplicate candidate IDs, manages a deterministic shuffle bag without adjacent repeats and returns an unchanged/degraded status for repeated epochs, empty or single-current pools. It never calls the clock, reads files, persists state or runs desktop/Noctalia commands. The caller must acknowledge a successful apply before persisting `proposed_state`; returning a plan is not evidence of pixels changing. This isolated Core building block is **implemented**, while CLI profile parsing, cross-process locking, atomic on-disk state, timers, download replenishment and physical dual-output verification remain **planned** under Issues #54 and #59.


## Cross-desktop Adapter Pattern — Noctalia and native/GNOME/Plasma/swaybg/LXQt/feh one-shot (ADR 0010)

**Historical code-audited upstream selection (2026-10-28):** [source-level WallpaperBackend assessment](architecture/backend-upstream-selection-83.md) was a selection proposal when Noctalia was the only rotation backend; subsequent [Issue #108](https://github.com/pkking/ezwallpaper/issues/108) implemented explicit existing-daemon wpaperd on pinned release 1.3.0. **Correction from released client code (2026-10-31):** hyprpaper still uses Hyprwire v2 internally, **but Hyprland v0.57.0's `hyprctl hyprpaper wallpaper/listactive` is itself a working Hyprwire v2 client implementation** (source: [`Hyprpaper.cpp` `doWallpaper` / `doListActive`](https://github.com/hyprwm/Hyprland/blob/0aa6745f705f2c4b0a5004eb019ef76e5bbdb426/hyprctl/src/hyprpaper/Hyprpaper.cpp#L55-L184)). The earlier assessment conflated deletion of the old text socket protocol with removal of the user-facing `hyprctl` commands. Matching pinned [hyprpaper v0.8.4 `IPC.cpp`](https://github.com/hyprwm/hyprpaper/blob/20fc0fa6c2056c388a4cd69cb394a9f989dd27c0/src/ipc/IPC.cpp#L60-L165) confirms a v2 server and independent `status` path snapshot, **not** actual screenshot pixels. Future opt-in can prioritize the installed `hyprctl` instead of adding a Hyprwire Rust crate, subject to exact installed version, comma-delimited argv safety, subprocess timeout, monitor/path unique readback and compositor test; **no new runtime adapter implemented or approved**. The original wpaperd `SetWallpaper` async/readback finding still applies, Linux UDA `get_wallpaper` is not implemented and awww is BLOCKED_SOURCE pending fixed current Codeberg source. This historical selection report itself did not modify the diagram; the later wpaperd implementation updated the canonical SVG in its own PR.



The existing CLI has a concrete desktop adapter dispatcher in `src/setter.rs`. GNOME/Plasma/Linux-WM/native one-shot `apply` paths are implemented, whereas the previously Noctalia-hardcoded `src/rotation_cli.rs::run_rotation` now obtains a Noctalia-backed `dyn WallpaperBackend` from a small CLI registry and only commits state when `wallpaper-get` confirms `PathObserved`. B1 implements a **private CLI-owned** `WallpaperBackend` trait, capability preflight and minimal **Noctalia-default rotation registry**. The legacy one-shot `setter.rs` now delegates into `NoctaliaBackend::apply_one_shot(path, Option<&str>)`: `None` preserves the original global Noctalia `wallpaper-set <path>` / `wallpaper-get` IPC with **no connector argument**; `Some(connector)` preserves explicitly named output IPC. This is an inherent compatibility entry point, **not** a global-target overload of `WallpaperBackend::apply`, which remains named-output-only for rotation. Both forms preserve v5 exact-path confirmation before `PathObserved`, and neither proves real pixels. No rotation state, output mapping or default selection changes. B2 adds `src/backend/gnome.rs` as a **GlobalOnly/CommandAccepted** concrete port that is invoked only by the existing GNOME one-shot `setter.rs` facade; `picture-uri` and optional writable `picture-uri-dark` are set through the unchanged GSettings argv protocol. Plasma one-shot now delegates `qdbus6` / `qdbus` through `src/backend/plasma.rs` using its existing JSON-escaped all-desktops Plasma script. GNOME and Plasma declare **GlobalOnly/CommandAccepted**; neither promises independent named-output mapping, a wallpaper path readback or pixel proof. The existing Swaybg `swaybg -i` launcher is now a separately implemented `src/backend/swaybg.rs` **GlobalOnly/CommandAccepted** adapter: it retains the 150ms early-exit probe, returns only **LaunchedUnverified**, does not discover outputs or supervise an owned renderer, and has no path readback. The previous global one-shot Sway selection remains unchanged. Existing LXQt `pcmanfm-qt -w` one-shot is extracted to `src/backend/lxqt.rs` using the original lossy path conversion and synchronous command status/error behavior, and returns only `Submitted`. Its capability is `GlobalOnly / CommandAccepted`; no per-output identifiers, acknowledged state writes, persistent renderer ownership or physical screen verification are introduced. The pre-existing X11 fallback `feh --bg-fill` one-shot is now implemented through its own `src/backend/feh.rs` **GlobalOnly/CommandAccepted** port, retaining the original synchronous command, argv, lossy path conversion, error propagation and **Submitted** only. X11 detection and priority remain unchanged; feh has no independent output addressing, wallpaper path readback or physically validated pixels. The remaining generic `wallpaper::set_from_path` call for Windows/macOS and selected Linux desktop fallbacks is now a dedicated `src/backend/native.rs` `NativeBackend`, with unchanged UTF-8-only path conversion, synchronous API call, original error strings and `Submitted` result. It declares `GlobalOnly / CommandAccepted` and rejects named output before any native side effect; the per-platform wallpaper appearance and physical display pixels are not verified by headless CI. `setter.rs` retains pre-existing OS/DE selection and regular-file preflight. `registry.rs` keeps Noctalia as the default but allows explicitly selected, already-running wpaperd on Linux Wayland when its per-output inventory and path-readback contract pass. No implicit fallback or daemon management is added. Current Sway and experimental niri/Noctalia virtual-screen CI do not validate GNOME/Plasma/Hyprpaper production rotation.

[ADR 0010](adr/0010-wallpaper-backend-adapter-contract.md), approved under [Issue #83](https://github.com/pkking/ezwallpaper/issues/83), specifies the planned migration:

```text
                      ezwallpaper-core
                     (pure, headless)
                            ▲
                            │ plan_rotation/content IDs
                       CLI Rotation Controller
                     (epochs/lock/state/commit)
                            │ depends only on interface
                            ▼
                WallpaperBackend port (IMPLEMENTED)
            BackendCapabilities + typed ApplyStatus
                            ▲
                            │ provided by tiny registry
             ┌──────────────┼────────────────┐
             │              │                │
  Noctalia IPC + wpaperd   native/GNOME/Plasma/swaybg/LXQt/feh   Hyprpaper
  (DEFAULT + EXPLICIT)         (ONE-SHOT ONLY)              (PLANNED)
                            │
             Sway per-output/lifecycle + Portal (PLANNED)
```

Each adapter's *implementation* owns desktop-specific D-Bus, CLI invocation, per-monitor identities, readback, session and renderer lifetime. `Rotation Controller` may never import command/process APIs or concrete DE modules; Core remains strictly independent. Registry may know adapter identifiers/capabilities but must not become another all-desktop command dispatcher.

The minimum capability contract distinguishes **global-only** from **per-output** (with explicit backend-specific output IDs), exact-path readback from mere command acceptance, and whether the adapter owns a persistent renderer. Prior to any mutation the registry/controller must reject a two-output profile routed to a global-only native/GNOME/Plasma/swaybg/LXQt/feh/Portal adapter. An ambiguous Wayland renderer selection must fail rather than start a competing `swaybg` alongside Noctalia/Hyprpaper.

**Evidence safety:** `Submitted` or `LaunchedUnverified` is insufficient to advance automated rotation state. Only exact-path `PathObserved` qualifies under current semantics; `PixelVerified` requires independently captured compositor/native display evidence. Never manufacture a path-readback for a desktop incapable of reporting one. A single-image/global-only backend can still support opt-in one-shot `apply` with honest `Submitted` status, even if it is not eligible for automated per-monitor rotation.

**Migration sequence:** architectural ADR #84 first; B1 moves v5 Noctalia protocol to `src/backend/noctalia.rs`, injects `WallpaperBackend` into the existing Controller, and shares the same implementation with the one-shot `setter.rs` facade. Existing JSON v1 and #82 minute bucket/commit semantics remain unchanged. Generic wallpaper-rs native, GNOME GSettings, Plasma qdbus6/qdbus, LXQt pcmanfm-qt and X11 feh global-only one-shot paths have separately extracted modules and fake-command unit tests. Plasma per-output/acknowledged rotation, Sway, Hyprpaper and optional Portal remain separate future developments requiring their own tests. No new DE support is claimed until each PR and real desktop evidence exists.

The solid interface/registry/Noctalia blocks in `docs/architecture.svg` correspond to this B1 Rust implementation; the dashed remaining DE blocks represent only the future *target*, not executable source. No systemd timers, user profiles, OS desktop settings, native displays or login sessions are mutated by this architecture decision.

## Explicit wpaperd existing-daemon backend (user Decision A, Issue #108)

Implementation: `src/backend/wpaperd.rs` uses only the already-running session's Unix socket and the released [wpaperd 1.3.0 code](https://github.com/danyspin97/wpaperd/tree/9e71fdd10e1f2d94532edaf0f54402aac3c0b01c) JSON request/response shapes. `src/backend/registry.rs` exposes `RotationBackend::{Noctalia,Wpaperd}` to `rotate next --rotation-backend wpaperd`; the **omitted/default selector remains Noctalia**. The CLI never installs/starts/stops wpaperd, kills any process or attempts a fallback, and all preview calls remain offline. Windows/macOS builds do not import Unix APIs.

Read-only `AllWallpapers` output inventory is fetched at backend creation, then the port validates the entire profile's output names **before state/lock creation or any mutation**. Every actual `SetWallpaper` contains exactly one named monitor (an empty monitor array in wpaperd would broadcast); the adapter canonicalizes and validates the local image path, sends structured JSON to the existing socket, requires `SetWallpaper: Ok`, then independently polls `CurrentWallpaper(monitor)` for the exact canonical path. Any unknown target, missing daemon, remote error, malformed/oversized reply, path mismatch or timeout fails closed without claiming `PathObserved`. The daemon's asynchronous decoder can make `Ok` precede path observation, and path observation **does not prove compositor pixels**.

wpaperd uses `rotation-wpaperd-v1.json` by default plus a backend-qualified profile identity. The existing Noctalia `rotation-v1.json`, its hourly epoch semantics, JSON schema v1 and default desktop setter remain unchanged. Explicit attempts to reuse a conflicting `--state` file fail identity validation instead of silently cross-committing. User owns renderer/scheduler exclusivity: offline fake-socket tests do not prove rendering. **Subsequent independent native evidence does:** [PR #113 exact-head CI #41134580160](https://github.com/pkking/ezwallpaper/actions/runs/41134580160) passed all eight jobs using pinned wpaperd 1.3.0 (`9e71fdd10e1f2d94532edaf0f54402aac3c0b01c`) under Sway 1.9 with isolated `HEADLESS-1`/ `HEADLESS-2` virtual outputs. [Source code](../tests/e2e/sway/wpaperd_native.py), [artifacts](https://github.com/pkking/ezwallpaper/actions/runs/41134580160/artifacts/13017260091) and [completed execution plan](exec-plans/completed/2026-10-30-wpaperd-native-dual-e2e.md) record independent native `AllWallpapers`/`CurrentWallpaper`, initial real framebuffer red/blue then rotated green/unchanged-blue and 76,800/76,800 matching RGB pixels per output. Missing daemon and unknown output fail without state creation. This is **VIRTUAL_FRAMEBUFFER_VERIFIED** for the pinned wpaperd/Sway pair, not actual GPU/physical monitors, 4K, hotplug, competing renderers, user login sessions or restart recovery; those remain **UNASSESSED**. Production `PathObserved` still denotes a daemon path, not verified pixels on a user's screen.

## Opt-in durable Noctalia rotation (ADR 0009)

The CLI `rotate next --profile FILE [--apply] [--json]` consumes separate output pools from a strict versioned JSON profile and calls the pure `plan_rotation` Core API. Default preview is read-only and never modifies desktop or creates state. Explicit `--apply` confines application to the previously implemented Noctalia v5 IPC, holds a cooperating-process advisory file lock, verifies the selected content hash again and atomically persists the acknowledged per-output state only after `PathObserved` readback. Per-output updates preserve confirmed work when a later output fails. State is local to the user (Linux XDG state directory by default), has a versioned profile identity, and is not automatically migrated or cleaned. systemd user service/timer examples are opt-in documentation, not installed or enabled. This boundary retains Noctalia as the rendering authority and does not prove actual niri/dual-display pixels, which require Issue #59. Live provider refills and dynamic output detection remain future work; a trusted user is responsible for disabling competing Noctalia wallpaper automation.

## Opt-in wallpaper change records (ADR 0011, Issue #56)

The CLI optionally accepts `rotate next --profile FILE --apply --events-dir EXISTING_DIR`. The directory must already exist; no event files are created by a preview. After exact-path IPC readback, each output's authoritative rotation state is persisted, then a versioned `<output>.json` change file is atomically replaced under the same rotation lock. Earlier outputs remain published after later failures; repeated same-epoch applies neither reapply nor publish again. A crash between the state and event writes can temporarily leave an event missing or stale. On a same-bucket retry, the controller repairs a missing or mismatched event **only** if the acknowledged content ID remains available with the same bytes and the Noctalia/wpaperd backend independently reports that exact current path; no wallpaper-set is repeated, and a valid existing event remains unchanged. Missing assets, external wallpaper changes, unsupported readback or a backward clock do not fabricate older event evidence. This is conservative retry reconciliation, not a cross-file atomic commit. Event paths are local user-writable data, **not** a privileged import contract or pixel evidence. The existing read-only `scripts/read_wallpaper_events.py --events-dir DIR --output DP-1 --output HDMI-A-1 --epoch N` validates both selected per-output event records under one opened directory inode and now rereads them before returning `complete: true`; a same-epoch write during the read is refused. This remains a best-effort consistent read of separately atomic files, **not** a cross-output atomic commit or future-stability guarantee. Privileged SDDM/Plymouth use still requires independently enforced root-owned trust and source verification.

## Optional niri output inventory preflight (Issue #55)

When `rotate next --apply --require-niri-outputs` is explicitly selected
with the default Noctalia rotation backend, the CLI queries the running
compositor using `niri msg --json outputs` **before** creating state/lock
directories and **again after acquiring the state lock**, before any
wallpaper-set command. Both checks use the exact same parsed profile
connector names; a concurrently replaced profile is never silently reloaded.
Only connectors present, enabled (`current_mode`), and mapped (`logical`)
in niri's returned connector-to-output JSON inventory may proceed.
Missing/stale/malformed output data, IPC failure and timeout fail closed;
a failed second check may leave an empty state/lock directory but cannot
apply a wallpaper or advance state. Both queries are read-only.
This is an opt-in guard for niri + Noctalia, not implicit hotplug handling,
compositor ownership, or pixel verification. Each selected output is checked
again immediately before its own Noctalia wallpaper-set operation; a target
disconnected after the lock-held check fails closed without applying to that
target. Earlier outputs may already have been acknowledged and committed,
and hotplug may still occur after the last read-only check. Noctalia path
readback remains the final acknowledgement boundary.

Schema/CLI evidence: [niri v26.04 Output struct](https://github.com/niri-wm/niri/blob/v26.04/niri-ipc/src/lib.rs),
[niri v26.04 JSON output rendering](https://github.com/niri-wm/niri/blob/v26.04/src/ipc/client.rs).
