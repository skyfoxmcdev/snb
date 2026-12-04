//! In-launcher catalogue browser backed by Modrinth's public API.
//!
//! Players can search mods, shaders and resource packs from inside the
//! launcher and install them into the dedicated instance without leaving it.
//! Every download is restricted to Modrinth's own CDN, sized, and
//! checksum-verified before it is moved into `mods/`, `shaderpacks/` or
//! `resourcepacks/`.
//!
//! Mods are browsed across every Minecraft version NeoForge build of a
//! project: the search only requires the NeoForge loader, the player sees the
//! full version list with the recommended one highlighted, and a version that
//! is not declared compatible with the instance's game version must be
//! explicitly confirmed before it is installed.

use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::http::{Downloader, ExpectedFile};
use crate::util::{sanitize_file_name, validate_url};

const MODRINTH_API: &str = "https://api.modrinth.com/v2";
const PAGE_SIZE: u32 = 24;
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
/// Hard ceiling for a single catalogue download.
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_VERSIONS: usize = 80;
// Modrinth lists game versions oldest-first, so the list must not be truncated
// before the compatibility check: JEI alone declares more than 45 versions.
const MAX_LISTED_GAME_VERSIONS: usize = 128;
const TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CatalogKind {
    Mod,
    Shader,
    Resourcepack,
}

impl CatalogKind {
    fn parse(value: &str) -> AppResult<Self> {
        match value {
            "mod" => Ok(Self::Mod),
            "shader" => Ok(Self::Shader),
            "resourcepack" => Ok(Self::Resourcepack),
            _ => Err(AppError::new("catalog_kind_invalid")),
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Mod => ".jar",
            Self::Shader | Self::Resourcepack => ".zip",
        }
    }

    fn modrinth_type(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Shader => "shader",
            Self::Resourcepack => "resourcepack",
        }
    }
}

/// One search result, shaped for the React panel.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogHit {
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub author: String,
    pub summary: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub kind: String,
    /// Declared Minecraft versions of the project (newest first).
    pub game_versions: Vec<String>,
    /// Whether the project declares this instance's Minecraft version.
    pub compatible: bool,
}

/// One published version of a project, as shown in the version picker.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogVersion {
    pub id: String,
    pub version_number: String,
    pub name: String,
    /// "release", "beta" or "alpha".
    pub channel: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub published: String,
    pub downloads: u64,
    /// Declares the instance's Minecraft version and the NeoForge loader.
    pub compatible: bool,
    /// Newest compatible release (or newest compatible build) of the project.
    pub recommended: bool,
}

/// The file selected for a project, already validated against the instance's
/// Minecraft version and loader.
#[derive(Debug, Clone)]
pub struct CatalogFile {
    pub file_name: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: u64,
    pub version: String,
    pub version_id: String,
    pub compatible: bool,
}

impl CatalogFile {
    fn expected(&self) -> ExpectedFile {
        ExpectedFile {
            sha1: self.sha1.clone(),
            sha256: None,
            size: (self.size > 0).then_some(self.size),
        }
    }
}

fn text(value: &Value, key: &str, max: usize) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(max)
        .collect()
}

fn digits(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn string_list(value: Option<&Value>, max_items: usize) -> Vec<String> {
    let mut items = Vec::new();
    if let Some(array) = value.and_then(Value::as_array) {
        for item in array.iter().take(max_items) {
            let Some(raw) = item.as_str() else { continue };
            let trimmed = raw.trim();
            if !trimmed.is_empty() && trimmed.len() <= 32 {
                items.push(trimmed.to_string());
            }
        }
    }
    items
}

/// Only `*.modrinth.com` over HTTPS may be embedded as an icon or downloaded
/// from, so a tampered API response cannot point the launcher elsewhere.
fn trusted_url(raw: &str) -> Option<String> {
    let url = validate_url(raw, false).ok()?;
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    if host == "modrinth.com" || host.ends_with(".modrinth.com") {
        Some(url.to_string())
    } else {
        None
    }
}

fn icon_url(value: Option<&Value>) -> Option<String> {
    let raw = value?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    trusted_url(raw)
}

fn query_url(base: &str, pairs: &[(&str, String)]) -> AppResult<String> {
    let mut url = url::Url::parse(base).map_err(|_| AppError::new("catalog_url_invalid"))?;
    {
        let mut query = url.query_pairs_mut();
        for (key, value) in pairs {
            query.append_pair(key, value);
        }
    }
    Ok(url.to_string())
}

fn json_body(text: &str) -> AppResult<Value> {
    serde_json::from_str(text).map_err(|_| AppError::new("catalog_response_invalid"))
}

/// A version is compatible when it declares the instance's Minecraft version
/// and, for mods, the NeoForge loader.
fn version_compatible(version: &Value, kind: CatalogKind, game_version: &str) -> bool {
    let games = string_list(version.get("game_versions"), MAX_LISTED_GAME_VERSIONS);
    if !games.iter().any(|game| game == game_version) {
        return false;
    }
    if kind == CatalogKind::Mod {
        let loaders = string_list(version.get("loaders"), 16);
        return loaders.iter().any(|loader| loader == "neoforge");
    }
    true
}

fn version_channel(version: &Value) -> String {
    let channel = text(version, "version_type", 16).to_ascii_lowercase();
    match channel.as_str() {
        "release" | "beta" | "alpha" => channel,
        _ => "release".to_string(),
    }
}

fn parse_hits(body: &Value, kind: CatalogKind, game_version: &str) -> AppResult<Vec<CatalogHit>> {
    let hits = body
        .get("hits")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("catalog_response_invalid"))?;
    Ok(hits
        .iter()
        .filter_map(|hit| {
            let project_id = text(hit, "project_id", 64);
            if project_id.is_empty() {
                return None;
            }
            let slug = text(hit, "slug", 80);
            let name = text(hit, "title", 140);
            let game_versions = string_list(hit.get("versions"), MAX_LISTED_GAME_VERSIONS);
            let loaders = string_list(hit.get("loaders"), 16);
            // The search keeps the NeoForge loader facet for mods, but a
            // project can still be NeoForge-only on older releases.
            let compatible = game_versions.iter().any(|game| game == game_version)
                && (kind != CatalogKind::Mod
                    || loaders.is_empty()
                    || loaders.iter().any(|loader| loader == "neoforge"));
            Some(CatalogHit {
                project_id,
                slug: if slug.is_empty() { name.clone() } else { slug },
                name: if name.is_empty() {
                    "Unknown project".to_string()
                } else {
                    name
                },
                author: text(hit, "author", 80),
                summary: text(hit, "description", 400),
                icon_url: icon_url(hit.get("icon_url")),
                downloads: digits(hit, "downloads"),
                kind: kind.modrinth_type().to_string(),
                game_versions,
                compatible,
            })
        })
        .collect())
}

fn checked_size(size: u64) -> AppResult<u64> {
    if size > MAX_FILE_BYTES {
        return Err(AppError::with_detail(
            "catalog_file_too_large",
            format!("{size} bytes"),
        ));
    }
    Ok(size)
}

fn file_from(
    raw_url: &str,
    raw_name: &str,
    sha1: Option<String>,
    size: u64,
    version: String,
    version_id: String,
    compatible: bool,
) -> AppResult<CatalogFile> {
    let url = trusted_url(raw_url).ok_or_else(|| AppError::new("catalog_download_untrusted"))?;
    let file_name = raw_name.trim().to_string();
    if file_name.is_empty() {
        return Err(AppError::new("catalog_file_invalid"));
    }
    Ok(CatalogFile {
        file_name,
        url,
        sha1: sha1.filter(|value| {
            value.len() == 40 && value.chars().all(|c| c.is_ascii_hexdigit())
        }),
        size: checked_size(size)?,
        version,
        version_id,
        compatible,
    })
}

/// Build the primary file of one Modrinth version object.
fn file_from_version(
    version: &Value,
    kind: CatalogKind,
    game_version: &str,
) -> AppResult<CatalogFile> {
    let Some(files) = version.get("files").and_then(Value::as_array) else {
        return Err(AppError::new("catalog_file_missing"));
    };
    let chosen = files
        .iter()
        .find(|file| file.get("primary").and_then(Value::as_bool).unwrap_or(false))
        .or_else(|| files.first())
        .ok_or_else(|| AppError::new("catalog_file_missing"))?;
    let sha1 = chosen
        .get("hashes")
        .and_then(|hashes| hashes.get("sha1"))
        .and_then(Value::as_str)
        .map(str::to_string);
    file_from(
        chosen.get("url").and_then(Value::as_str).unwrap_or(""),
        chosen.get("filename").and_then(Value::as_str).unwrap_or(""),
        sha1,
        digits(chosen, "size"),
        text(version, "version_number", 60),
        text(version, "id", 64),
        version_compatible(version, kind, game_version),
    )
}

fn parse_versions(body: &Value, kind: CatalogKind, game_version: &str) -> AppResult<Vec<CatalogVersion>> {
    let versions = body
        .as_array()
        .ok_or_else(|| AppError::new("catalog_response_invalid"))?;
    let mut out: Vec<CatalogVersion> = Vec::new();
    for version in versions.iter().take(MAX_VERSIONS * 2) {
        let id = text(version, "id", 64);
        if id.is_empty() {
            continue;
        }
        let loaders = string_list(version.get("loaders"), 16);
        if kind == CatalogKind::Mod && !loaders.iter().any(|loader| loader == "neoforge") {
            continue;
        }
        let compatible = version_compatible(version, kind, game_version);
        out.push(CatalogVersion {
            id,
            version_number: text(version, "version_number", 60),
            name: text(version, "name", 120),
            channel: version_channel(version),
            game_versions: string_list(version.get("game_versions"), MAX_LISTED_GAME_VERSIONS),
            loaders,
            published: text(version, "date_published", 40),
            downloads: digits(version, "downloads"),
            compatible,
            recommended: false,
        });
        if out.len() >= MAX_VERSIONS {
            break;
        }
    }
    mark_recommended(&mut out);
    Ok(out)
}

/// The recommended build is the newest compatible release; when the project
/// only published betas for this version, the newest compatible build; when
/// nothing matches at all, the newest published build (flagged incompatible).
fn mark_recommended(versions: &mut [CatalogVersion]) {
    if versions.is_empty() {
        return;
    }
    let preferred = versions
        .iter()
        .position(|version| version.compatible && version.channel == "release")
        .or_else(|| versions.iter().position(|version| version.compatible))
        .unwrap_or(0);
    if let Some(version) = versions.get_mut(preferred) {
        version.recommended = true;
    }
}

/// Search Modrinth. Mods are searched across every NeoForge version so the
/// player is not limited to builds published for this exact Minecraft version;
/// shaders and resource packs keep a version filter because their metadata is
/// not loader-bound.
pub fn search(
    downloader: &Downloader,
    kind: &str,
    query: &str,
    offset: u32,
    game_version: &str,
) -> AppResult<Vec<CatalogHit>> {
    let kind = CatalogKind::parse(kind)?;
    let query = query.trim().chars().take(100).collect::<String>();
    let mut facets: Vec<Vec<String>> = vec![vec![format!(
        "project_type:{}",
        kind.modrinth_type()
    )]];
    match kind {
        CatalogKind::Mod => facets.push(vec!["categories:neoforge".to_string()]),
        CatalogKind::Shader | CatalogKind::Resourcepack => {
            facets.push(vec![format!("versions:{game_version}")])
        }
    }
    let url = query_url(
        &format!("{MODRINTH_API}/search"),
        &[
            ("query", query),
            ("limit", PAGE_SIZE.to_string()),
            ("offset", offset.to_string()),
            ("facets", Value::from(facets).to_string()),
        ],
    )?;
    let body = json_body(&downloader.fetch_text(&url, MAX_JSON_BYTES, TIMEOUT)?)?;
    parse_hits(&body, kind, game_version)
}

fn valid_project_id(project_id: &str) -> AppResult<&str> {
    let trimmed = project_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(AppError::new("catalog_project_invalid"));
    }
    Ok(trimmed)
}

fn valid_version_id(version_id: &str) -> AppResult<&str> {
    let trimmed = version_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(AppError::new("catalog_version_invalid"));
    }
    Ok(trimmed)
}

fn project_versions_url(project_id: &str) -> String {
    format!("{MODRINTH_API}/project/{project_id}/version")
}

fn fetch_versions_json(downloader: &Downloader, project_id: &str) -> AppResult<Value> {
    let url = project_versions_url(project_id);
    json_body(&downloader.fetch_text(&url, MAX_JSON_BYTES, TIMEOUT)?)
}

/// Every published NeoForge version of a project, newest first, with the
/// recommended build and the compatibility of each entry for this instance.
pub fn list_versions(
    downloader: &Downloader,
    kind: &str,
    project_id: &str,
    game_version: &str,
) -> AppResult<Vec<CatalogVersion>> {
    let kind = CatalogKind::parse(kind)?;
    let project_id = valid_project_id(project_id)?;
    let body = fetch_versions_json(downloader, project_id)?;
    parse_versions(&body, kind, game_version)
}

/// Resolve one version (or the recommended one) of a project.
fn resolve_file(
    downloader: &Downloader,
    kind: CatalogKind,
    project_id: &str,
    version_id: Option<&str>,
    game_version: &str,
) -> AppResult<CatalogFile> {
    let body = fetch_versions_json(downloader, project_id)?;
    let versions = body
        .as_array()
        .ok_or_else(|| AppError::new("catalog_response_invalid"))?;
    let version = match version_id {
        Some(version_id) => {
            let version_id = valid_version_id(version_id)?;
            versions
                .iter()
                .find(|version| text(version, "id", 64) == version_id)
                .ok_or_else(|| AppError::with_detail("catalog_version_missing", version_id.to_string()))?
        }
        None => {
            let listed = parse_versions(&body, kind, game_version)?;
            let chosen = listed
                .iter()
                .find(|version| version.recommended)
                .map(|version| version.id.clone())
                .ok_or_else(|| AppError::new("catalog_file_missing"))?;
            versions
                .iter()
                .find(|version| text(version, "id", 64) == chosen)
                .ok_or_else(|| AppError::new("catalog_file_missing"))?
        }
    };
    let file = file_from_version(version, kind, game_version)?;
    if kind == CatalogKind::Mod {
        let loaders = string_list(version.get("loaders"), 16);
        if !loaders.iter().any(|loader| loader == "neoforge") {
            return Err(AppError::new("catalog_version_loader_mismatch"));
        }
    }
    Ok(file)
}

/// Resolve the recommended file of a project for this instance.
pub fn recommended_file(
    downloader: &Downloader,
    kind: &str,
    project_id: &str,
    game_version: &str,
) -> AppResult<CatalogFile> {
    let kind = CatalogKind::parse(kind)?;
    let project_id = valid_project_id(project_id)?;
    resolve_file(downloader, kind, project_id, None, game_version)
}

fn install_name(raw: &str, kind: CatalogKind) -> AppResult<String> {
    let name = sanitize_file_name(raw)?;
    if !name.to_ascii_lowercase().ends_with(kind.extension()) {
        return Err(AppError::new("catalog_file_invalid"));
    }
    Ok(name)
}

/// A version that does not declare the instance's game version is only
/// installed after the player explicitly acknowledged the warning.
fn check_confirmation(compatible: bool, allow_incompatible: bool) -> AppResult<()> {
    if compatible || allow_incompatible {
        Ok(())
    } else {
        Err(AppError::new("catalog_version_incompatible"))
    }
}

/// Download a project file into `destination` and return what was installed.
/// The download goes through the shared resumable downloader, so the final
/// rename only happens after the size and checksum were verified.
///
/// A version that does not declare this instance's Minecraft version is only
/// installed when `allow_incompatible` is set: the UI shows the warning and
/// asks the player to confirm before calling again.
#[allow(clippy::too_many_arguments)]
pub fn install(
    downloader: &Downloader,
    kind: &str,
    project_id: &str,
    version_id: Option<&str>,
    destination: &Path,
    game_version: &str,
    allow_incompatible: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> AppResult<CatalogFile> {
    let parsed_kind = CatalogKind::parse(kind)?;
    let project_id = valid_project_id(project_id)?;
    let file = resolve_file(downloader, parsed_kind, project_id, version_id, game_version)?;
    check_confirmation(file.compatible, allow_incompatible).map_err(|_| {
        AppError::with_detail(
            "catalog_version_incompatible",
            format!("Minecraft {game_version}"),
        )
    })?;
    let file_name = install_name(&file.file_name, parsed_kind)?;
    fs::create_dir_all(destination)?;
    let target = destination.join(&file_name);
    let size = downloader.download(&file.url, &target, &file.expected(), progress, cancel)?;
    Ok(CatalogFile {
        file_name,
        size,
        ..file
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version_json(id: &str, number: &str, games: &[&str], channel: &str) -> Value {
        serde_json::json!({
            "id": id,
            "project_id": "AANobbMI",
            "version_number": number,
            "name": format!("Sodium {number}"),
            "version_type": channel,
            "game_versions": games,
            "loaders": ["neoforge"],
            "date_published": "2026-01-01T00:00:00Z",
            "downloads": 42,
            "files": [
                {
                    "primary": true,
                    "filename": format!("sodium-{number}.jar"),
                    "url": format!("https://cdn.modrinth.com/data/AANobbMI/{id}.jar"),
                    "size": 1024,
                    "hashes": { "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" }
                }
            ]
        })
    }

    #[test]
    fn parses_search_results_with_version_compatibility() {
        let body = serde_json::json!({
            "hits": [
                {
                    "project_id": "AANobbMI",
                    "slug": "sodium",
                    "title": "Sodium",
                    "description": "Modern rendering engine",
                    "author": "jellysquid3",
                    "icon_url": "https://cdn.modrinth.com/data/AANobbMI/icon.png",
                    "downloads": 41000000,
                    "versions": ["1.21.1", "1.20.1"],
                    "loaders": ["neoforge"]
                },
                {
                    "project_id": "",
                    "slug": "broken",
                    "title": "Broken"
                }
            ]
        });
        let hits = parse_hits(&body, CatalogKind::Mod, "1.21.1").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].project_id, "AANobbMI");
        assert_eq!(hits[0].downloads, 41_000_000);
        assert_eq!(hits[0].kind, "mod");
        assert!(hits[0].compatible);
        assert_eq!(hits[0].game_versions, vec!["1.21.1", "1.20.1"]);

        let old = parse_hits(&body, CatalogKind::Mod, "1.19.2").unwrap();
        assert!(!old[0].compatible, "an older instance must see the mismatch");
    }

    #[test]
    fn drops_foreign_icons() {
        let body = serde_json::json!({
            "hits": [
                { "project_id": "x", "title": "X", "icon_url": "https://evil.example.com/x.png" },
                { "project_id": "y", "title": "Y", "icon_url": "https://cdn.modrinth.com/data/y/icon.png" }
            ]
        });
        let hits = parse_hits(&body, CatalogKind::Shader, "1.21.1").unwrap();
        assert!(hits[0].icon_url.is_none(), "icons must stay on the Modrinth CDN");
        assert!(hits[1].icon_url.is_some());
        assert_eq!(hits[1].kind, "shader");
    }

    #[test]
    fn lists_every_neoforge_version_and_marks_the_release() {
        let body = serde_json::json!([
            version_json("beta", "0.7.0-beta", &["1.21.1"], "beta"),
            version_json("release", "0.6.11", &["1.21.1"], "release"),
            version_json("old", "1.4.3", &["1.16.5"], "release"),
            {
                "id": "fabric-only",
                "project_id": "AANobbMI",
                "version_number": "9.9.9",
                "files": [],
                "game_versions": ["1.21.1"],
                "loaders": ["fabric"]
            }
        ]);
        let versions = parse_versions(&body, CatalogKind::Mod, "1.21.1").unwrap();
        assert_eq!(versions.len(), 3, "fabric builds must not be offered");
        assert_eq!(versions[0].id, "beta");
        assert!(!versions[0].recommended);
        assert!(versions[1].recommended, "newest compatible release is recommended");
        assert!(versions[1].compatible);
        assert!(!versions[2].compatible);
        assert_eq!(versions[2].game_versions, vec!["1.16.5"]);
    }

    #[test]
    fn recommended_falls_back_to_an_incompatible_build() {
        let body = serde_json::json!([version_json("old", "1.4.3", &["1.16.5"], "release")]);
        let versions = parse_versions(&body, CatalogKind::Mod, "1.21.1").unwrap();
        assert_eq!(versions.len(), 1);
        assert!(versions[0].recommended);
        assert!(!versions[0].compatible);
    }

    #[test]
    fn picks_the_primary_file() {
        let body = serde_json::json!([
            {
                "id": "ver",
                "version_number": "0.6.0",
                "game_versions": ["1.21.1"],
                "loaders": ["neoforge"],
                "files": [
                    {
                        "primary": false,
                        "filename": "sodium-sources.jar",
                        "url": "https://cdn.modrinth.com/data/AANobbMI/sources.jar",
                        "size": 100,
                        "hashes": { "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" }
                    },
                    {
                        "primary": true,
                        "filename": "sodium-0.6.0+mc1.21.1.jar",
                        "url": "https://cdn.modrinth.com/data/AANobbMI/sodium.jar",
                        "size": 1024,
                        "hashes": { "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" }
                    }
                ]
            }
        ]);
        let file = file_from_version(&body[0], CatalogKind::Mod, "1.21.1").unwrap();
        assert_eq!(file.file_name, "sodium-0.6.0+mc1.21.1.jar");
        assert_eq!(file.version, "0.6.0");
        assert_eq!(file.size, 1024);
        assert_eq!(file.sha1.as_deref(), Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
        assert!(file.compatible);
        assert_eq!(install_name(&file.file_name, CatalogKind::Mod).unwrap(), file.file_name);
        assert!(install_name(&file.file_name, CatalogKind::Shader).is_err());
    }

    #[test]
    fn incompatible_versions_need_an_explicit_confirmation() {
        let body = serde_json::json!([version_json("legacy", "1.4.3", &["1.16.5"], "release")]);
        let versions = parse_versions(&body, CatalogKind::Mod, "1.21.1").unwrap();
        assert!(versions[0].recommended);
        assert!(!versions[0].compatible);
        // The command layer compares `CatalogFile::compatible` against the
        // confirmation flag; an incompatible file only installs after the
        // player acknowledged the warning.
        let refused = check_confirmation(versions[0].compatible, false);
        assert_eq!(refused.unwrap_err().code(), "catalog_version_incompatible");
        assert!(check_confirmation(versions[0].compatible, true).is_ok());
        assert!(check_confirmation(true, false).is_ok());
    }

    #[test]
    fn rejects_untrusted_download_hosts() {
        assert!(trusted_url("https://cdn.modrinth.com/data/x/y.jar").is_some());
        assert!(trusted_url("http://cdn.modrinth.com/data/x/y.jar").is_none());
        assert!(trusted_url("https://cdn.modrinth.com.evil.test/y.jar").is_none());
        assert!(trusted_url("https://127.0.0.1/y.jar").is_none());
        assert!(trusted_url("https://edge.forgecdn.net/files/1/2.jar").is_none());
    }

    #[test]
    fn validates_project_identifiers() {
        assert!(valid_project_id("AANobbMI").is_ok());
        assert!(valid_project_id("238222").is_ok());
        assert!(valid_project_id("../etc").is_err());
        assert!(valid_project_id("a/b").is_err());
        assert!(valid_project_id("").is_err());
        assert!(valid_version_id("abcDEF123").is_ok());
        assert!(valid_version_id("../x").is_err());
    }
}
