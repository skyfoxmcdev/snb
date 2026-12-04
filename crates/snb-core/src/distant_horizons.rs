//! Distant Horizons server data.
//!
//! The server's pre-generated LOD database is published as a verified zip in
//! `config/server.json`. The launcher downloads it once per published revision
//! and copies its contents into the multiplayer LOD cache the Distant Horizons
//! mod reads:
//!
//! ```text
//! <instance>/Distant_Horizons_server_data/<server folder>/
//! ```
//!
//! Seeding that folder means a player sees the whole pre-generated map as soon
//! as they join instead of waiting for the mod to stream it from the server.
//! The archive is extracted into a staging directory and only swapped in after
//! a complete, path-safe extraction, so an interrupted download never leaves a
//! half-written LOD database behind.

use std::fs::{self, File};
use std::io;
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
const MAX_ENTRIES: usize = 50_000;
/// Decompressed ceiling for a LOD archive (zip-bomb guard).
const MAX_EXTRACTED_BYTES: u64 = 32 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistantHorizonsSync {
    /// "downloaded", "current", "unconfigured" or "busy".
    pub status: String,
    pub version: String,
    pub folder: String,
    pub files: u64,
    pub bytes: u64,
}

impl DistantHorizonsSync {
    pub fn unconfigured() -> Self {
        Self {
            status: "unconfigured".to_string(),
            version: String::new(),
            folder: String::new(),
            files: 0,
            bytes: 0,
        }
    }

    pub fn busy(folder: String, version: String) -> Self {
        Self {
            status: "busy".to_string(),
            version,
            folder,
            files: 0,
            bytes: 0,
        }
    }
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

/// `<instance>/Distant_Horizons_server_data/<folder>`.
pub fn target_dir(paths: &GamePaths, folder: &str) -> AppResult<PathBuf> {
    let folder = crate::util::sanitize_file_name(folder)?;
    if folder.starts_with('.') {
        return Err(AppError::new("invalid_file_name"));
    }
    Ok(paths.distant_horizons.join(folder))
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

/// Extract the archive into `staging`, refusing traversal, absolute paths and
/// archives that expand beyond the configured ceiling.
fn extract(archive: &Path, staging: &Path) -> AppResult<(u64, u64)> {
    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(file)
        .map_err(|_| AppError::new("distant_horizons_archive_invalid"))?;
    if zip.len() == 0 || zip.len() > MAX_ENTRIES {
        return Err(AppError::new("distant_horizons_archive_invalid"));
    }
    let mut files = 0u64;
    let mut total = 0u64;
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
        // macOS resource forks are not LOD data and must not be copied.
        if relative
            .components()
            .next()
            .and_then(|component| component.as_os_str().to_str())
            .map(|first| first == "__MACOSX")
            .unwrap_or(false)
        {
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_EXTRACTED_BYTES {
            return Err(AppError::with_detail(
                "distant_horizons_archive_too_large",
                format!("{total} bytes"),
            ));
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = File::create(&destination)?;
        let written = io::copy(&mut entry, &mut output)?;
        if written != entry.size() {
            return Err(AppError::new("distant_horizons_archive_invalid"));
        }
        files += 1;
    }
    if files == 0 {
        return Err(AppError::new("distant_horizons_archive_invalid"));
    }
    Ok((files, total))
}

/// Swap the fully extracted staging directory in, keeping the previous cache
/// until the new one is in place. A failure restores the old cache untouched.
fn replace(target: &Path, staging: &Path) -> AppResult<()> {
    let parent = target
        .parent()
        .ok_or_else(|| AppError::new("distant_horizons_target_invalid"))?;
    fs::create_dir_all(parent)?;
    let previous = parent.join(format!(".snb-previous-{}", now_ms()));
    let had_previous = target.exists();
    if had_previous {
        fs::rename(target, &previous)?;
    }
    match fs::rename(staging, target) {
        Ok(()) => {
            if had_previous {
                let _ = fs::remove_dir_all(&previous);
            }
            Ok(())
        }
        Err(error) => {
            if had_previous {
                let _ = fs::rename(&previous, target);
            }
            Err(AppError::from(error))
        }
    }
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
        if !(name.starts_with("staging-") || name.starts_with("archive-")) {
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
pub fn sync(
    downloader: &Downloader,
    config: &DistantHorizonsData,
    paths: &GamePaths,
    cancel: &AtomicBool,
    logger: &Arc<Logger>,
    progress: &mut dyn FnMut(u64, u64),
) -> AppResult<DistantHorizonsSync> {
    let destination = target_dir(paths, &config.folder)?;
    let digest = resolve_digest(downloader, config)?;
    if is_current(paths, config, &digest) {
        return Ok(DistantHorizonsSync {
            status: "current".to_string(),
            version: config.version.clone(),
            folder: config.folder.clone(),
            files: 0,
            bytes: 0,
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
    downloader.download(
        &config.url,
        &archive,
        &ExpectedFile::sha256(digest.clone(), (config.size > 0).then_some(config.size)),
        |current, total| progress(current, total),
        cancel,
    )?;

    let staging = state.join(format!("staging-{run}"));
    fs::create_dir_all(&staging)?;
    let extracted = extract(&archive, &staging);
    let _ = fs::remove_file(&archive);
    let (files, bytes) = match extracted {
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
    replace(&destination, &staging)?;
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
            "Server LOD data {} installed into {} ({} file(s), {} bytes)",
            config.version, config.folder, files, bytes
        ),
    );
    Ok(DistantHorizonsSync {
        status: "downloaded".to_string(),
        version: config.version.clone(),
        folder: config.folder.clone(),
        files,
        bytes,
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
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(status.status, "downloaded");
        assert_eq!(status.files, 2);
        let target = target_dir(&paths, "Sky & Beyond").unwrap();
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
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(again.status, "current");
    }

    #[test]
    fn replaces_an_older_cache_only_after_a_complete_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let target = target_dir(&paths, "Sky & Beyond").unwrap();
        fs::create_dir_all(target.join("overworld")).unwrap();
        fs::write(target.join("overworld/DistantHorizons.sqlite"), b"old").unwrap();
        let staging = state_dir(&paths).join("staging-test");
        fs::create_dir_all(staging.join("overworld")).unwrap();
        fs::write(staging.join("overworld/DistantHorizons.sqlite"), b"new").unwrap();
        replace(&target, &staging).unwrap();
        assert_eq!(
            fs::read(target.join("overworld/DistantHorizons.sqlite")).unwrap(),
            b"new"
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
        let error = extract(&archive_path, &staging).unwrap_err();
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

        let mut sidecar = data.clone();
        sidecar.sha256 = String::new();
        sidecar.size = 0;
        let sidecar = sidecar.validated().expect("a sidecar digest and size may be omitted");
        assert!(sidecar.sha256.is_empty());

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
            &paths,
            &cancel,
            &logger(dir.path()),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(status.status, "downloaded");
        assert!(target_dir(&paths, "Sky & Beyond")
            .unwrap()
            .join("overworld/DistantHorizons.sqlite")
            .is_file());
    }
}
