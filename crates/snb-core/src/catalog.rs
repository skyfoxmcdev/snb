//! In-launcher catalogue browser for Modrinth and CurseForge.
//!
//! Players can search mods, shaders and resource packs from inside the
//! launcher and install them into the dedicated instance without leaving it.
//! Every download is restricted to the providers' own CDNs, sized, and
//! checksum-verified before it is moved into `mods/`, `shaderpacks/` or
//! `resourcepacks/`.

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
const CURSEFORGE_API: &str = "https://api.curseforge.com/v1";
const CURSEFORGE_GAME_ID: u32 = 432;
const CURSEFORGE_NEOFORGE: u32 = 6;
const PAGE_SIZE: u32 = 24;
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
/// Hard ceiling for a single catalogue download.
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CatalogProvider {
    Modrinth,
    Curseforge,
}

impl CatalogProvider {
    fn parse(value: &str) -> AppResult<Self> {
        match value {
            "modrinth" => Ok(Self::Modrinth),
            "curseforge" => Ok(Self::Curseforge),
            _ => Err(AppError::new("catalog_source_invalid")),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::Curseforge => "curseforge",
        }
    }
}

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

    fn curseforge_class(self) -> u32 {
        match self {
            Self::Mod => 6,
            Self::Shader => 6552,
            Self::Resourcepack => 12,
        }
    }
}

/// One search result, shaped for the React panel.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogHit {
    pub source: String,
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub author: String,
    pub summary: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub kind: String,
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

/// Only the providers' own HTTPS CDNs may be embedded as icons or downloaded
/// from, so a tampered API response cannot point the launcher elsewhere.
fn trusted_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "modrinth.com" || host.ends_with(".modrinth.com") || host.ends_with(".forgecdn.net")
}

fn trusted_url(raw: &str) -> Option<String> {
    let url = validate_url(raw, false).ok()?;
    if trusted_host(url.host_str().unwrap_or("")) {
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

fn parse_modrinth_hits(body: &Value, kind: CatalogKind) -> AppResult<Vec<CatalogHit>> {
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
            Some(CatalogHit {
                source: CatalogProvider::Modrinth.as_str().to_string(),
                project_id,
                slug: if slug.is_empty() { name.clone() } else { slug },
                name: if name.is_empty() { "Unknown project".to_string() } else { name },
                author: text(hit, "author", 80),
                summary: text(hit, "description", 400),
                icon_url: icon_url(hit.get("icon_url")),
                downloads: digits(hit, "downloads"),
                kind: kind.modrinth_type().to_string(),
            })
        })
        .collect())
}

fn parse_curseforge_hits(body: &Value, kind: CatalogKind) -> AppResult<Vec<CatalogHit>> {
    let hits = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("catalog_response_invalid"))?;
    Ok(hits
        .iter()
        .filter_map(|hit| {
            let project_id = hit
                .get("id")
                .and_then(Value::as_u64)
                .map(|id| id.to_string())?;
            let name = text(hit, "name", 140);
            let author = hit
                .get("authors")
                .and_then(Value::as_array)
                .and_then(|authors| authors.first())
                .map(|author| text(author, "name", 80))
                .unwrap_or_default();
            let icon = hit
                .get("logo")
                .and_then(|logo| {
                    logo.get("thumbnailUrl")
                        .or_else(|| logo.get("url"))
                })
                .and_then(|value| value.as_str());
            Some(CatalogHit {
                source: CatalogProvider::Curseforge.as_str().to_string(),
                project_id,
                slug: text(hit, "slug", 80),
                name: if name.is_empty() { "Unknown project".to_string() } else { name },
                author,
                summary: text(hit, "summary", 400),
                icon_url: trusted_url(icon.unwrap_or("")),
                downloads: digits(hit, "downloadCount"),
                kind: kind.modrinth_type().to_string(),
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
    })
}

/// Modrinth returns the versions of one project, newest first.
fn pick_modrinth_file(body: &Value) -> AppResult<CatalogFile> {
    let versions = body
        .as_array()
        .ok_or_else(|| AppError::new("catalog_response_invalid"))?;
    for version in versions {
        let version_number = text(version, "version_number", 60);
        let Some(files) = version.get("files").and_then(Value::as_array) else {
            continue;
        };
        let chosen = files
            .iter()
            .find(|file| file.get("primary").and_then(Value::as_bool).unwrap_or(false))
            .or_else(|| files.first());
        let Some(file) = chosen else { continue };
        let sha1 = file
            .get("hashes")
            .and_then(|hashes| hashes.get("sha1"))
            .and_then(Value::as_str)
            .map(str::to_string);
        return file_from(
            file.get("url").and_then(Value::as_str).unwrap_or(""),
            file.get("filename").and_then(Value::as_str).unwrap_or(""),
            sha1,
            digits(file, "size"),
            version_number,
        );
    }
    Err(AppError::new("catalog_file_missing"))
}

fn file_date(value: &Value) -> String {
    value
        .get("fileDate")
        .map(|date| match date {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default()
}

/// CurseForge returns the files of one mod; prefer a published release and the
/// most recent upload with a download URL (some authors disable distribution).
fn pick_curseforge_file(body: &Value) -> AppResult<CatalogFile> {
    let files = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("catalog_response_invalid"))?;
    let mut candidates: Vec<&Value> = files
        .iter()
        .filter(|file| {
            !text(file, "downloadUrl", 2048).is_empty()
                && !text(file, "fileName", 200).is_empty()
        })
        .collect();
    if candidates.is_empty() {
        return Err(AppError::new("catalog_download_unavailable"));
    }
    candidates.sort_by(|a, b| file_date(b).cmp(&file_date(a)));
    let release = candidates
        .iter()
        .find(|file| digits(file, "releaseType") == 1)
        .copied();
    let chosen = release.unwrap_or(candidates[0]);
    let sha1 = chosen
        .get("hashes")
        .and_then(Value::as_array)
        .and_then(|hashes| {
            hashes.iter().find_map(|hash| {
                (digits(hash, "algo") == 1)
                    .then(|| text(hash, "value", 64))
                    .filter(|value| !value.is_empty())
            })
        });
    file_from(
        &text(chosen, "downloadUrl", 2048),
        &text(chosen, "fileName", 200),
        sha1,
        digits(chosen, "fileLength"),
        digits(chosen, "id").to_string(),
    )
}

/// Search one provider. CurseForge needs an API key; Modrinth is public.
pub fn search(
    downloader: &Downloader,
    provider: &str,
    kind: &str,
    query: &str,
    offset: u32,
    game_version: &str,
    api_key: Option<&str>,
) -> AppResult<Vec<CatalogHit>> {
    let provider = CatalogProvider::parse(provider)?;
    let kind = CatalogKind::parse(kind)?;
    let query = query.trim().chars().take(100).collect::<String>();
    let body = match provider {
        CatalogProvider::Modrinth => {
            let mut facets: Vec<Vec<String>> = vec![
                vec![format!("project_type:{}", kind.modrinth_type())],
                vec![format!("versions:{game_version}")],
            ];
            if kind == CatalogKind::Mod {
                facets.push(vec!["categories:neoforge".to_string()]);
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
            json_body(&downloader.fetch_text(&url, MAX_JSON_BYTES, TIMEOUT)?)?
        }
        CatalogProvider::Curseforge => {
            let key = api_key
                .map(str::trim)
                .filter(|key| !key.is_empty())
                .ok_or_else(|| AppError::new("catalog_source_unavailable"))?;
            let mut pairs = vec![
                ("gameId", CURSEFORGE_GAME_ID.to_string()),
                ("classId", kind.curseforge_class().to_string()),
                ("gameVersion", game_version.to_string()),
                ("sortField", "2".to_string()),
                ("sortOrder", "desc".to_string()),
                ("pageSize", PAGE_SIZE.to_string()),
                ("index", offset.to_string()),
            ];
            if kind == CatalogKind::Mod {
                pairs.push(("modLoaderType", CURSEFORGE_NEOFORGE.to_string()));
            }
            if !query.is_empty() {
                pairs.push(("searchFilter", query));
            }
            let url = query_url(&format!("{CURSEFORGE_API}/mods/search"), &pairs)?;
            let text = downloader.fetch_text_with_headers(
                &url,
                &[("x-api-key", key), ("Accept", "application/json")],
                MAX_JSON_BYTES,
                TIMEOUT,
            )?;
            json_body(&text)?
        }
    };
    match provider {
        CatalogProvider::Modrinth => parse_modrinth_hits(&body, kind),
        CatalogProvider::Curseforge => parse_curseforge_hits(&body, kind),
    }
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

/// Resolve the newest file of a project that matches the instance.
pub fn resolve_file(
    downloader: &Downloader,
    provider: &str,
    kind: &str,
    project_id: &str,
    game_version: &str,
    api_key: Option<&str>,
) -> AppResult<CatalogFile> {
    let provider = CatalogProvider::parse(provider)?;
    let kind = CatalogKind::parse(kind)?;
    let project_id = valid_project_id(project_id)?;
    let body = match provider {
        CatalogProvider::Modrinth => {
            let mut pairs = vec![("game_versions", Value::from(vec![game_version]).to_string())];
            if kind == CatalogKind::Mod {
                pairs.push(("loaders", Value::from(vec!["neoforge"]).to_string()));
            }
            let url = query_url(
                &format!("{MODRINTH_API}/project/{project_id}/version"),
                &pairs,
            )?;
            json_body(&downloader.fetch_text(&url, MAX_JSON_BYTES, TIMEOUT)?)?
        }
        CatalogProvider::Curseforge => {
            let key = api_key
                .map(str::trim)
                .filter(|key| !key.is_empty())
                .ok_or_else(|| AppError::new("catalog_source_unavailable"))?;
            let mut pairs = vec![
                ("gameVersion", game_version.to_string()),
                ("pageSize", "50".to_string()),
            ];
            if kind == CatalogKind::Mod {
                pairs.push(("modLoaderType", CURSEFORGE_NEOFORGE.to_string()));
            }
            let url = query_url(
                &format!("{CURSEFORGE_API}/mods/{project_id}/files"),
                &pairs,
            )?;
            let text = downloader.fetch_text_with_headers(
                &url,
                &[("x-api-key", key), ("Accept", "application/json")],
                MAX_JSON_BYTES,
                TIMEOUT,
            )?;
            json_body(&text)?
        }
    };
    match provider {
        CatalogProvider::Modrinth => pick_modrinth_file(&body),
        CatalogProvider::Curseforge => pick_curseforge_file(&body),
    }
}

fn install_name(raw: &str, kind: CatalogKind) -> AppResult<String> {
    let name = sanitize_file_name(raw)?;
    if !name.to_ascii_lowercase().ends_with(kind.extension()) {
        return Err(AppError::new("catalog_file_invalid"));
    }
    Ok(name)
}

/// Download a project file into `destination` and return what was installed.
/// The download goes through the shared resumable downloader, so the final
/// rename only happens after the size and checksum were verified.
pub fn install(
    downloader: &Downloader,
    provider: &str,
    kind: &str,
    project_id: &str,
    destination: &Path,
    game_version: &str,
    api_key: Option<&str>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> AppResult<CatalogFile> {
    let parsed_kind = CatalogKind::parse(kind)?;
    let file = resolve_file(
        downloader,
        provider,
        kind,
        project_id,
        game_version,
        api_key,
    )?;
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

    #[test]
    fn parses_modrinth_search_results() {
        let body = serde_json::json!({
            "hits": [
                {
                    "project_id": "AANobbMI",
                    "slug": "sodium",
                    "title": "Sodium",
                    "description": "Modern rendering engine",
                    "author": "jellysquid3",
                    "icon_url": "https://cdn.modrinth.com/data/AANobbMI/icon.png",
                    "downloads": 41000000
                },
                {
                    "project_id": "",
                    "slug": "broken",
                    "title": "Broken"
                }
            ]
        });
        let hits = parse_modrinth_hits(&body, CatalogKind::Mod).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].project_id, "AANobbMI");
        assert_eq!(hits[0].source, "modrinth");
        assert_eq!(hits[0].downloads, 41_000_000);
        assert_eq!(hits[0].kind, "mod");
    }

    #[test]
    fn parses_curseforge_search_results_and_drops_foreign_icons() {
        let body = serde_json::json!({
            "data": [
                {
                    "id": 238222,
                    "name": "Just Enough Items",
                    "slug": "jei",
                    "summary": "View items and recipes",
                    "downloadCount": 900000000u64,
                    "logo": { "thumbnailUrl": "https://media.forgecdn.net/avatars/jei.png" },
                    "authors": [{ "name": "mezz" }]
                },
                {
                    "id": 7,
                    "name": "Evil",
                    "logo": { "thumbnailUrl": "https://evil.example.com/x.png" }
                }
            ]
        });
        let hits = parse_curseforge_hits(&body, CatalogKind::Shader).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].author, "mezz");
        assert!(hits[0].icon_url.is_some());
        assert!(hits[1].icon_url.is_none(), "icons must stay on provider CDNs");
        assert_eq!(hits[1].kind, "shader");
    }

    #[test]
    fn picks_the_primary_modrinth_file() {
        let body = serde_json::json!([
            {
                "version_number": "0.6.0",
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
        let file = pick_modrinth_file(&body).unwrap();
        assert_eq!(file.file_name, "sodium-0.6.0+mc1.21.1.jar");
        assert_eq!(file.version, "0.6.0");
        assert_eq!(file.size, 1024);
        assert_eq!(file.sha1.as_deref(), Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
        assert_eq!(install_name(&file.file_name, CatalogKind::Mod).unwrap(), file.file_name);
        assert!(install_name(&file.file_name, CatalogKind::Shader).is_err());
    }

    #[test]
    fn picks_a_published_curseforge_file_and_reports_disabled_distribution() {
        let body = serde_json::json!({
            "data": [
                {
                    "id": 1,
                    "fileName": "beta.jar",
                    "releaseType": 2,
                    "fileDate": "2026-10-01T00:00:00Z",
                    "fileLength": 100,
                    "downloadUrl": "https://edge.forgecdn.net/files/1/beta.jar",
                    "hashes": [{ "algo": 1, "value": "cccccccccccccccccccccccccccccccccccccccc" }]
                },
                {
                    "id": 2,
                    "fileName": "release.jar",
                    "releaseType": 1,
                    "fileDate": "2026-09-01T00:00:00Z",
                    "fileLength": 200,
                    "downloadUrl": "https://edge.forgecdn.net/files/2/release.jar",
                    "hashes": [{ "algo": 1, "value": "dddddddddddddddddddddddddddddddddddddddd" }]
                },
                {
                    "id": 3,
                    "fileName": "blocked.jar",
                    "releaseType": 1,
                    "fileDate": "2026-11-01T00:00:00Z",
                    "fileLength": 300,
                    "downloadUrl": null
                }
            ]
        });
        let file = pick_curseforge_file(&body).unwrap();
        assert_eq!(file.file_name, "release.jar");
        assert_eq!(file.sha1.as_deref(), Some("dddddddddddddddddddddddddddddddddddddddd"));

        let empty = serde_json::json!({ "data": [ { "id": 4, "fileName": "x.jar", "downloadUrl": null } ] });
        assert_eq!(
            pick_curseforge_file(&empty).unwrap_err().code(),
            "catalog_download_unavailable"
        );
    }

    #[test]
    fn rejects_untrusted_download_hosts() {
        assert!(trusted_url("https://cdn.modrinth.com/data/x/y.jar").is_some());
        assert!(trusted_url("https://edge.forgecdn.net/files/1/2.jar").is_some());
        assert!(trusted_url("http://cdn.modrinth.com/data/x/y.jar").is_none());
        assert!(trusted_url("https://cdn.modrinth.com.evil.test/y.jar").is_none());
        assert!(trusted_url("https://127.0.0.1/y.jar").is_none());
    }

    #[test]
    fn curseforge_requires_an_api_key() {
        let downloader = Downloader::new().unwrap();
        let error = search(
            &downloader,
            "curseforge",
            "mod",
            "",
            0,
            "1.21.1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code(), "catalog_source_unavailable");
    }

    #[test]
    fn validates_project_identifiers() {
        assert!(valid_project_id("AANobbMI").is_ok());
        assert!(valid_project_id("238222").is_ok());
        assert!(valid_project_id("../etc").is_err());
        assert!(valid_project_id("a/b").is_err());
        assert!(valid_project_id("").is_err());
    }
}
