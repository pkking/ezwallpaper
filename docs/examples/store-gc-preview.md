# Owned CAS explicit GC and read-only plan (Issue #57)

Use only a separately initialized `ezwallpaper store --root` directory
(ADR 0003), never the legacy `--dir` or a user-managed Pictures folder.
Both the plan and the deletion work inside that store only.

## Read-only plan

```sh
ezwallpaper store --root ./managed-wallpapers gc --dry-run
ezwallpaper store --root ./managed-wallpapers gc --max-bytes 500000000 --json
ezwallpaper store --root ./managed-wallpapers gc-preview \
  --max-bytes 500000000 --pin sha256:<64-hex-digest> --json
```

`gc` without `--apply` (or with `--dry-run`) is read-only: it verifies the
inventory, reads the CAS blob access time, and reports what it would do. It
never modifies files, the index or store metadata. `--max-bytes` defaults to
the policy's `max_bytes`; without a policy it is required.

## Explicit deletion

```sh
ezwallpaper store --root ./managed-wallpapers gc --apply
```

Deletion happens only with `--apply`. Under the store-scoped lock the command
recomputes the plan from the current inventory; a previously printed plan is
not trusted − then removes the index row before its blob. It refuses to apply
when access times are unreadable or evidently unmaintained, and it reports a
half-failure instead of claiming reclaimed space.

## Ranking and pins

Candidates are ordered by the same recency ranking admission-time eviction
uses: the CAS blob's access time, effective value `max(atime, mtime)`, with the
content ID as a deterministic tie-breaker. Policy `pinned` IDs and any explicit
`--pin` always outrank recency and are never deleted. A selected candidate's
report carries `accessed_millis`, `effective_millis` and a `reason`.

The report fields are `status` (`READ_ONLY_GC_PREVIEW` or `GC_APPLIED`),
`verified_total_bytes`, `protected_pinned_ids`, `suggested_candidates`,
`suggested_reclaim_bytes`, `estimated_remaining_bytes`,
`remaining_over_budget_bytes`, `analyzable`, `recency_reason`,
`deletes_performed` and `active_references_verified`.

## Limits

`active_references_verified` is always false: only the CAS blob's atime and
explicit/policy pins are considered. Rotation does not read from the store and
many filesystems (`relatime`, `noatime`, NTFS) do not maintain access times, so
recency can be wrong for content that is actually in use. ADR 0013 records
this as an accepted limitation. On Linux the verification reads of `list`,
`inspect`, `store recency` and `store gc` open blobs with `O_NOATIME`, so they
do not raise the atime they rank by; `export` still updates it. Recency analysis
fails closed (`analyzable=false`, deletion refused) when the store filesystem
is mounted `noatime` on Linux or when running on Windows, where access-time
updates are disabled by default. Unknown external consumer references and
anything outside this store are never protected by this command.
