use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use ezwallpaper_core::{
    derive_image, probe_image, store::EvictionPolicy, store::StoreGcPreview, store::StorePolicy,
    BingProvider, DerivedFormat, FitMode, GetImgUrl, Orientation, PexelProvider, StoreInventory,
    WallhavenProvider, WallpaperAsset, WallpaperManager, WallpaperManifest, WallpaperStore,
};
use log::debug;
use std::path::PathBuf;
use std::str::FromStr;

mod backend;
mod niri_outputs;
mod rotation_cli;
mod rotation_event;
mod setter;

const DEFAULT_RESOLUTION: &str = "UHD";
const DEFAULT_LOCALE: &str = "zh-CN";
const DEFAULT_BACKEND: &str = "bing";

/// Fetch, manage and apply wallpapers.
#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Picture resolution for Bing.
    #[arg(short, long, default_value_t = DEFAULT_RESOLUTION.to_string())]
    resolution: String,

    /// Locale used for image lookup.
    #[arg(short, long, default_value_t = DEFAULT_LOCALE.to_string())]
    locale: String,

    /// Directory to store downloaded pictures.
    #[arg(short, long, default_value_t = dirs::picture_dir()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string()))]
    dir: String,

    /// Image source: bing, pexel or wallhaven.
    #[arg(short, long, default_value_t = DEFAULT_BACKEND.to_string())]
    backend: String,

    /// Pexels API token, only used with pexel source.
    #[arg(long, default_value_t = String::from(""))]
    token: String,

    /// Number of wallpapers to retrieve, bounded by provider.
    #[arg(long, default_value_t = 1)]
    count: u32,

    /// Source image orientation: landscape or portrait (Pexels, Wallhaven only).
    #[arg(long)]
    orientation: Option<String>,

    /// Search query (Pexels and Wallhaven only).
    #[arg(long)]
    query: Option<String>,

    /// First result page, 1..20 (Pexels and Wallhaven only).
    #[arg(long, default_value_t = 1)]
    page: u32,

    /// Bing recent daily-image offset, 0..7.
    #[arg(long, default_value_t = 0)]
    bing_offset: i32,

    /// Minimum reported source pixel width (Pexels and Wallhaven).
    #[arg(long, requires = "min_height")]
    min_width: Option<u32>,

    /// Minimum reported source pixel height (Pexels and Wallhaven).
    #[arg(long, requires = "min_width")]
    min_height: Option<u32>,

    /// Read Pexels token from a local file (or use EZWALLPAPER_PEXELS_TOKEN).
    #[arg(long, conflicts_with = "token")]
    token_file: Option<PathBuf>,

    /// Hard ceiling for each provider image response (default: 64 MiB); independent of CAS storage.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    max_download_bytes: Option<u64>,

    /// Limit completed image bytes in one sequential acquisition batch (not a disk quota).
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    max_batch_download_bytes: Option<u64>,

    /// Fetch without modifying the desktop.
    #[arg(long, default_value_t = false)]
    download_only: bool,

    /// Desktop setter: auto preserves legacy selection; noctalia uses native v5 IPC.
    #[arg(long, value_enum, default_value_t = setter::Setter::Auto)]
    setter: setter::Setter,

    /// Noctalia output connector (for example DP-1); requires --setter noctalia.
    #[arg(long, requires = "setter")]
    output: Option<String>,

    #[command(subcommand)]
    command: Option<CliCommand>,
}

#[derive(Subcommand, Debug)]
enum CliCommand {
    /// Show OS, desktop session and available wallpaper adapter without side effects.
    Doctor,
    /// List locally available wallpaper files without network or desktop changes.
    List {
        /// Emit a machine-readable JSON v1 asset manifest.
        #[arg(long)]
        json: bool,
        /// Recursively inspect nested directories without following links by default.
        #[arg(long)]
        recursive: bool,
        /// Follow links only within the canonical catalog root; requires --recursive.
        #[arg(long, requires = "recursive")]
        follow_symlinks: bool,
    },
    /// Print the SHA-256 identity of an existing local file without modifying it.
    Hash {
        /// Path to the existing local file.
        path: PathBuf,
    },
    /// Fetch from Bing/Pexels but do not apply; useful for other OS consumers.
    Fetch {
        /// Emit a machine-readable JSON v1 asset manifest.
        #[arg(long)]
        json: bool,
    },
    /// Decode a local image and print actual pixel geometry/format without changing it.
    Probe {
        path: PathBuf,
        /// Emit versioned JSON metadata (separate from WallpaperManifest v1).
        #[arg(long)]
        json: bool,
    },
    /// Convert a local image to a NEW output with EXIF orientation normalization.
    Derive {
        source: PathBuf,
        destination: PathBuf,
        /// Target physical pixel width.
        #[arg(long)]
        width: u32,
        /// Target physical pixel height.
        #[arg(long)]
        height: u32,
        /// Cover crops; contain letterboxes without stretching.
        #[arg(long, default_value = "cover")]
        fit: String,
        /// Output format: png or jpeg.
        #[arg(long, default_value = "png")]
        format: String,
        /// Emit versioned JSON metadata.
        #[arg(long)]
        json: bool,
    },
    /// Explicitly manage an independent, Core-owned content store.
    Store {
        /// Separate managed directory, never the legacy --dir output.
        #[arg(long)]
        root: PathBuf,
        #[command(subcommand)]
        operation: StoreOperation,
    },
    /// Explicit, offline multi-output wallpaper rotation (preview by default).
    Rotate {
        #[command(subcommand)]
        operation: RotateOperation,
    },
    /// Apply a pre-existing local file without network requests.
    Apply {
        /// Absolute or relative path to an existing wallpaper image.
        path: PathBuf,
    },
}

#[derive(Subcommand, Debug)]
enum RotateOperation {
    /// Plan the current UTC-minute bucket wallpaper choice; apply via an explicit backend.
    Next {
        /// Versioned JSON profile declaring backend-specific output names and image pools.
        #[arg(long)]
        profile: PathBuf,
        /// Optional state file; defaults to the user's XDG state directory.
        #[arg(long)]
        state: Option<PathBuf>,
        /// Explicitly apply through the selected existing wallpaper backend.
        #[arg(long, conflicts_with = "dry_run")]
        apply: bool,
        /// Preview only (default); never creates state files or changes a wallpaper.
        #[arg(long)]
        dry_run: bool,
        /// Opt-in running wpaperd; default remains Noctalia v5. Never starts a daemon.
        #[arg(long, value_enum, default_value_t = backend::registry::RotationBackend::Noctalia)]
        rotation_backend: backend::registry::RotationBackend,
        /// Replan even if this UTC epoch has already been acknowledged.
        #[arg(long)]
        force: bool,
        /// Override the UTC interval bucket for deterministic preview; not available with --apply.
        #[arg(long)]
        epoch: Option<i64>,
        /// Positive UTC bucket interval in minutes; omitted retains the legacy hourly behavior.
        #[arg(long, default_value_t = 60)]
        interval_minutes: u64,
        /// Print machine-readable output, separately versioned from wallpaper manifest.
        #[arg(long)]
        json: bool,
        /// Apply only: atomically publish one acknowledged JSON event per output
        /// in an existing user-owned directory (never installs privileged hooks).
        #[arg(long, requires = "apply")]
        events_dir: Option<PathBuf>,
        /// Apply only: fail before any wallpaper IPC unless all named outputs
        /// are enabled in this niri compositor (Noctalia backend only).
        #[arg(long, requires = "apply")]
        require_niri_outputs: bool,
    },
}

#[derive(Subcommand, Debug)]
enum StoreOperation {
    /// Initialize a new (or empty) managed directory.
    Init,
    /// List verified unique content IDs and sizes without modifying storage.
    List {
        /// Emit a separately versioned machine-readable store inventory.
        #[arg(long)]
        json: bool,
    },
    /// Read-only GC plan using the shared LRU ranking (legacy name for
    /// `store gc --dry-run`).
    GcPreview {
        /// Requested capacity target in bytes.
        #[arg(long)]
        max_bytes: u64,
        /// Explicit content IDs to protect (must exist in the verified store).
        #[arg(long = "pin")]
        pinned: Vec<String>,
        /// Print a versioned JSON read-only report.
        #[arg(long)]
        json: bool,
    },
    /// Explicit garbage collection: a read-only plan unless --apply is given.
    Gc {
        /// Requested capacity target in bytes; defaults to the policy max_bytes.
        #[arg(long)]
        max_bytes: Option<u64>,
        /// Explicit content IDs to protect (must exist in the verified store).
        #[arg(long = "pin")]
        pinned: Vec<String>,
        /// Report the plan without deleting anything (the default).
        #[arg(long, conflicts_with = "apply")]
        dry_run: bool,
        /// Delete the plan's candidates. Nothing is removed without this flag.
        #[arg(long, conflicts_with = "dry_run")]
        apply: bool,
        /// Print a versioned JSON report.
        #[arg(long)]
        json: bool,
    },
    /// Copy a local wallpaper into the content-addressable store.
    ///
    /// Honours the opt-in policy: when the store is full, least-recently-used
    /// unpinned entries are evicted first.
    Import { path: PathBuf },
    /// Manage the opt-in retention policy (capacity plus LRU eviction).
    Policy {
        #[command(subcommand)]
        operation: PolicyOperation,
    },
    /// Rank verified entries by access recency without modifying storage.
    Recency {
        /// Print a versioned JSON report.
        #[arg(long)]
        json: bool,
    },
    /// Read and verify a saved SHA-256 content ID.
    Inspect { content_id: String },
    /// Export to a new file without replacing an existing path.
    Export { content_id: String, path: PathBuf },
}

#[derive(Subcommand, Debug)]
enum PolicyOperation {
    /// Write or replace the opt-in policy. This is the only way to enable eviction.
    Set {
        /// Capacity over unique verified payload bytes.
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        max_bytes: u64,
        /// Durable content ID that eviction must never remove; repeatable.
        #[arg(long = "pin")]
        pinned: Vec<String>,
        /// Print a versioned JSON confirmation.
        #[arg(long)]
        json: bool,
    },
    /// Print the current policy; fails when the store has none.
    Show {
        /// Print a versioned JSON report.
        #[arg(long)]
        json: bool,
    },
    /// Remove the policy so the store stops evicting; idempotent.
    Clear,
}

fn print_gc_report(report: &StoreGcPreview, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(report)?);
        return Ok(());
    }
    println!(
        "verified={} bytes, protected_pins={} bytes, candidates={} bytes ({} entries), remaining_over_budget={} bytes{}",
        report.verified_total_bytes,
        report.protected_pinned_bytes,
        report.suggested_reclaim_bytes,
        report.suggested_candidates.len(),
        report.remaining_over_budget_bytes,
        if report.deletes_performed {
            " (deleted)"
        } else {
            " (read-only)"
        }
    );
    if !report.analyzable {
        println!(
            "analyzable=false: {}",
            report
                .recency_reason
                .as_deref()
                .unwrap_or("access times are not usable")
        );
    }
    for entry in &report.suggested_candidates {
        println!(
            "{}\t{} bytes\teffective_millis={}\t{}",
            entry.content_id, entry.size_bytes, entry.effective_millis, entry.reason
        );
    }
    Ok(())
}

fn run_store(root: &std::path::Path, operation: &StoreOperation) -> Result<()> {
    if matches!(operation, StoreOperation::Init) {
        WallpaperStore::init(root)?;
        println!("initialized {}", root.display());
        return Ok(());
    }
    let store = WallpaperStore::open(root)?;
    match operation {
        StoreOperation::Init => unreachable!("handled before store open"),
        StoreOperation::List { json } => {
            // Verify the whole inventory before printing any results.
            let entries = store.list()?;
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&StoreInventory::new(&entries))?
                );
            } else {
                for entry in entries {
                    println!("{}\t{} bytes", entry.content_id, entry.size_bytes);
                }
            }
        }
        StoreOperation::GcPreview {
            max_bytes,
            pinned,
            json,
        } => {
            let preview = store.preview_gc(*max_bytes, pinned)?;
            print_gc_report(&preview, *json)?;
        }
        StoreOperation::Gc {
            max_bytes,
            pinned,
            dry_run: _,
            apply,
            json,
        } => {
            let limit = match max_bytes {
                Some(limit) => *limit,
                None => {
                    store
                        .policy()?
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "--max-bytes is required when the store has no retention policy"
                            )
                        })?
                        .max_bytes
                }
            };
            let report = if *apply {
                store.apply_gc(limit, pinned)?
            } else {
                store.preview_gc(limit, pinned)?
            };
            print_gc_report(&report, *json)?;
        }
        StoreOperation::Import { path } => {
            let outcome = store.import_file_with_policy(path)?;
            for entry in &outcome.evicted {
                eprintln!(
                    "evicted {} ({} bytes) to honour the store policy",
                    entry.content_id, entry.size_bytes
                );
            }
            println!("{}", outcome.imported.content_id);
        }
        StoreOperation::Policy { operation } => match operation {
            PolicyOperation::Set {
                max_bytes,
                pinned,
                json,
            } => {
                let policy = StorePolicy {
                    schema_version: 1,
                    max_bytes: *max_bytes,
                    eviction: EvictionPolicy::Lru,
                    pinned: pinned.clone(),
                };
                store.set_policy(&policy)?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&policy)?);
                } else {
                    println!(
                        "policy set: max_bytes={} eviction=lru pinned={}",
                        policy.max_bytes,
                        policy.pinned.len()
                    );
                }
            }
            PolicyOperation::Show { json } => {
                let policy = store
                    .policy()?
                    .ok_or_else(|| anyhow::anyhow!("this store has no retention policy"))?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&policy)?);
                } else {
                    println!(
                        "max_bytes={} eviction=lru pinned={}",
                        policy.max_bytes,
                        policy.pinned.len()
                    );
                    for id in &policy.pinned {
                        println!("pin\t{}", id);
                    }
                }
            }
            PolicyOperation::Clear => {
                store.clear_policy()?;
                println!("policy cleared");
            }
        },
        StoreOperation::Recency { json } => {
            let report = store.analyze_recency()?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "analyzable={} entries={} verified={} bytes{}",
                    report.analyzable,
                    report.entries.len(),
                    report.verified_total_bytes,
                    report
                        .reason
                        .as_deref()
                        .map(|reason| format!(" reason={}", reason))
                        .unwrap_or_default()
                );
                for entry in &report.entries {
                    println!(
                        "{}\t{} bytes\teffective_millis={}{}",
                        entry.content_id,
                        entry.size_bytes,
                        entry.effective_millis,
                        if entry.pinned { "\tPINNED" } else { "" }
                    );
                }
            }
            if !report.analyzable {
                anyhow::bail!("store recency is not analyzable; eviction would be unsafe");
            }
        }
        StoreOperation::Inspect { content_id } => {
            let entry = store.inspect(content_id)?;
            println!("{}\t{} bytes", entry.content_id, entry.size_bytes);
        }
        StoreOperation::Export { content_id, path } => {
            store.export(content_id, path)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

fn validate_credential_context(cli: &Args, pexels_env_present: bool) -> Result<()> {
    let provider_command =
        matches!(cli.command.as_ref(), Some(CliCommand::Fetch { .. })) || cli.command.is_none();
    if !provider_command
        && (!cli.token.is_empty() || cli.token_file.is_some() || pexels_env_present)
    {
        bail!("Pexels credential options are only valid for provider subcommands");
    }
    Ok(())
}

fn validate_batch_budget_context(cli: &Args) -> Result<()> {
    if cli.max_batch_download_bytes.is_some()
        && !matches!(cli.command.as_ref(), Some(CliCommand::Fetch { .. }))
        && cli.command.is_some()
    {
        bail!("--max-batch-download-bytes is only valid for acquisition");
    }
    Ok(())
}

fn read_pexels_token(cli: &Args) -> Result<String> {
    if !cli.token.is_empty() {
        return Ok(cli.token.clone());
    }
    if let Some(file) = &cli.token_file {
        let metadata = std::fs::symlink_metadata(file)?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            bail!("Pexels token file must be a regular non-symlink file");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                bail!("Pexels token file must not be accessible by group or others (chmod 600)");
            }
        }
        let token = std::fs::read_to_string(file)?;
        return Ok(token.trim().to_owned());
    }
    Ok(std::env::var("EZWALLPAPER_PEXELS_TOKEN").unwrap_or_default())
}

fn build_provider(cli: &Args) -> Result<Box<dyn GetImgUrl>> {
    let orientation = cli
        .orientation
        .as_deref()
        .map(Orientation::from_str)
        .transpose()?;
    let min_size = cli.min_width.zip(cli.min_height);
    let max_download_bytes = cli.max_download_bytes.unwrap_or(64 * 1024 * 1024);
    if cli.count == 0 {
        bail!("--count must be at least one");
    }
    match cli.backend.as_str() {
        "bing" => {
            if orientation.is_some() || cli.query.is_some() || min_size.is_some() || cli.page != 1 {
                bail!("Bing does not support --orientation, --query, --page or minimum dimensions");
            }
            if cli.token_file.is_some() {
                bail!("--token-file is only supported for Pexels");
            }
            let mut provider = BingProvider::new()
                .with_zone(&cli.locale)?
                .with_resolution(&cli.resolution)?
                .with_time_offset(cli.bing_offset)
                .with_dir(&cli.dir)
                .with_max_download_bytes(max_download_bytes)?;
            if let Some(bytes) = cli.max_batch_download_bytes {
                provider = provider.with_max_batch_download_bytes(bytes)?;
            }
            Ok(Box::new(provider))
        }
        "pexel" => {
            if cli.resolution != DEFAULT_RESOLUTION {
                bail!(
                    "--resolution is a Bing-only setting; use --min-width/--min-height for Pexels"
                );
            }
            if cli.bing_offset != 0 {
                bail!("--bing-offset is only supported for Bing");
            }
            let mut provider = PexelProvider::new()
                .with_dir(&cli.dir)
                .with_token(&read_pexels_token(cli)?)?
                .with_zone(&cli.locale)?
                .with_page(cli.page)?
                .with_orientation(orientation.unwrap_or(Orientation::Landscape))
                .with_max_download_bytes(max_download_bytes)?;
            if let Some(bytes) = cli.max_batch_download_bytes {
                provider = provider.with_max_batch_download_bytes(bytes)?;
            }
            if let Some(query) = &cli.query {
                provider = provider.with_query(query)?;
            } else if orientation == Some(Orientation::Portrait) {
                provider = provider.with_query("portrait wallpaper")?;
            }
            if let Some((width, height)) = min_size {
                provider = provider.with_min_size(width, height)?;
            }
            Ok(Box::new(provider))
        }
        "wallhaven" => {
            if cli.resolution != DEFAULT_RESOLUTION || cli.locale != DEFAULT_LOCALE {
                bail!("Wallhaven does not support --resolution or --locale; use --min-width/--min-height");
            }
            if cli.bing_offset != 0 || cli.token_file.is_some() {
                bail!("--bing-offset and --token-file are not supported for Wallhaven");
            }
            let mut provider = WallhavenProvider::new()
                .with_dir(&cli.dir)
                .with_page(cli.page)?
                .with_orientation(orientation.unwrap_or(Orientation::Landscape))
                .with_max_download_bytes(max_download_bytes)?;
            if let Some(bytes) = cli.max_batch_download_bytes {
                provider = provider.with_max_batch_download_bytes(bytes)?;
            }
            if let Some(query) = &cli.query {
                provider = provider.with_query(query)?;
            }
            if let Some((width, height)) = min_size {
                provider = provider.with_min_size(width, height)?;
            }
            Ok(Box::new(provider))
        }
        _ => bail!("unsupported backend {}", cli.backend),
    }
}

fn main() -> Result<()> {
    let cli = Args::parse();
    validate_credential_context(&cli, std::env::var_os("EZWALLPAPER_PEXELS_TOKEN").is_some())?;
    validate_batch_budget_context(&cli)?;
    env_logger::init();

    let manager = WallpaperManager;
    match &cli.command {
        Some(CliCommand::Rotate {
            operation:
                RotateOperation::Next {
                    profile,
                    state,
                    apply,
                    dry_run: _,
                    force,
                    epoch,
                    interval_minutes,
                    json,
                    rotation_backend,
                    events_dir,
                    require_niri_outputs,
                },
        }) => {
            let results = rotation_cli::run_rotation(rotation_cli::RotationInvocation {
                profile_path: profile,
                state_override: state.as_deref(),
                epoch_override: *epoch,
                force: *force,
                apply: *apply,
                interval_minutes: *interval_minutes,
                choice: *rotation_backend,
                events_dir: events_dir.as_deref(),
                require_niri_outputs: *require_niri_outputs,
            })?;
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({"schema_version": 1, "outputs": results})
                    )?
                );
            } else {
                for result in &results {
                    println!("{:?}", result);
                }
            }
            return Ok(());
        }
        Some(CliCommand::Store { root, operation }) => {
            return run_store(root, operation);
        }
        Some(CliCommand::Doctor) => {
            println!(
                "{}",
                setter::Capability::detect_with(cli.setter, cli.output.as_deref())?.describe()
            );
            return Ok(());
        }
        Some(CliCommand::Apply { path }) => {
            let asset = manager.open_local(path)?;
            return apply_wallpaper(asset.path(), cli.setter, cli.output.as_deref());
        }
        Some(CliCommand::Probe { path, json }) => {
            let result = probe_image(path)?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{}: {}x{} {} orientation={}",
                    result.path.display(),
                    result.width,
                    result.height,
                    result.format,
                    result.orientation
                );
            }
            return Ok(());
        }
        Some(CliCommand::Derive {
            source,
            destination,
            width,
            height,
            fit,
            format,
            json,
        }) => {
            let result = derive_image(
                source,
                destination,
                *width,
                *height,
                FitMode::from_str(fit)?,
                DerivedFormat::from_str(format)?,
            )?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}", result.path.display());
            }
            return Ok(());
        }
        Some(CliCommand::List {
            json,
            recursive,
            follow_symlinks,
        }) => {
            let assets = if *recursive {
                manager.list_local_recursive(&cli.dir, *follow_symlinks)?
            } else {
                manager.list_local(&cli.dir)?
            };
            return print_assets(&assets, *json);
        }
        Some(CliCommand::Hash { path }) => {
            let asset = manager.open_local(path)?;
            println!("{}", manager.content_id(&asset)?);
            return Ok(());
        }
        Some(CliCommand::Fetch { json }) => {
            let provider = build_provider(&cli)?;
            let assets = manager.fetch(&cli.backend, provider.as_ref(), cli.count)?;
            return print_assets(&assets, *json);
        }
        None => {}
    }

    let provider = build_provider(&cli)?;
    let assets = manager.fetch(&cli.backend, provider.as_ref(), cli.count)?;
    if !cli.download_only {
        if let Some(asset) = assets.first() {
            apply_wallpaper(asset.path(), cli.setter, cli.output.as_deref())?;
        }
    }
    Ok(())
}

fn apply_wallpaper(
    path: &std::path::Path,
    setter: setter::Setter,
    output: Option<&str>,
) -> Result<()> {
    let capability = setter::Capability::detect_with(setter, output)?;
    debug!(
        "using wallpaper adapter {} for {}",
        capability.adapter(),
        path.display()
    );
    let outcome = capability.apply(path)?;
    if matches!(outcome, setter::ApplyStatus::PathObserved) {
        eprintln!("wallpaper path observed in Noctalia IPC (rendered pixels not verified)");
    }
    if matches!(outcome, setter::ApplyStatus::LaunchedUnverified) {
        eprintln!(
            "wallpaper command launched, but desktop application cannot be independently verified"
        );
    }
    Ok(())
}

fn print_assets(assets: &[WallpaperAsset], json: bool) -> Result<()> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&WallpaperManifest::new(assets))?
        );
    } else {
        for asset in assets {
            println!(
                "{}\t{}\t{} bytes",
                asset.source(),
                asset.path().display(),
                asset.size_bytes()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod list_cli_tests {
    use super::*;

    #[test]
    fn recursive_listing_flags_are_opt_in() {
        let default = Args::try_parse_from(["ezwallpaper", "list"])
            .expect("legacy list parses without new flags");
        match default.command {
            Some(CliCommand::List {
                recursive,
                follow_symlinks,
                ..
            }) => {
                assert!(!recursive);
                assert!(!follow_symlinks);
            }
            _ => panic!("unexpected command"),
        }

        let opted_in = Args::try_parse_from([
            "ezwallpaper",
            "list",
            "--recursive",
            "--follow-symlinks",
            "--json",
        ])
        .expect("both listing flags parse");
        match opted_in.command {
            Some(CliCommand::List {
                recursive,
                follow_symlinks,
                json,
            }) => {
                assert!(recursive);
                assert!(follow_symlinks);
                assert!(json);
            }
            _ => panic!("unexpected command"),
        }

        assert!(Args::try_parse_from(["ezwallpaper", "list", "--follow-symlinks"]).is_err());
    }
}

#[cfg(test)]
mod credential_context_tests {
    use super::*;

    #[test]
    fn credentials_are_rejected_outside_provider_commands_without_disclosing_values() {
        let token = Args::try_parse_from([
            "ezwallpaper",
            "--token",
            "secret-value",
            "rotate",
            "next",
            "--profile",
            "profile.json",
        ])
        .expect("global token parses for context validation");
        let error = validate_credential_context(&token, false).expect_err("rotate rejects token");
        assert!(error
            .to_string()
            .contains("only valid for provider subcommands"));
        assert!(!error.to_string().contains("secret-value"));

        let token_file = Args::try_parse_from(["ezwallpaper", "--token-file", "token.txt", "list"])
            .expect("token file parses for context validation");
        assert!(validate_credential_context(&token_file, false).is_err());

        let rotate_with_env =
            Args::try_parse_from(["ezwallpaper", "rotate", "next", "--profile", "profile.json"])
                .expect("rotate without explicit credentials");
        assert!(validate_credential_context(&rotate_with_env, true).is_err());
    }

    #[test]
    fn provider_invocations_continue_to_accept_credentials() {
        let fetch = Args::try_parse_from(["ezwallpaper", "--token", "secret-value", "fetch"])
            .expect("fetch token parses");
        assert!(validate_credential_context(&fetch, false).is_ok());

        let fetch_env = Args::try_parse_from(["ezwallpaper", "fetch"])
            .expect("fetch without explicit token parses");
        assert!(validate_credential_context(&fetch_env, true).is_ok());
    }
}

#[cfg(test)]
mod rotate_cli_tests {
    use super::*;

    #[test]
    fn rotate_next_requires_profile_and_apply_is_explicit() {
        let args = Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--dry-run",
            "--json",
        ])
        .expect("parse safe rotation preview");
        match args.command {
            Some(CliCommand::Rotate {
                operation:
                    RotateOperation::Next {
                        profile,
                        apply,
                        dry_run,
                        json,
                        ..
                    },
            }) => {
                assert_eq!(profile, PathBuf::from("config.json"));
                assert!(!apply);
                assert!(dry_run);
                assert!(json);
            }
            _ => panic!("expected opt-in rotate next"),
        }
        let wpaperd = Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--rotation-backend",
            "wpaperd",
        ])
        .expect("explicit wpaperd preview parses without runtime daemon");
        match wpaperd.command {
            Some(CliCommand::Rotate {
                operation:
                    RotateOperation::Next {
                        rotation_backend,
                        apply,
                        ..
                    },
            }) => {
                assert_eq!(
                    rotation_backend,
                    backend::registry::RotationBackend::Wpaperd
                );
                assert!(!apply);
            }
            _ => panic!("expected opt-in wpaperd rotation"),
        }
        // Legacy invocation keeps hourly buckets. The desired 30-minute
        // dotfiles deployment opts in explicitly rather than changing defaults.
        let legacy =
            Args::try_parse_from(["ezwallpaper", "rotate", "next", "--profile", "config.json"])
                .expect("default hourly preview parses");
        match legacy.command {
            Some(CliCommand::Rotate {
                operation:
                    RotateOperation::Next {
                        interval_minutes,
                        epoch,
                        ..
                    },
            }) => {
                assert_eq!(interval_minutes, 60);
                // Unspecified backend remains Noctalia on every platform.
                assert_eq!(epoch, None);
            }
            _ => panic!("expected legacy rotate next"),
        }
        let opted_in = Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--interval-minutes",
            "30",
            "--epoch",
            "145",
            "--json",
        ])
        .expect("arbitrary positive period and preview bucket parse");
        match opted_in.command {
            Some(CliCommand::Rotate {
                operation:
                    RotateOperation::Next {
                        interval_minutes,
                        epoch,
                        json,
                        ..
                    },
            }) => {
                assert_eq!(interval_minutes, 30);
                assert_eq!(epoch, Some(145));
                assert!(json);
            }
            _ => panic!("expected explicit thirty-minute rotate"),
        }
        assert!(Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--interval-minutes",
            "garbage",
        ])
        .is_err());
        assert!(Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--events-dir",
            "events",
        ])
        .is_err());
        let opted_event = Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--apply",
            "--events-dir",
            "events",
        ])
        .expect("explicit event publish flag");
        match opted_event.command {
            Some(CliCommand::Rotate {
                operation:
                    RotateOperation::Next {
                        events_dir, apply, ..
                    },
            }) => {
                assert!(apply);
                assert_eq!(events_dir, Some(PathBuf::from("events")));
            }
            _ => panic!("expected opt-in events directory"),
        }
        // Inventory reads are explicit, mutation-gated and do not affect
        // default offline preview or the existing backend selector.
        assert!(Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--require-niri-outputs",
        ])
        .is_err());
        let niri = Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--apply",
            "--require-niri-outputs",
        ])
        .expect("explicit niri output preflight parses");
        match niri.command {
            Some(CliCommand::Rotate {
                operation:
                    RotateOperation::Next {
                        apply,
                        require_niri_outputs,
                        ..
                    },
            }) => {
                assert!(apply);
                assert!(require_niri_outputs);
            }
            _ => panic!("expected niri preflight option"),
        }
        assert!(Args::try_parse_from(["ezwallpaper", "rotate", "next"]).is_err());
        assert!(Args::try_parse_from([
            "ezwallpaper",
            "rotate",
            "next",
            "--profile",
            "config.json",
            "--apply",
            "--dry-run",
        ])
        .is_err());
    }
}

#[cfg(test)]
mod batch_budget_cli_tests {
    use super::*;

    #[test]
    fn batch_budget_is_positive_and_opt_in() {
        let legacy = Args::try_parse_from(["ezwallpaper", "fetch"]).expect("legacy fetch");
        assert_eq!(legacy.max_batch_download_bytes, None);
        let bounded = Args::try_parse_from([
            "ezwallpaper",
            "--max-batch-download-bytes",
            "500000000",
            "fetch",
        ])
        .expect("positive batch budget");
        assert_eq!(bounded.max_batch_download_bytes, Some(500_000_000));
        assert!(validate_batch_budget_context(&bounded).is_ok());
        assert!(
            Args::try_parse_from(["ezwallpaper", "--max-batch-download-bytes", "0", "fetch",])
                .is_err()
        );
    }

    #[test]
    fn batch_budget_is_rejected_outside_acquisition() {
        let args =
            Args::try_parse_from(["ezwallpaper", "--max-batch-download-bytes", "100", "doctor"])
                .expect("parse before context validation");
        assert!(validate_batch_budget_context(&args).is_err());
        let legacy = Args::try_parse_from([
            "ezwallpaper",
            "--max-batch-download-bytes",
            "100",
            "--download-only",
        ])
        .expect("legacy acquisition");
        assert!(validate_batch_budget_context(&legacy).is_ok());
    }
}
