//! Distant Horizons server data.
//!
//! The server's pre-generated LOD database is published as a verified zip in
//! `config/server.json`. The launcher downloads it once per published revision
//! and copies its contents into the multiplayer LOD cache the Distant Horizons
//! mod reads:
//!
//! ```text
//! <instance>/Distant_Horizons_server_data/<encoded server folder>/<level folder>/
//! ```
//!
//! The mod names the server folder by URL-encoding the server name, so the
//! configured folder `Sky & Beyond` is stored under `Sky+%26+Beyond`. The
//! archive root holds the mod's level folder (for example
//! `lq8scdii8ckmq@minecraft@@overworld/DistantHorizons.sqlite`), so extracting
//! it under the server folder produces the exact path the mod expects.
//! Seeding that folder means a player sees the whole pre-generated map as soon
//! as they join instead of waiting for the mod to stream it from the server.
//! The archive is extracted into a staging directory and its files are only
//! copied in after a complete, path-safe extraction, so an interrupted download
//! never leaves a half-written LOD database behind. An existing
//! `DistantHorizons.sqlite` is replaced in place; every other
//! `DistantHorizons.sqlite` found in a child folder of the cache root (for
//! example under another server folder name the mod or an older launcher
//! created) is replaced too, and its stale `-wal`/`-shm` sidecars are removed.
//! Unrelated files are preserved.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::config::DistantHorizonsData;
use crate::error::{AppError, AppResult};
use crate::http::{Downloader, ExpectedFile};
use crate::instance::GamePaths;
use crate::logging::Logger;
use crate::util::{now_ms, read_json, write_json_atomic};

/// Folder the Distant Horizons mod uses for per-server LOD caches.
pub const DATA_FOLDER: &str = "Distant_Horizons_server_data";
const STATE_FOLDER: &str = "distant-horizons";
const DATABASE_NAME: &str = "DistantHorizons.sqlite";
const MAX_ENTRIES: usize = 50_000;
/// Decompressed ceiling for a LOD archive (zip-bomb guard).
const MAX_EXTRACTED_BYTES: u64 = 32 * 1024 * 1024 * 1024;
/// Chunk size for extraction and copy progress reporting.
const COPY_CHUNK: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistantHorizonsSync {
    /// "downloaded", "current", "unconfigured" or "busy".
    pub status: String,
    pub version: String,
    pub folder: String,
    pub files: u64,
    pub bytes: u64,
    /// Existing databases replaced in other child folders of the cache root.
    pub replaced: u64,
}

impl DistantHorizonsSync {
    pub fn unconfigured() -> Self {
        Self {
            status: "unconfigured".to_string(),
            version: String::new(),
            folder: String::new(),
            files: 0,
            bytes: 0,
            replaced: 0,
        }
    }

    pub fn busy(folder: String, version: String) -> Self {
        Self {
            status: "busy".to_string(),
            version,
            folder,
            files: 0,
            bytes: 0,
            replaced: 0,
        }
    }
}

/// Progress reported while the LOD archive is downloaded and installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    /// "download" or "install".
    pub stage: &'static str,
    pub current: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Marker {
    sha256: String,
    version: String,
    folder: String,
    installed_at_ms: u64,
    files: u64,
    bytes: u64,
}

fn state_dir(paths: &GamePaths) -> PathBuf {
    paths.managed.join(STATE_FOLDER)
}

fn marker_path(paths: &GamePaths) -> PathBuf {
    state_dir(paths).join("installed.json")
}

/// Encode a server folder name the same way the Distant Horizons mod does
/// (`URLEncoder.encode(name, UTF_8)`): spaces become `+`, `A-Z a-z 0-9 . - * _`
/// are kept and every other UTF-8 byte becomes `%XX`.
pub fn encode_folder_name(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => {
                encoded.push(byte as char);
            }
            b' ' => encoded.push('+'),
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// `<instance>/Distant_Horizons_server_data/<encoded folder>`. The configured
/// folder is the server name (`Sky & Beyond`); the mod stores its cache under
/// the URL-encoded form (`Sky+%26+Beyond`).
pub fn target_dir(paths: &GamePaths, folder: &str) -> AppResult<PathBuf> {
    let folder = crate::util::sanitize_file_name(folder)?;
    if folder.starts_with('.') {
        return Err(AppError::new("invalid_file_name"));
    }
    let encoded = encode_folder_name(&folder);
    if encoded.is_empty()
        || encoded.starts_with('.')
        || encoded.contains(['/', '\\'])
        || encoded.contains(':')
    {
        return Err(AppError::new("invalid_file_name"));
    }
    Ok(paths.distant_horizons.join(encoded))
}

fn is_database_name(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().eq_ignore_ascii_case(DATABASE_NAME))
        .unwrap_or(false)
}

fn has_files(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if has_files(&path) {
                return true;
            }
        } else if path.is_file() {
            return true;
        }
    }
    false
}

fn is_current(paths: &GamePaths, config: &DistantHorizonsData, digest: &str) -> bool {
    let Ok(marker) = read_json::<Marker>(&marker_path(paths)) else {
        return false;
    };
    let Ok(destination) = target_dir(paths, &config.folder) else {
        return false;
    };
    marker.sha256.eq_ignore_ascii_case(digest)
        && marker.version == config.version
        && marker.folder == config.folder
        && has_files(&destination)
}

/// The published digest can live in `server.json` or in a tiny
/// `<url>.sha256` sidecar next to the archive. The sidecar keeps the integrity
/// check mandatory while letting the owner re-publish the LOD data without
/// editing the remote configuration.
fn resolve_digest(downloader: &Downloader, config: &DistantHorizonsData) -> AppResult<String> {
    if !config.sha256.is_empty() {
        return Ok(config.sha256.clone());
    }
    let url = format!("{}.sha256", config.url);
    let text = downloader
        .fetch_text(&url, 4096, Duration::from_secs(10))
        .map_err(|_| AppError::new("distant_horizons_checksum_missing"))?;
    let digest = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches("sha256:")
        .to_ascii_lowercase();
    if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::new("distant_horizons_checksum_missing"));
    }
    Ok(digest)
}

fn entry_relative<R: io::Read>(entry: &zip::read::ZipFile<'_, R>) -> AppResult<PathBuf> {
    let Some(relative) = entry.enclosed_name() else {
        return Err(AppError::new("distant_horizons_archive_unsafe"));
    };
    if relative.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(AppError::new("distant_horizons_archive_unsafe"));
    }
    Ok(relative)
}

/// macOS resource forks are not LOD data and must not be copied.
fn is_macos_metadata(relative: &Path) -> bool {
    relative
        .components()
        .next()
        .and_then(|component| component.as_os_str().to_str())
        .map(|first| first == "__MACOSX")
        .unwrap_or(false)
}

/// List the files an archive will extract, with their uncompressed size.
fn archive_entries(archive: &Path) -> AppResult<Vec<(PathBuf, u64)>> {
    let file = File::open(archive)?;
    let mut zip =
        ZipArchive::new(file).map_err(|_| AppError::new("distant_horizons_archive_invalid"))?;
    if zip.len() == 0 || zip.len() > MAX_ENTRIES {
        return Err(AppError::new("distant_horizons_archive_invalid"));
    }
    let mut entries = Vec::new();
    let mut planned = 0u64;
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|_| AppError::new("distant_horizons_archive_invalid"))?;
        let relative = entry_relative(&entry)?;
        if entry.is_dir() || is_macos_metadata(&relative) {
            continue;
        }
        planned = planned.saturating_add(entry.size());
        if planned > MAX_EXTRACTED_BYTES {
            return Err(AppError::with_detail(
                "distant_horizons_archive_too_large",
                format!("{planned} bytes"),
            ));
        }
        entries.push((relative, entry.size()));
    }
    if entries.is_empty() {
        return Err(AppError::new("distant_horizons_archive_invalid"));
    }
    Ok(entries)
}

/// Extract the archive into `staging`, refusing traversal, absolute paths and
/// archives that expand beyond the configured ceiling. `progress` receives the
/// number of bytes written so far and the extracted total.
fn extract(
    archive: &Path,
    staging: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> AppResult<(u64, u64)> {
    let file = File::open(archive)?;
    let mut zip =
        ZipArchive::new(file).map_err(|_| AppError::new("distant_horizons_archive_invalid"))?;
    if zip.len() == 0 || zip.len() > MAX_ENTRIES {
        return Err(AppError::new("distant_horizons_archive_invalid"));
    }
    let mut planned = 0u64;
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|_| AppError::new("distant_horizons_archive_invalid"))?;
        let relative = entry_relative(&entry)?;
        if entry.is_dir() || is_macos_metadata(&relative) {
            continue;
        }
        planned = planned.saturating_add(entry.size());
        if planned > MAX_EXTRACTED_BYTES {
            return Err(AppError::with_detail(
                "distant_horizons_archive_too_large",
                format!("{planned} bytes"),
            ));
        }
    }
    let mut files = 0u64;
    let mut total = 0u64;
    let mut buffer = vec![0u8; COPY_CHUNK];
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|_| AppError::new("distant_horizons_archive_invalid"))?;
        let relative = entry_relative(&entry)?;
        let destination = staging.join(&relative);
        if entry.is_dir() {
            fs::create_dir_all(&destination)?;
            continue;
        }
        if is_macos_metadata(&relative) {
            continue;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = File::create(&destination)?;
        let mut written = 0u64;
        loop {
            let read = entry.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            output.write_all(&buffer[..read])?;
            written += read as u64;
            total = total.saturating_add(read as u64);
            if total > MAX_EXTRACTED_BYTES {
                return Err(AppError::with_detail(
                    "distant_horizons_archive_too_large",
                    format!("{total} bytes"),
                ));
            }
            progress(total, planned.max(total));
        }
        if written != entry.size() {
            return Err(AppError::new("distant_horizons_archive_invalid"));
        }
        files += 1;
    }
    if files == 0 {
        return Err(AppError::new("distant_horizons_archive_invalid"));
    }
    progress(total, planned.max(total));
    Ok((files, total))
}

/// Copy one file in chunks so the caller can show real progress.
fn copy_stream(
    source: &Path,
    destination: &Path,
    on_bytes: &mut dyn FnMut(u64),
) -> AppResult<u64> {
    let mut input = File::open(source)?;
    let mut output = File::create(destination)?;
    let mut buffer = vec![0u8; COPY_CHUNK];
    let mut total = 0u64;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        output.write_all(&buffer[..read])?;
        total += read as u64;
        on_bytes(read as u64);
    }
    output.flush()?;
    Ok(total)
}

/// Replace one file atomically, keeping the previous copy until the new one is
/// in place. `on_bytes` receives the number of bytes copied for each chunk.
/// When a SQLite database is replaced, stale `-wal`/`-shm` sidecars from the
/// old database are removed so they cannot corrupt the new one.
fn install_file(
    source: &Path,
    destination: &Path,
    on_bytes: &mut dyn FnMut(u64),
) -> AppResult<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| AppError::new("distant_horizons_target_invalid"))?;
    fs::create_dir_all(parent)?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::new("distant_horizons_target_invalid"))?
        .to_string();
    let unique = format!("{}-{}", std::process::id(), now_ms());
    let temp = parent.join(format!(".{name}.snb-new-{unique}"));
    if let Err(error) = copy_stream(source, &temp, on_bytes) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    let backup = parent.join(format!(".{name}.snb-old-{unique}"));
    let had_previous = destination.exists();
    if had_previous {
        if let Err(error) = fs::rename(destination, &backup) {
            let _ = fs::remove_file(&temp);
            return Err(AppError::from(error));
        }
    }
    match fs::rename(&temp, destination) {
        Ok(()) => {
            if had_previous {
                let _ = fs::remove_file(&backup);
            }
            if name.to_ascii_lowercase().ends_with(".sqlite") {
                for suffix in ["-wal", "-shm"] {
                    let sidecar = parent.join(format!("{name}{suffix}"));
                    if sidecar.exists() {
                        let _ = fs::remove_file(sidecar);
                    }
                }
            }
            Ok(())
        }
        Err(error) => {
            if had_previous {
                let _ = fs::rename(&backup, destination);
            }
            let _ = fs::remove_file(&temp);
            Err(AppError::from(error))
        }
    }
}

fn collect_files(root: &Path) -> AppResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| AppError::new("distant_horizons_archive_unsafe"))?
                    .to_path_buf();
                files.push(relative);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Copy every extracted file into the target folder, replacing a file with the
/// same relative path and leaving all other existing files untouched.
fn install_tree(
    staging: &Path,
    destination: &Path,
    on_bytes: &mut dyn FnMut(u64),
) -> AppResult<u64> {
    let files = collect_files(staging)?;
    if files.is_empty() {
        return Err(AppError::new("distant_horizons_archive_invalid"));
    }
    for relative in &files {
        install_file(&staging.join(relative), &destination.join(relative), on_bytes)?;
    }
    Ok(files.len() as u64)
}

/// Every `DistantHorizons.sqlite` stored in a child folder of the cache root,
/// whatever folder name the mod or an older launcher used (`Sky+%26+Beyond`,
/// `Sky & Beyond`, ...). Files directly in the cache root are left alone.
fn find_databases(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return found;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_databases(&entry.path(), &mut found);
        }
    }
    found
}

fn collect_databases(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_databases(&entry.path(), found);
        } else if kind.is_file() && is_database_name(&entry.path()) {
            found.push(entry.path());
        }
    }
}

/// Choose the extracted database that replaces an existing one. With a single
/// database in the archive it is used everywhere; with several, prefer the one
/// whose relative path (level folder included) matches the end of the existing
/// path.
fn pick_database<'a>(fresh: &'a [(PathBuf, u64)], existing: &Path) -> Option<(&'a Path, u64)> {
    if fresh.is_empty() {
        return None;
    }
    if let Some((relative, size)) = fresh
        .iter()
        .find(|(relative, _)| existing.ends_with(relative))
    {
        return Some((relative.as_path(), *size));
    }
    let (relative, size) = &fresh[0];
    Some((relative.as_path(), *size))
}

fn part_count(config: &DistantHorizonsData) -> u32 {
    config.parts.clamp(1, 16)
}

/// Download the archive into `archive`, joining `<url>.partNNN` files when the
/// published archive is split in parts. The assembled file is always verified
/// against the published digest and size before it is extracted.
#[allow(clippy::too_many_arguments)]
fn download_archive(
    downloader: &Downloader,
    config: &DistantHorizonsData,
    digest: &str,
    state: &Path,
    archive: &Path,
    run: &str,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(SyncProgress),
) -> AppResult<()> {
    let expected = ExpectedFile::sha256(
        digest.to_string(),
        (config.size > 0).then_some(config.size),
    );
    let parts = part_count(config);
    if parts == 1 {
        downloader.download(
            &config.url,
            archive,
            &expected,
            |current, total| {
                progress(SyncProgress {
                    stage: "download",
                    current,
                    total,
                })
            },
            cancel,
        )?;
        return Ok(());
    }
    let total_hint = config.size;
    let mut output = File::create(archive)?;
    let mut written = 0u64;
    for index in 1..=parts {
        if cancel.load(Ordering::Relaxed) {
            drop(output);
            let _ = fs::remove_file(archive);
            return Err(AppError::new("cancelled"));
        }
        let url = format!("{}.part{index:03}", config.url);
        let part_path = state.join(format!("part-{run}-{index:03}.bin"));
        let base = written;
        let result = downloader.download(
            &url,
            &part_path,
            &ExpectedFile::default(),
            |current, total| {
                let total = if total_hint > 0 {
                    total_hint
                } else {
                    base.saturating_add(total.max(current))
                };
                progress(SyncProgress {
                    stage: "download",
                    current: base.saturating_add(current),
                    total,
                });
            },
            cancel,
        );
        let part_size = match result {
            Ok(size) => size,
            Err(error) => {
                drop(output);
                let _ = fs::remove_file(&part_path);
                let _ = fs::remove_file(archive);
                return Err(error);
            }
        };
        let copied = {
            let mut part = File::open(&part_path)?;
            io::copy(&mut part, &mut output)
        };
        let _ = fs::remove_file(&part_path);
        let copied = copied?;
        if copied != part_size {
            drop(output);
            let _ = fs::remove_file(archive);
            return Err(AppError::new("distant_horizons_archive_invalid"));
        }
        written = written.saturating_add(copied);
    }
    output.flush()?;
    output.sync_all()?;
    drop(output);
    if !expected.matches(archive) {
        let _ = fs::remove_file(archive);
        return Err(AppError::with_detail(
            "checksum_mismatch",
            "assembled Distant Horizons archive failed verification".to_string(),
        ));
    }
    progress(SyncProgress {
        stage: "download",
        current: written,
        total: total_hint.max(written),
    });
    Ok(())
}

fn remove_dir(path: &Path) {
    if path.exists() {
        let _ = fs::remove_dir_all(path);
    }
}

/// A crashed or cancelled run leaves a per-run archive or staging directory
/// behind. Remove those older than two hours so the cache cannot grow without
/// bound; a run younger than that may still be active in another thread.
fn cleanup_stale(state: &Path) {
    let Ok(entries) = fs::read_dir(state) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("staging-")
            || name.starts_with("archive-")
            || name.starts_with("part-"))
        {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| std::time::SystemTime::now().duration_since(modified).ok())
            .map(|age| age > Duration::from_secs(2 * 60 * 60))
            .unwrap_or(false);
        if !old {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Download and install the published LOD archive when it changed.
///
/// The operation is idempotent: the marker records the archive digest, version
/// and target folder, so a player who already has the current data does not
/// download it again. Errors are returned to the caller, which logs them and
/// treats the feature as optional (the mod can still stream LODs from the
/// server on its own).
/// When `force` is true the local marker is ignored: the archive is downloaded
/// again and its files replace the existing ones in place. This backs the
/// Settings button that repairs the Distant Horizons cache on demand.
///
/// The extracted database is installed into
/// `Distant_Horizons_server_data/<encoded folder>/` and every other
/// `DistantHorizons.sqlite` found in a child folder of the cache root is
/// replaced with it as well.
#[allow(clippy::too_many_arguments)]
pub fn sync(
    downloader: &Downloader,
    config: &DistantHorizonsData,
    force: bool,
    paths: &GamePaths,
    cancel: &AtomicBool,
    logger: &Arc<Logger>,
    progress: &mut dyn FnMut(SyncProgress),
) -> AppResult<DistantHorizonsSync> {
    let destination = target_dir(paths, &config.folder)?;
    let digest = resolve_digest(downloader, config)?;
    if !force && is_current(paths, config, &digest) {
        return Ok(DistantHorizonsSync {
            status: "current".to_string(),
            version: config.version.clone(),
            folder: config.folder.clone(),
            files: 0,
            bytes: 0,
            replaced: 0,
        });
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(AppError::new("cancelled"));
    }
    let state = state_dir(paths);
    fs::create_dir_all(&state)?;
    cleanup_stale(&state);
    // Per-run names: the startup sync and an installation can overlap, and two
    // writers must never share an archive or a staging directory.
    let run = format!("{}-{}", std::process::id(), now_ms());
    let archive = state.join(format!("archive-{run}.zip"));
    download_archive(
        downloader,
        config,
        &digest,
        &state,
        &archive,
        &run,
        cancel,
        progress,
    )?;

    let staging = state.join(format!("staging-{run}"));
    fs::create_dir_all(&staging)?;

    // Plan the whole installation phase before touching the cache: extraction,
    // copy into the encoded server folder, then replacement of every other
    // database in the child folders. The total lets progress stay monotonic.
    let archive_files = match archive_entries(&archive) {
        Ok(entries) => entries,
        Err(error) => {
            let _ = fs::remove_file(&archive);
            remove_dir(&staging);
            return Err(error);
        }
    };
    let extract_total = archive_files
        .iter()
        .fold(0u64, |sum, (_, size)| sum.saturating_add(*size));
    let fresh_databases: Vec<(PathBuf, u64)> = archive_files
        .iter()
        .filter(|(relative, _)| is_database_name(relative))
        .cloned()
        .collect();
    let written_targets: Vec<PathBuf> = archive_files
        .iter()
        .map(|(relative, _)| destination.join(relative))
        .collect();
    let mut replace_plan: Vec<(PathBuf, PathBuf, u64)> = Vec::new();
    for existing in find_databases(&paths.distant_horizons) {
        if written_targets.iter().any(|target| target == &existing) {
            continue;
        }
        if let Some((relative, size)) = pick_database(&fresh_databases, &existing) {
            replace_plan.push((relative.to_path_buf(), existing, size));
        }
    }
    let replace_total = replace_plan
        .iter()
        .fold(0u64, |sum, (_, _, size)| sum.saturating_add(*size));
    let install_total = extract_total
        .saturating_add(extract_total)
        .saturating_add(replace_total);

    let extract_result = extract(&archive, &staging, &mut |current, _planned| {
        progress(SyncProgress {
            stage: "install",
            current: current.min(install_total),
            total: install_total,
        });
    });
    let _ = fs::remove_file(&archive);
    let (files, bytes) = match extract_result {
        Ok(value) => value,
        Err(error) => {
            remove_dir(&staging);
            return Err(error);
        }
    };
    if cancel.load(Ordering::Relaxed) {
        remove_dir(&staging);
        return Err(AppError::new("cancelled"));
    }

    let mut install_done = bytes;
    let mut copied = 0u64;
    let installed_files = install_tree(&staging, &destination, &mut |delta| {
        copied = copied.saturating_add(delta);
        progress(SyncProgress {
            stage: "install",
            current: install_done.saturating_add(copied).min(install_total),
            total: install_total,
        });
    });
    let installed_files = match installed_files {
        Ok(count) => count,
        Err(error) => {
            remove_dir(&staging);
            return Err(error);
        }
    };
    install_done = install_done.saturating_add(copied);

    // Replace every DistantHorizons.sqlite found in the other child folders
    // (mod-created server folder, older launcher path, other dimensions).
    let mut replaced = 0u64;
    for (source_relative, target, _size) in &replace_plan {
        if cancel.load(Ordering::Relaxed) {
            remove_dir(&staging);
            return Err(AppError::new("cancelled"));
        }
        let source = staging.join(source_relative);
        let mut replaced_bytes = 0u64;
        let result = install_file(&source, target, &mut |delta| {
            replaced_bytes = replaced_bytes.saturating_add(delta);
            progress(SyncProgress {
                stage: "install",
                current: install_done
                    .saturating_add(replaced_bytes)
                    .min(install_total),
                total: install_total,
            });
        });
        if let Err(error) = result {
            remove_dir(&staging);
            return Err(error);
        }
        install_done = install_done.saturating_add(replaced_bytes);
        replaced += 1;
    }
    remove_dir(&staging);
    progress(SyncProgress {
        stage: "install",
        current: install_total,
        total: install_total,
    });
    write_json_atomic(
        &marker_path(paths),
        &Marker {
            sha256: digest,
            version: config.version.clone(),
            folder: config.folder.clone(),
            installed_at_ms: now_ms(),
            files,
            bytes,
        },
    )?;
    logger.info(
        "distant-horizons",
        format!(
            "Server LOD data {} installed into {} ({} file(s), {} bytes, {} other database(s) replaced)",
            config.version,
            destination
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| config.folder.clone()),
            installed_files,
            bytes,
            replaced
        ),
    );
    Ok(DistantHorizonsSync {
        status: "downloaded".to_string(),
        version: config.version.clone(),
        folder: config.folder.clone(),
        files: installed_files,
        bytes,
        replaced,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn logger(dir: &Path) -> Arc<Logger> {
        Logger::new(dir.join("logs")).unwrap()
    }

    fn paths(dir: &Path) -> GamePaths {
        GamePaths::new(dir, &crate::config::RuntimeConfig::default())
    }

    fn config(url: &str, sha256: &str, size: u64) -> DistantHorizonsData {
        DistantHorizonsData {
            url: url.to_string(),
            sha256: sha256.to_string(),
            size,
            parts: 0,
            folder: "Sky & Beyond".to_string(),
            version: "2026-12".to_string(),
        }
    }

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            let options = SimpleFileOptions::default();
            for (name, body) in entries {
                writer.start_file(*name, options).unwrap();
                writer.write_all(body).unwrap();
            }
            writer.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn sha256(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn encodes_the_server_folder_like_the_mod() {
        assert_eq!(encode_folder_name("Sky & Beyond"), "Sky+%26+Beyond");
        assert_eq!(encode_folder_name("a-b_c.d*e"), "a-b_c.d*e");
        assert_eq!(encode_folder_name("Été & Co"), "%C3%89t%C3%A9+%26+Co");
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let target = target_dir(&paths, "Sky & Beyond").unwrap();
        assert_eq!(
            target.file_name().unwrap().to_string_lossy(),
            "Sky+%26+Beyond"
        );
    }

    #[test]
    fn downloads_extracts_and_marks_the_data() {
        use crate::http::Downloader;
        use crate::test_support::TestServer;

        let server = TestServer::new();
        let body = archive(&[
            ("overworld/DistantHorizons.sqlite", b"lod-data"),
            ("overworld/DistantHorizons.sqlite-wal", b"wal"),
        ]);
        server.set("/dh.zip", body.clone());
        let data = config(&server.url("/dh.zip"), &sha256(&body), body.len() as u64);

        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let downloader = Downloader::new().unwrap();
        let cancel = AtomicBool::new(false);
        let status = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(status.status, "downloaded");
        assert_eq!(status.files, 2);
        assert_eq!(status.replaced, 0);
        let target = target_dir(&paths, "Sky & Beyond").unwrap();
        assert!(target.ends_with("Sky+%26+Beyond"));
        assert_eq!(
            fs::read(target.join("overworld/DistantHorizons.sqlite")).unwrap(),
            b"lod-data"
        );
        assert!(target.join("overworld/DistantHorizons.sqlite-wal").is_file());
        assert!(marker_path(&paths).is_file());

        // A second run is a no-op: the marker matches the published archive.
        let again = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(again.status, "current");
    }

    #[test]
    fn reports_download_and_install_progress() {
        use crate::http::Downloader;
        use crate::test_support::TestServer;

        let server = TestServer::new();
        let body = archive(&[("overworld/DistantHorizons.sqlite", b"lod-data")]);
        server.set("/dh.zip", body.clone());
        let data = config(&server.url("/dh.zip"), &sha256(&body), body.len() as u64);
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let downloader = Downloader::new().unwrap();
        let cancel = AtomicBool::new(false);
        let mut events: Vec<SyncProgress> = Vec::new();
        sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |event| events.push(event),
        )
        .unwrap();
        assert!(events.iter().any(|event| event.stage == "download"));
        assert!(events.iter().any(|event| event.stage == "install"));
        let download = events
            .iter()
            .rev()
            .find(|event| event.stage == "download")
            .unwrap();
        assert!(download.total > 0);
        assert_eq!(download.current, download.total);
        let install = events
            .iter()
            .rev()
            .find(|event| event.stage == "install")
            .unwrap();
        assert!(install.total > 0);
        assert_eq!(install.current, install.total);
        assert!(
            events
                .windows(2)
                .filter(|pair| pair[0].stage == "install" && pair[1].stage == "install")
                .all(|pair| pair[1].current >= pair[0].current),
            "install progress must never go backwards"
        );
    }

    #[test]
    fn replaces_an_older_cache_only_after_a_complete_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let target = target_dir(&paths, "Sky & Beyond").unwrap();
        let level = "lq8scdii8ckmq@minecraft@@overworld";
        fs::create_dir_all(target.join(level)).unwrap();
        fs::write(target.join(level).join("DistantHorizons.sqlite"), b"old").unwrap();
        let staging = state_dir(&paths).join("staging-test");
        fs::create_dir_all(staging.join(level)).unwrap();
        fs::write(staging.join(level).join("DistantHorizons.sqlite"), b"new").unwrap();
        install_tree(&staging, &target, &mut |_| {}).unwrap();
        assert_eq!(
            fs::read(target.join(level).join("DistantHorizons.sqlite")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn installs_into_the_server_level_folder_and_replaces_only_the_sqlite() {
        use crate::http::Downloader;
        use crate::test_support::TestServer;

        let server = TestServer::new();
        let level = "lq8scdii8ckmq@minecraft@@overworld";
        let entry = format!("{level}/DistantHorizons.sqlite");
        let body = archive(&[(&entry, b"fresh-lod")]);
        server.set("/dh.zip", body.clone());
        let data = config(&server.url("/dh.zip"), &sha256(&body), body.len() as u64);
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let target = target_dir(&paths, "Sky & Beyond").unwrap();
        fs::create_dir_all(target.join(level)).unwrap();
        fs::write(target.join(level).join("DistantHorizons.sqlite"), b"old-lod").unwrap();
        fs::write(target.join(level).join("DistantHorizons.sqlite-wal"), b"stale-wal").unwrap();
        fs::write(target.join(level).join("DistantHorizons.sqlite-shm"), b"stale-shm").unwrap();
        fs::create_dir_all(target.join("DIM-1")).unwrap();
        fs::write(target.join("DIM-1/DistantHorizons.sqlite"), b"nether").unwrap();

        let downloader = Downloader::new().unwrap();
        let cancel = AtomicBool::new(false);
        let status = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(status.status, "downloaded");
        // The nether database is a child folder of the cache root, so it is
        // replaced as well.
        assert_eq!(status.replaced, 1);
        assert_eq!(
            fs::read(target.join(level).join("DistantHorizons.sqlite")).unwrap(),
            b"fresh-lod"
        );
        assert!(!target.join(level).join("DistantHorizons.sqlite-wal").exists());
        assert!(!target.join(level).join("DistantHorizons.sqlite-shm").exists());
        assert_eq!(
            fs::read(target.join("DIM-1/DistantHorizons.sqlite")).unwrap(),
            b"fresh-lod"
        );
    }

    #[test]
    fn replaces_every_database_in_child_folders() {
        use crate::http::Downloader;
        use crate::test_support::TestServer;

        let server = TestServer::new();
        let level = "lq8scdii8ckmq@minecraft@@overworld";
        let entry = format!("{level}/DistantHorizons.sqlite");
        let body = archive(&[(&entry, b"fresh-lod")]);
        server.set("/dh.zip", body.clone());
        let data = config(&server.url("/dh.zip"), &sha256(&body), body.len() as u64);
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let root = &paths.distant_horizons;

        // Folder the mod actually uses.
        let mod_folder = root.join("Sky+%26+Beyond").join(level);
        fs::create_dir_all(&mod_folder).unwrap();
        fs::write(mod_folder.join("DistantHorizons.sqlite"), b"mod-old").unwrap();
        fs::write(mod_folder.join("DistantHorizons.sqlite-shm"), b"mod-shm").unwrap();
        fs::write(mod_folder.join("other.txt"), b"keep").unwrap();
        // Folder written by launcher 0.6.0.
        let old_folder = root.join("Sky & Beyond").join(level);
        fs::create_dir_all(&old_folder).unwrap();
        fs::write(old_folder.join("DistantHorizons.sqlite"), b"launcher-old").unwrap();
        fs::write(old_folder.join("DistantHorizons.sqlite-wal"), b"launcher-wal").unwrap();
        // Another server folder and another dimension.
        let other = root.join("Other Server");
        fs::create_dir_all(other.join(level)).unwrap();
        fs::write(other.join(level).join("DistantHorizons.sqlite"), b"other-old").unwrap();
        fs::create_dir_all(other.join("DIM-1")).unwrap();
        fs::write(other.join("DIM-1").join("distanthorizons.sqlite"), b"nether-old").unwrap();
        // Files outside the child folders must stay untouched.
        fs::create_dir_all(root).unwrap();
        fs::write(root.join("DistantHorizons.sqlite"), b"root-keep").unwrap();

        let downloader = Downloader::new().unwrap();
        let cancel = AtomicBool::new(false);
        let status = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(status.status, "downloaded");
        assert_eq!(
            fs::read(mod_folder.join("DistantHorizons.sqlite")).unwrap(),
            b"fresh-lod"
        );
        assert!(!mod_folder.join("DistantHorizons.sqlite-shm").exists());
        assert_eq!(fs::read(mod_folder.join("other.txt")).unwrap(), b"keep");
        assert_eq!(
            fs::read(old_folder.join("DistantHorizons.sqlite")).unwrap(),
            b"fresh-lod"
        );
        assert!(!old_folder.join("DistantHorizons.sqlite-wal").exists());
        assert_eq!(
            fs::read(other.join(level).join("DistantHorizons.sqlite")).unwrap(),
            b"fresh-lod"
        );
        assert_eq!(
            fs::read(other.join("DIM-1").join("distanthorizons.sqlite")).unwrap(),
            b"fresh-lod"
        );
        assert_eq!(
            fs::read(root.join("DistantHorizons.sqlite")).unwrap(),
            b"root-keep"
        );
        // The mod folder is the destination, so the three other databases are
        // the ones counted as replaced.
        assert_eq!(status.replaced, 3);
    }

    #[test]
    fn force_redownloads_even_when_the_marker_is_current() {
        use crate::http::Downloader;
        use crate::test_support::TestServer;

        let server = TestServer::new();
        let level = "lq8scdii8ckmq@minecraft@@overworld";
        let entry = format!("{level}/DistantHorizons.sqlite");
        let body = archive(&[(&entry, b"fresh-lod")]);
        server.set("/dh.zip", body.clone());
        let data = config(&server.url("/dh.zip"), &sha256(&body), body.len() as u64);
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let downloader = Downloader::new().unwrap();
        let cancel = AtomicBool::new(false);
        let first = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(first.status, "downloaded");

        let target = target_dir(&paths, "Sky & Beyond").unwrap().join(level);
        fs::write(target.join("DistantHorizons.sqlite"), b"damaged").unwrap();
        let second = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(second.status, "current");
        assert_eq!(
            fs::read(target.join("DistantHorizons.sqlite")).unwrap(),
            b"damaged"
        );

        let forced = sync(
            &downloader,
            &data,
            true,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(forced.status, "downloaded");
        assert_eq!(
            fs::read(target.join("DistantHorizons.sqlite")).unwrap(),
            b"fresh-lod"
        );
    }

    #[test]
    fn joins_an_archive_published_in_parts() {
        use crate::http::Downloader;
        use crate::test_support::TestServer;

        let server = TestServer::new();
        let level = "lq8scdii8ckmq@minecraft@@overworld";
        let body = archive(&[(&format!("{level}/DistantHorizons.sqlite"), b"split-lod")]);
        let split = body.len() / 2;
        server.set("/dh.zip.part001", body[..split].to_vec());
        server.set("/dh.zip.part002", body[split..].to_vec());
        let mut data = config(&server.url("/dh.zip"), &sha256(&body), body.len() as u64);
        data.parts = 2;
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let downloader = Downloader::new().unwrap();
        let cancel = AtomicBool::new(false);
        let status = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(status.status, "downloaded");
        let target = target_dir(&paths, "Sky & Beyond").unwrap();
        assert_eq!(
            fs::read(target.join(level).join("DistantHorizons.sqlite")).unwrap(),
            b"split-lod"
        );
    }

    #[test]
    fn refuses_archives_with_traversal_entries() {
        let dir = tempfile::tempdir().unwrap();
        let archive_path = dir.path().join("bad.zip");
        let bytes = archive(&[("../escape.sqlite", b"nope")]);
        fs::write(&archive_path, bytes).unwrap();
        let staging = dir.path().join("staging");
        fs::create_dir_all(&staging).unwrap();
        let error = extract(&archive_path, &staging, &mut |_, _| {}).unwrap_err();
        assert_eq!(error.code(), "distant_horizons_archive_unsafe");
        assert!(!dir.path().join("escape.sqlite").exists());
    }

    #[test]
    fn rejects_unsafe_target_folders() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        assert!(target_dir(&paths, "../outside").is_err());
        assert!(target_dir(&paths, "a/b").is_err());
        assert!(target_dir(&paths, "").is_err());
        assert!(target_dir(&paths, "Sky & Beyond").is_ok());
    }

    #[test]
    fn published_config_is_validated_and_defaults_the_folder() {
        let server: crate::config::ServerConfig = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1,
            "displayName": "Sky & Beyond",
            "distantHorizons": {
                "url": "https://skyfoxmcdev.github.io/snb/server/distant-horizons.zip",
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "size": 2048,
                "folder": "",
                "version": ""
            }
        }))
        .unwrap();
        let server = server.validate().unwrap();
        let data = server.distant_horizons.unwrap();
        assert_eq!(data.folder, "Sky & Beyond");
        assert_eq!(data.version, "published");
        assert_eq!(data.parts, 0);

        let mut sidecar = data.clone();
        sidecar.sha256 = String::new();
        sidecar.size = 0;
        let sidecar = sidecar
            .validated()
            .expect("a sidecar digest and size may be omitted");
        assert!(sidecar.sha256.is_empty());
        let mut split = data.clone();
        split.parts = 2;
        assert_eq!(split.clone().validated().unwrap().parts, 2);
        split.parts = 17;
        assert!(split.validated().is_none(), "an excessive part count is refused");

        let mut broken = data.clone();
        broken.sha256 = "abc".to_string();
        assert!(broken.validated().is_none(), "a malformed digest is refused");
        let mut broken = data;
        broken.url = "http://example.test/dh.zip".to_string();
        assert!(broken.validated().is_none(), "plain HTTP is refused");
    }

    #[test]
    fn checksum_sidecar_is_used_when_the_config_has_none() {
        use crate::http::Downloader;
        use crate::test_support::TestServer;

        let server = TestServer::new();
        let body = archive(&[("overworld/DistantHorizons.sqlite", b"lod-data")]);
        server.set("/dh.zip", body.clone());
        server.set(
            "/dh.zip.sha256",
            format!("{}  distant-horizons.zip\n", sha256(&body)),
        );
        let mut data = config(&server.url("/dh.zip"), "", 0);
        data.sha256 = String::new();
        data.size = 0;

        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let downloader = Downloader::new().unwrap();
        let cancel = AtomicBool::new(false);
        let status = sync(
            &downloader,
            &data,
            false,
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(status.status, "downloaded");
        assert!(target_dir(&paths, "Sky & Beyond")
            .unwrap()
            .join("overworld/DistantHorizons.sqlite")
            .is_file());
    }
}
