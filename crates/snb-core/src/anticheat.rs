//! Client-side integrity guard ("SNB Guard").
//!
//! Scope and limits: this engine inspects **only** the launcher's own instance
//! directory (mods, disabled mods, resource packs, shaders) and the launch
//! arguments. It never scans other processes, screens, network traffic or
//! files outside the instance, and it never uploads anything. It is an
//! advisory gate for a cooperative server modpack — a modified client can
//! always bypass a client-side check, so server-side anti-cheat remains the
//! authority.
//!
//! Detection layers:
//! 1. curated mod-id, file-name token and class-package signatures;
//! 2. SHA-256 bans (owner-published rules);
//! 3. nested JAR inspection (jar-in-jar cheats);
//! 4. install ledger: tampered mods and, in strict mode, unverified mods;
//! 5. resource-pack texture analysis (transparent base textures = X-Ray);
//! 6. unsafe JVM launch arguments (`-javaagent`, boot classpath, coremods);
//! 7. enforcement: monitor, block or automatic quarantine.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::GuardRemoteRules;
use crate::error::{AppError, AppResult};
use crate::instance::GamePaths;
use crate::util::{now_ms, read_json, sha256_file, write_json_atomic};

pub const GUARD_SCHEMA_VERSION: u32 = 1;
pub const BUILTIN_RULES_VERSION: &str = "builtin-2026.11";
const LEDGER_FILE: &str = "mod-ledger.json";
const REPORT_DIR: &str = "guard";
const QUARANTINE_DIR: &str = "quarantine";
const HISTORY_LIMIT: usize = 20;
const MAX_JAR_BYTES: u64 = 256 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 2 * 1024 * 1024;
const MAX_NESTED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CLASS_ENTRIES: usize = 20_000;
const MAX_NESTED_JARS: u32 = 8;
const MAX_TEXTURE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TEXTURE_PIXELS: u64 = 4_000_000;
/// Base block textures an X-Ray pack has to make see-through. Two of them are
/// enough to be conclusive; a normal pack leaves them opaque.
const BASE_TEXTURES: [&str; 10] = [
    "stone.png",
    "deepslate.png",
    "netherrack.png",
    "dirt.png",
    "cobblestone.png",
    "andesite.png",
    "diorite.png",
    "granite.png",
    "tuff.png",
    "stone_bricks.png",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    fn weight(self) -> u32 {
        match self {
            Self::Low => 10,
            Self::Medium => 25,
            Self::High => 60,
            Self::Critical => 100,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Enforcement {
    Monitor,
    Block,
    Quarantine,
}

impl Enforcement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Monitor => "monitor",
            Self::Block => "block",
            Self::Quarantine => "quarantine",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardPolicyView {
    pub enforcement: String,
    pub block_severity: Severity,
    pub strict: bool,
    pub scan_resourcepacks: bool,
    pub scan_shaders: bool,
    pub rules_version: String,
}

#[derive(Debug, Clone)]
pub struct GuardPolicy {
    pub enforcement: Enforcement,
    pub block_severity: Severity,
    pub strict: bool,
    pub scan_resourcepacks: bool,
    pub scan_shaders: bool,
    pub rules_version: String,
}

impl GuardPolicy {
    pub fn from_remote(remote: Option<&GuardRemoteRules>) -> Self {
        let enforcement = match remote.and_then(|rules| rules.enforcement.as_deref()) {
            Some("monitor") => Enforcement::Monitor,
            Some("quarantine") => Enforcement::Quarantine,
            _ => Enforcement::Block,
        };
        let block_severity = match remote.and_then(|rules| rules.block_severity.as_deref()) {
            Some("low") => Severity::Low,
            Some("medium") => Severity::Medium,
            Some("critical") => Severity::Critical,
            _ => Severity::High,
        };
        Self {
            enforcement,
            block_severity,
            strict: remote.and_then(|rules| rules.strict).unwrap_or(false),
            scan_resourcepacks: remote
                .and_then(|rules| rules.scan_resourcepacks)
                .unwrap_or(true),
            scan_shaders: remote.and_then(|rules| rules.scan_shaders).unwrap_or(true),
            rules_version: remote
                .and_then(|rules| rules.rules_version.clone())
                .unwrap_or_else(|| BUILTIN_RULES_VERSION.to_string()),
        }
    }

    pub fn blocks(&self, severity: Severity) -> bool {
        self.enforcement != Enforcement::Monitor && severity >= self.block_severity
    }

    pub fn view(&self) -> GuardPolicyView {
        GuardPolicyView {
            enforcement: self.enforcement.as_str().to_string(),
            block_severity: self.block_severity,
            strict: self.strict,
            scan_resourcepacks: self.scan_resourcepacks,
            scan_shaders: self.scan_shaders,
            rules_version: self.rules_version.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub code: String,
    pub severity: Severity,
    pub category: String,
    pub location: String,
    pub target: String,
    pub title: String,
    pub detail: String,
    pub matched: Option<String>,
    pub path: Option<String>,
    pub sha256: Option<String>,
    pub rule_id: Option<String>,
    pub quarantinable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardReport {
    pub schema_version: u32,
    pub scanned_at_ms: u64,
    pub duration_ms: u64,
    pub rules_version: String,
    pub status: String,
    pub blocking: bool,
    pub score: u32,
    pub enforcement: String,
    pub block_severity: Severity,
    pub strict: bool,
    pub findings: Vec<Finding>,
    pub mods_scanned: u32,
    pub disabled_scanned: u32,
    pub packs_scanned: u32,
    pub shaders_scanned: u32,
    pub trusted: u32,
    pub unverified: u32,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GuardHistoryEntry {
    pub scanned_at_ms: u64,
    pub status: String,
    pub blocking: bool,
    pub score: u32,
    pub findings: u32,
    pub rules_version: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct QuarantineEntry {
    pub id: String,
    pub file_name: String,
    pub original: String,
    pub reason: String,
    pub sha256: Option<String>,
    pub quarantined_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LedgerEntry {
    pub sha256: String,
    pub source: String,
    pub project_id: Option<String>,
    pub installed_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Ledger {
    pub schema_version: u32,
    pub entries: BTreeMap<String, LedgerEntry>,
}

impl Ledger {
    fn load(managed_dir: &Path) -> Self {
        read_json::<Ledger>(&managed_dir.join(LEDGER_FILE)).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default)]
struct JarFacts {
    mod_ids: BTreeSet<String>,
    classes: Vec<String>,
    nested: u32,
}

#[derive(Debug, Clone)]
struct Rule {
    id: String,
    title: String,
    category: String,
    severity: Severity,
    tokens: Vec<String>,
    mod_ids: Vec<String>,
    class_prefixes: Vec<String>,
    hashes: Vec<String>,
}

fn rule(
    id: &str,
    title: &str,
    category: &str,
    severity: Severity,
    tokens: &[&str],
    mod_ids: &[&str],
    class_prefixes: &[&str],
) -> Rule {
    Rule {
        id: id.to_string(),
        title: title.to_string(),
        category: category.to_string(),
        severity,
        tokens: tokens.iter().map(|value| value.to_string()).collect(),
        mod_ids: mod_ids.iter().map(|value| normalize_token(value)).collect(),
        class_prefixes: class_prefixes
            .iter()
            .map(|value| value.to_string())
            .collect(),
        hashes: Vec::new(),
    }
}

/// Curated signatures for the best-known cheat clients, X-Ray/freecam mods and
/// automation tools. Name tokens are matched as whole tokens so a legitimate
/// mod such as `flywheel` or `sodium` is never flagged by a substring.
fn builtin_mod_rules() -> Vec<Rule> {
    vec![
        rule(
            "builtin-freecam",
            "Freecam",
            "movement",
            Severity::Critical,
            &["freecam", "free-cam"],
            &["freecam", "freecammod", "freecamplus"],
            &["net/xolt/freecam/", "com/freecam/"],
        ),
        rule(
            "builtin-xray",
            "X-Ray",
            "xray",
            Severity::Critical,
            &[
                "xray",
                "x-ray",
                "xraymod",
                "xray-mod",
                "advancedxray",
                "advanced-xray",
                "xrayultimate",
                "xray-ultimate",
                "xrayvision",
            ],
            &[
                "xray",
                "xraymod",
                "advancedxray",
                "xrayultimate",
                "xrayvision",
            ],
            &["pro/mikex86/xray/", "com/github/advancedxray/", "net/xray/"],
        ),
        rule(
            "builtin-wurst",
            "Wurst Client",
            "client",
            Severity::Critical,
            &["wurst"],
            &["wurst", "wurstclient"],
            &["net/wurstclient/"],
        ),
        rule(
            "builtin-meteor",
            "Meteor Client",
            "client",
            Severity::Critical,
            &["meteor", "meteor-client"],
            &["meteor-client", "meteorclient"],
            &["meteordevelopment/meteorclient/"],
        ),
        rule(
            "builtin-impact",
            "Impact Client",
            "client",
            Severity::Critical,
            &["impactclient", "impact-client"],
            &["impact", "impactclient"],
            &["com/impactdevelopment/"],
        ),
        rule(
            "builtin-bleachhack",
            "BleachHack",
            "client",
            Severity::Critical,
            &["bleachhack"],
            &["bleachhack"],
            &["bleachhack/"],
        ),
        rule(
            "builtin-aristois",
            "Aristois",
            "client",
            Severity::Critical,
            &["aristois"],
            &["aristois"],
            &["me/aristois/"],
        ),
        rule(
            "builtin-liquidbounce",
            "LiquidBounce",
            "client",
            Severity::Critical,
            &["liquidbounce", "liquid-bounce"],
            &["liquidbounce"],
            &["net/ccbluex/liquidbounce/"],
        ),
        rule(
            "builtin-sigmaclient",
            "Sigma Client",
            "client",
            Severity::Critical,
            &["sigmaclient", "sigma-client"],
            &["sigmaclient"],
            &[],
        ),
        rule(
            "builtin-futureclient",
            "Future Client",
            "client",
            Severity::Critical,
            &["futureclient", "future-client"],
            &["futureclient"],
            &[],
        ),
        rule(
            "builtin-astolfo",
            "Astolfo",
            "client",
            Severity::Critical,
            &["astolfo"],
            &["astolfo"],
            &[],
        ),
        rule(
            "builtin-novoline",
            "Novoline",
            "client",
            Severity::Critical,
            &["novoline"],
            &["novoline"],
            &[],
        ),
        rule(
            "builtin-riseclient",
            "Rise Client",
            "client",
            Severity::Critical,
            &["riseclient", "rise-client"],
            &["riseclient"],
            &[],
        ),
        rule(
            "builtin-kamiblue",
            "Kami Blue",
            "client",
            Severity::Critical,
            &["kamiblue", "kami-blue"],
            &["kamiblue"],
            &[],
        ),
        rule(
            "builtin-konas",
            "Konas",
            "client",
            Severity::Critical,
            &["konas"],
            &["konas"],
            &[],
        ),
        rule(
            "builtin-salhack",
            "SalHack",
            "client",
            Severity::Critical,
            &["salhack"],
            &["salhack"],
            &[],
        ),
        rule(
            "builtin-inertiaclient",
            "Inertia Client",
            "client",
            Severity::Critical,
            &["inertiaclient", "inertia-client"],
            &["inertiaclient"],
            &[],
        ),
        rule(
            "builtin-baritone",
            "Baritone",
            "automation",
            Severity::High,
            &["baritone"],
            &["baritone"],
            &["baritone/"],
        ),
        rule(
            "builtin-worlddownloader",
            "World Downloader",
            "integrity",
            Severity::High,
            &["worlddownloader", "world-downloader"],
            &["worlddownloader"],
            &["wdl/"],
        ),
        rule(
            "builtin-killaura",
            "Kill Aura",
            "combat",
            Severity::Critical,
            &["killaura", "kill-aura"],
            &["killaura"],
            &[],
        ),
        rule(
            "builtin-aimbot",
            "Aimbot",
            "combat",
            Severity::Critical,
            &["aimbot", "aim-bot"],
            &["aimbot"],
            &[],
        ),
        rule(
            "builtin-esp",
            "ESP / Wallhack",
            "visual",
            Severity::High,
            &["esp"],
            &["esp"],
            &[],
        ),
        rule(
            "builtin-tracers",
            "Tracers",
            "visual",
            Severity::High,
            &["tracers"],
            &["tracers"],
            &[],
        ),
        rule(
            "builtin-nuker",
            "Nuker",
            "automation",
            Severity::High,
            &["nuker"],
            &["nuker"],
            &[],
        ),
        rule(
            "builtin-autoclicker",
            "Auto Clicker",
            "automation",
            Severity::Medium,
            &["autoclicker", "auto-clicker", "auto-click"],
            &["autoclicker"],
            &[],
        ),
        rule(
            "builtin-fullbright",
            "Fullbright / Gamma",
            "visual",
            Severity::Medium,
            &["fullbright", "full-bright"],
            &["fullbright", "gamma"],
            &[],
        ),
        rule(
            "builtin-seedcracker",
            "Seed Cracker",
            "exploit",
            Severity::High,
            &["seedcracker", "seed-cracker"],
            &["seedcracker"],
            &[],
        ),
        rule(
            "builtin-cheatmenu",
            "Cheat menu",
            "client",
            Severity::Critical,
            &["cheatmenu", "cheat-menu"],
            &["cheatmenu"],
            &[],
        ),
    ]
}

fn builtin_pack_rules() -> Vec<Rule> {
    vec![
        rule(
            "builtin-xray-pack",
            "X-Ray resource pack",
            "xray",
            Severity::Critical,
            &[
                "xray",
                "x-ray",
                "xrayultimate",
                "xray-ultimate",
                "xrayvision",
                "advancedxray",
                "advanced-xray",
            ],
            &[],
            &[],
        ),
        rule(
            "builtin-fullbright-pack",
            "Fullbright / Night vision pack",
            "visual",
            Severity::Medium,
            &["fullbright", "full-bright", "nightvision", "night-vision"],
            &[],
            &[],
        ),
    ]
}

fn builtin_shader_rules() -> Vec<Rule> {
    vec![
        rule(
            "builtin-xray-shader",
            "See-through shader",
            "xray",
            Severity::High,
            &[
                "xray",
                "x-ray",
                "chams",
                "wallhack",
                "seethrough",
                "see-through",
                "esp",
            ],
            &[],
            &[],
        ),
        rule(
            "builtin-fullbright-shader",
            "Fullbright shader",
            "visual",
            Severity::Medium,
            &["fullbright", "full-bright"],
            &[],
            &[],
        ),
    ]
}

fn server_rule(
    id: &str,
    title: &str,
    severity: Severity,
    tokens: Option<&Vec<String>>,
    mod_ids: Option<&Vec<String>>,
    hashes: Option<&Vec<String>>,
) -> Rule {
    let mut rule = rule(id, title, "server", severity, &[], &[], &[]);
    if let Some(tokens) = tokens {
        rule.tokens = tokens.clone();
    }
    if let Some(ids) = mod_ids {
        rule.mod_ids = ids.iter().map(|value| normalize_token(value)).collect();
    }
    if let Some(hashes) = hashes {
        rule.hashes = hashes.clone();
    }
    rule
}

fn build_rules(remote: Option<&GuardRemoteRules>) -> (Vec<Rule>, Vec<Rule>, Vec<Rule>) {
    let mut mods = builtin_mod_rules();
    let mut packs = builtin_pack_rules();
    let mut shaders = builtin_shader_rules();
    let Some(remote) = remote else {
        return (mods, packs, shaders);
    };
    if !remote.banned_names.is_empty() {
        mods.push(server_rule(
            "server-banned-name",
            "Banned by the server",
            Severity::High,
            Some(&remote.banned_names),
            None,
            None,
        ));
        packs.push(server_rule(
            "server-banned-name",
            "Banned by the server",
            Severity::High,
            Some(&remote.banned_names),
            None,
            None,
        ));
        shaders.push(server_rule(
            "server-banned-name",
            "Banned by the server",
            Severity::High,
            Some(&remote.banned_names),
            None,
            None,
        ));
    }
    if !remote.banned_mod_ids.is_empty() {
        mods.push(server_rule(
            "server-banned-mod",
            "Banned mod id",
            Severity::High,
            None,
            Some(&remote.banned_mod_ids),
            None,
        ));
    }
    if !remote.banned_hashes.is_empty() {
        mods.push(server_rule(
            "server-banned-hash",
            "Banned file hash",
            Severity::Critical,
            None,
            None,
            Some(&remote.banned_hashes),
        ));
        packs.push(server_rule(
            "server-banned-hash",
            "Banned file hash",
            Severity::Critical,
            None,
            None,
            Some(&remote.banned_hashes),
        ));
        shaders.push(server_rule(
            "server-banned-hash",
            "Banned file hash",
            Severity::Critical,
            None,
            None,
            Some(&remote.banned_hashes),
        ));
    }
    (mods, packs, shaders)
}

fn normalize_token(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut dash = false;
    for ch in value.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn normalize_name(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let stem = lower
        .strip_suffix(".jar")
        .or_else(|| lower.strip_suffix(".zip"))
        .unwrap_or(&lower);
    normalize_token(stem)
}

fn name_has_token(normalized: &str, token: &str) -> bool {
    let token = token.trim().to_ascii_lowercase();
    if token.is_empty() {
        return false;
    }
    if token.contains('-') {
        normalized == token
            || normalized.starts_with(&format!("{token}-"))
            || normalized.ends_with(&format!("-{token}"))
            || normalized.contains(&format!("-{token}-"))
    } else {
        normalized.split('-').any(|part| part == token)
    }
}

fn inspect_jar(path: &Path) -> Option<JarFacts> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_JAR_BYTES {
        return None;
    }
    let file = File::open(path).ok()?;
    inspect_jar_reader(file, 0)
}

fn inspect_jar_reader<R: Read + Seek>(reader: R, depth: u8) -> Option<JarFacts> {
    let mut archive = zip::ZipArchive::new(reader).ok()?;
    let mut facts = JarFacts::default();
    let mut nested_bytes = 0u64;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let name = entry.name().to_ascii_lowercase();
        if name.ends_with(".class") {
            if facts.classes.len() < MAX_CLASS_ENTRIES {
                facts.classes.push(name);
            }
            continue;
        }
        if name.ends_with("neoforge.mods.toml") || name.ends_with("meta-inf/mods.toml") {
            let mut text = String::new();
            if entry
                .take(MAX_METADATA_BYTES)
                .read_to_string(&mut text)
                .is_ok()
            {
                read_toml_mods(&text, &mut facts.mod_ids);
            }
            continue;
        }
        if name.ends_with("fabric.mod.json") {
            let mut text = String::new();
            if entry
                .take(MAX_METADATA_BYTES)
                .read_to_string(&mut text)
                .is_ok()
            {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if let Some(id) = value.get("id").and_then(Value::as_str) {
                        let id = normalize_token(id);
                        if !id.is_empty() {
                            facts.mod_ids.insert(id);
                        }
                    }
                }
            }
            continue;
        }
        if depth == 0 && name.ends_with(".jar") && facts.nested < MAX_NESTED_JARS {
            let size = entry.size();
            if size == 0 || nested_bytes + size > MAX_NESTED_BYTES {
                continue;
            }
            let mut bytes = Vec::new();
            if entry.take(MAX_NESTED_BYTES).read_to_end(&mut bytes).is_ok() {
                nested_bytes += bytes.len() as u64;
                if let Some(nested) = inspect_jar_reader(Cursor::new(bytes), depth + 1) {
                    facts.mod_ids.extend(nested.mod_ids);
                    facts
                        .classes
                        .extend(nested.classes.into_iter().take(MAX_CLASS_ENTRIES));
                    facts.nested += 1 + nested.nested;
                }
            }
        }
    }
    Some(facts)
}

fn read_toml_mods(text: &str, ids: &mut BTreeSet<String>) {
    let Ok(value) = text.parse::<toml::Value>() else {
        return;
    };
    let Some(mods) = value.get("mods").and_then(|mods| mods.as_array()) else {
        return;
    };
    for module in mods {
        if let Some(id) = module.get("modId").and_then(|value| value.as_str()) {
            let id = normalize_token(id);
            if !id.is_empty() {
                ids.insert(id);
            }
        }
    }
}

fn match_rule(
    rule: &Rule,
    haystack: &str,
    facts: Option<&JarFacts>,
    sha: Option<&str>,
) -> Option<String> {
    for token in &rule.tokens {
        if name_has_token(haystack, token) {
            return Some(format!("name:{token}"));
        }
    }
    if let Some(facts) = facts {
        for id in &rule.mod_ids {
            if facts.mod_ids.contains(id) {
                return Some(format!("modId:{id}"));
            }
        }
        for prefix in &rule.class_prefixes {
            if let Some(class) = facts.classes.iter().find(|class| class.starts_with(prefix)) {
                return Some(format!("class:{class}"));
            }
        }
    }
    if let Some(sha) = sha {
        if rule.hashes.iter().any(|banned| banned == sha) {
            return Some(format!("sha256:{sha}"));
        }
    }
    None
}

fn transparent_fraction(bytes: &[u8]) -> Option<f32> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width as u64 * info.height as u64 > MAX_TEXTURE_PIXELS {
        return None;
    }
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buffer).ok()?;
    let pixels = frame.width as usize * frame.height as usize;
    if pixels == 0 {
        return None;
    }
    let data = &buffer[..frame.buffer_size()];
    let mut transparent = 0usize;
    for index in 0..pixels {
        let alpha = match frame.color_type {
            png::ColorType::GrayscaleAlpha => data.get(index * 2 + 1).copied().unwrap_or(255),
            png::ColorType::Rgba => data.get(index * 4 + 3).copied().unwrap_or(255),
            _ => 255,
        };
        if alpha < 16 {
            transparent += 1;
        }
    }
    Some(transparent as f32 / pixels as f32)
}

fn pack_description(path: &Path) -> String {
    fn from_json(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            Value::Object(map) => map.values().map(from_json).collect::<Vec<_>>().join(" "),
            _ => String::new(),
        }
    }
    if path.is_dir() {
        return fs::read(path.join("pack.mcmeta"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|value| {
                value
                    .get("pack")
                    .and_then(|pack| pack.get("description"))
                    .map(from_json)
            })
            .unwrap_or_default();
    }
    let Ok(file) = File::open(path) else {
        return String::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return String::new();
    };
    let Ok(entry) = archive.by_name("pack.mcmeta") else {
        return String::new();
    };
    let mut text = String::new();
    if entry.take(64 * 1024).read_to_string(&mut text).is_err() {
        return String::new();
    }
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| {
            value
                .get("pack")
                .and_then(|pack| pack.get("description"))
                .map(from_json)
        })
        .unwrap_or_default()
}

/// Returns the base textures this pack renders mostly transparent. An X-Ray
/// pack has to make stone-like blocks see-through to work.
fn pack_texture_evidence(path: &Path) -> Vec<String> {
    let mut found: BTreeSet<String> = BTreeSet::new();
    if path.is_dir() {
        let base = path
            .join("assets")
            .join("minecraft")
            .join("textures")
            .join("block");
        for texture in BASE_TEXTURES {
            let Ok(bytes) = fs::read(base.join(texture)) else {
                continue;
            };
            if bytes.len() as u64 > MAX_TEXTURE_BYTES {
                continue;
            }
            if transparent_fraction(&bytes)
                .map(|ratio| ratio >= 0.5)
                .unwrap_or(false)
            {
                found.insert(texture.to_string());
            }
        }
        return found.into_iter().collect();
    }
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let name = entry.name().to_ascii_lowercase();
        let Some(file_name) = name.rsplit('/').next() else {
            continue;
        };
        if !name.starts_with("assets/minecraft/textures/block/")
            || !BASE_TEXTURES.contains(&file_name)
        {
            continue;
        }
        if entry.size() > MAX_TEXTURE_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        if entry
            .take(MAX_TEXTURE_BYTES)
            .read_to_end(&mut bytes)
            .is_ok()
            && transparent_fraction(&bytes)
                .map(|ratio| ratio >= 0.5)
                .unwrap_or(false)
        {
            found.insert(file_name.to_string());
        }
    }
    found.into_iter().collect()
}

struct GuardScan {
    policy: GuardPolicy,
    mod_rules: Vec<Rule>,
    pack_rules: Vec<Rule>,
    shader_rules: Vec<Rule>,
    trusted_ids: BTreeSet<String>,
    trusted_hashes: BTreeSet<String>,
    ledger: Ledger,
    findings: Vec<Finding>,
    mods_scanned: u32,
    disabled_scanned: u32,
    packs_scanned: u32,
    shaders_scanned: u32,
    trusted: u32,
    unverified: u32,
    notes: Vec<String>,
}

impl GuardScan {
    fn is_trusted(&self, sha: Option<&str>, mod_ids: &BTreeSet<String>) -> bool {
        sha.map(|hash| self.trusted_hashes.contains(hash))
            .unwrap_or(false)
            || mod_ids.iter().any(|id| self.trusted_ids.contains(id))
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        code: &str,
        severity: Severity,
        category: &str,
        location: &str,
        target: &str,
        title: &str,
        detail: &str,
        matched: Option<String>,
        path: Option<&Path>,
        sha: Option<&str>,
        rule_id: Option<&str>,
        quarantinable: bool,
    ) {
        if self.findings.iter().any(|finding| {
            finding.rule_id.as_deref() == rule_id
                && finding.target == target
                && finding.code == code
        }) {
            return;
        }
        self.findings.push(Finding {
            code: code.to_string(),
            severity,
            category: category.to_string(),
            location: location.to_string(),
            target: target.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
            matched,
            path: path.map(|value| value.to_string_lossy().to_string()),
            sha256: sha.map(str::to_string),
            rule_id: rule_id.map(str::to_string),
            quarantinable,
        });
    }

    fn scan_mods(&mut self, paths: &GamePaths) {
        for (directory, location, enabled) in [
            (&paths.mods, "mods", true),
            (&paths.mods_disabled, "mods-disabled", false),
        ] {
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && path
                            .extension()
                            .map(|extension| extension.eq_ignore_ascii_case("jar"))
                            .unwrap_or(false)
                })
                .collect();
            files.sort();
            for path in files {
                if enabled {
                    self.mods_scanned += 1;
                } else {
                    self.disabled_scanned += 1;
                }
                self.scan_mod(&path, location);
            }
        }
    }

    fn scan_mod(&mut self, path: &Path, location: &str) {
        let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
            return;
        };
        if name.to_ascii_lowercase().starts_with("automodpack-") {
            self.notes
                .push("AutoModpack is synchronised and verified separately".to_string());
            return;
        }
        let normalized = normalize_name(name);
        let sha = sha256_file(path).ok();
        let facts = inspect_jar(path).unwrap_or_default();
        if self.is_trusted(sha.as_deref(), &facts.mod_ids) {
            self.trusted += 1;
            return;
        }

        match self.ledger.entries.get(name) {
            Some(entry)
                if sha
                    .as_deref()
                    .map(|hash| !hash.eq_ignore_ascii_case(&entry.sha256))
                    .unwrap_or(false) =>
            {
                self.push(
                    "mod_modified",
                    Severity::High,
                    "integrity",
                    location,
                    name,
                    "Modifié depuis l'installation",
                    "Ce fichier ne correspond plus à l'empreinte enregistrée par le launcher.",
                    Some("ledger-sha256".to_string()),
                    Some(path),
                    sha.as_deref(),
                    Some("ledger-modified"),
                    true,
                );
            }
            None => {
                self.unverified += 1;
                if self.policy.strict {
                    self.push(
                        "unverified_mod",
                        Severity::Medium,
                        "integrity",
                        location,
                        name,
                        "Mod non vérifié",
                        "Ce mod n'a pas été installé par le launcher et n'est pas dans la liste approuvée.",
                        None,
                        Some(path),
                        sha.as_deref(),
                        Some("strict-unverified"),
                        false,
                    );
                }
            }
            _ => {}
        }

        let matches: Vec<(Rule, String)> = self
            .mod_rules
            .iter()
            .filter_map(|rule| {
                match_rule(rule, &normalized, Some(&facts), sha.as_deref())
                    .map(|found| (rule.clone(), found))
            })
            .collect();
        for (rule, matched) in matches {
            self.push(
                "matched_rule",
                rule.severity,
                &rule.category,
                location,
                name,
                &rule.title,
                "Signature connue détectée dans ce fichier.",
                Some(matched),
                Some(path),
                sha.as_deref(),
                Some(&rule.id),
                true,
            );
        }
    }

    fn scan_packs(&mut self, directory: &Path, shader: bool) {
        let rules = if shader {
            self.shader_rules.clone()
        } else {
            self.pack_rules.clone()
        };
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .map(|name| !name.starts_with('.'))
                    .unwrap_or(false)
            })
            .collect();
        files.sort();
        for path in files {
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                continue;
            };
            if path.is_file() {
                let lower = name.to_ascii_lowercase();
                if !lower.ends_with(".zip") {
                    continue;
                }
            } else if !path.is_dir() {
                continue;
            }
            let sha = sha256_file(&path).ok();
            if sha
                .as_deref()
                .map(|hash| self.trusted_hashes.contains(hash))
                .unwrap_or(false)
            {
                self.trusted += 1;
                continue;
            }
            if shader {
                self.shaders_scanned += 1;
            } else {
                self.packs_scanned += 1;
            }
            let location = if shader {
                "shaderpacks"
            } else {
                "resourcepacks"
            };
            let haystack = format!(
                "{} {}",
                normalize_name(name),
                normalize_name(&pack_description(&path))
            );
            let matches: Vec<(Rule, String)> = rules
                .iter()
                .filter_map(|rule| {
                    match_rule(rule, &haystack, None, sha.as_deref())
                        .map(|found| (rule.clone(), found))
                })
                .collect();
            for (rule, matched) in matches {
                self.push(
                    "matched_rule",
                    rule.severity,
                    &rule.category,
                    location,
                    name,
                    &rule.title,
                    "Ce pack correspond à une signature connue.",
                    Some(matched),
                    Some(&path),
                    sha.as_deref(),
                    Some(&rule.id),
                    true,
                );
            }
            if !shader {
                let evidence = pack_texture_evidence(&path);
                if evidence.len() >= 2 {
                    self.push(
                        "xray_textures",
                        Severity::Critical,
                        "xray",
                        location,
                        name,
                        "Textures de base transparentes (X-Ray)",
                        &format!(
                            "Ces textures rendent les blocs opaques transparents : {}.",
                            evidence.join(", ")
                        ),
                        Some(evidence.join(",")),
                        Some(&path),
                        sha.as_deref(),
                        Some("builtin-xray-textures"),
                        true,
                    );
                }
            }
        }
    }

    fn scan_arguments(&mut self, jvm_args: &str, game_args: &str) {
        for (label, args) in [("JVM", jvm_args), ("jeu", game_args)] {
            for raw in args.split_whitespace() {
                let lower = raw.to_ascii_lowercase();
                let unsafe_argument = lower.starts_with("-javaagent:")
                    || lower.starts_with("-agentlib:")
                    || lower.starts_with("-agentpath:")
                    || lower.starts_with("-xbootclasspath")
                    || lower.starts_with("-dfml.coremods.load");
                if !unsafe_argument {
                    continue;
                }
                self.push(
                    "unsafe_jvm_argument",
                    Severity::High,
                    "integrity",
                    "settings",
                    raw.chars().take(120).collect::<String>().as_str(),
                    "Argument de lancement non sûr",
                    &format!(
                        "Un argument {label} peut charger du code arbitraire hors du dossier mods."
                    ),
                    Some(lower),
                    None,
                    None,
                    Some("builtin-unsafe-argument"),
                    false,
                );
            }
        }
    }

    fn finish(self, started: Instant) -> GuardReport {
        let score = self
            .findings
            .iter()
            .map(|finding| finding.severity.weight())
            .sum::<u32>()
            .min(999);
        let violating = self
            .findings
            .iter()
            .any(|finding| finding.severity >= self.policy.block_severity);
        let status = if self.findings.is_empty() {
            "clean"
        } else if violating {
            "violations"
        } else {
            "warnings"
        };
        GuardReport {
            schema_version: GUARD_SCHEMA_VERSION,
            scanned_at_ms: now_ms(),
            duration_ms: started.elapsed().as_millis() as u64,
            rules_version: self.policy.rules_version.clone(),
            status: status.to_string(),
            blocking: violating && self.policy.blocks(self.policy.block_severity),
            score,
            enforcement: self.policy.enforcement.as_str().to_string(),
            block_severity: self.policy.block_severity,
            strict: self.policy.strict,
            findings: self.findings,
            mods_scanned: self.mods_scanned,
            disabled_scanned: self.disabled_scanned,
            packs_scanned: self.packs_scanned,
            shaders_scanned: self.shaders_scanned,
            trusted: self.trusted,
            unverified: self.unverified,
            notes: self.notes,
        }
    }
}

/// Scan the dedicated instance and return a complete report.
pub fn scan(
    paths: &GamePaths,
    remote: Option<&GuardRemoteRules>,
    jvm_args: &str,
    game_args: &str,
) -> GuardReport {
    let started = Instant::now();
    let policy = GuardPolicy::from_remote(remote);
    let (mod_rules, pack_rules, shader_rules) = build_rules(remote);
    let trusted_ids = remote
        .map(|rules| rules.trusted_mod_ids.iter().cloned().collect())
        .unwrap_or_default();
    let trusted_hashes = remote
        .map(|rules| rules.trusted_hashes.iter().cloned().collect())
        .unwrap_or_default();
    let mut scanner = GuardScan {
        policy,
        mod_rules,
        pack_rules,
        shader_rules,
        trusted_ids,
        trusted_hashes,
        ledger: Ledger::load(&paths.managed),
        findings: Vec::new(),
        mods_scanned: 0,
        disabled_scanned: 0,
        packs_scanned: 0,
        shaders_scanned: 0,
        trusted: 0,
        unverified: 0,
        notes: Vec::new(),
    };
    scanner.scan_mods(paths);
    if scanner.policy.scan_resourcepacks {
        scanner.scan_packs(&paths.resourcepacks, false);
    }
    if scanner.policy.scan_shaders {
        scanner.scan_packs(&paths.shaderpacks, true);
    }
    scanner.scan_arguments(jvm_args, game_args);
    scanner.finish(started)
}

pub fn write_report(paths: &GamePaths, report: &GuardReport) -> AppResult<()> {
    let directory = paths.managed.join(REPORT_DIR);
    fs::create_dir_all(&directory)?;
    write_json_atomic(&directory.join("last-report.json"), report)?;
    let mut history = read_history(paths);
    history.insert(
        0,
        GuardHistoryEntry {
            scanned_at_ms: report.scanned_at_ms,
            status: report.status.clone(),
            blocking: report.blocking,
            score: report.score,
            findings: report.findings.len() as u32,
            rules_version: report.rules_version.clone(),
            duration_ms: report.duration_ms,
        },
    );
    history.truncate(HISTORY_LIMIT);
    write_json_atomic(&directory.join("history.json"), &history)?;
    Ok(())
}

pub fn read_history(paths: &GamePaths) -> Vec<GuardHistoryEntry> {
    read_json::<Vec<GuardHistoryEntry>>(&paths.managed.join(REPORT_DIR).join("history.json"))
        .unwrap_or_default()
}

/// Records a catalogue install so later scans can detect a swapped file.
pub fn record_install(
    managed_dir: &Path,
    file_name: &str,
    sha256: &str,
    project_id: &str,
) -> AppResult<()> {
    let mut ledger = Ledger::load(managed_dir);
    ledger.schema_version = GUARD_SCHEMA_VERSION;
    ledger.entries.insert(
        file_name.to_string(),
        LedgerEntry {
            sha256: sha256.to_string(),
            source: "modrinth".to_string(),
            project_id: Some(project_id.to_string()),
            installed_at_ms: now_ms(),
        },
    );
    fs::create_dir_all(managed_dir)?;
    write_json_atomic(&managed_dir.join(LEDGER_FILE), &ledger)
}

/// Moves every quarantinable finding out of the instance. The game must not be
/// running; callers scan again afterwards.
pub fn quarantine_findings(paths: &GamePaths, report: &GuardReport) -> Vec<QuarantineEntry> {
    let root = fs::canonicalize(&paths.root).unwrap_or_else(|_| paths.root.clone());
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    for finding in &report.findings {
        if !finding.quarantinable {
            continue;
        }
        let Some(path) = finding.path.as_ref() else {
            continue;
        };
        let path = PathBuf::from(path);
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(canonical) = fs::canonicalize(&path) else {
            continue;
        };
        if !canonical.starts_with(&root) || !canonical.is_file() {
            continue;
        }
        let Some(file_name) = canonical.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let id = format!("{}-{}", now_ms(), entries.len());
        let directory = paths.managed.join(QUARANTINE_DIR).join(&id);
        if fs::create_dir_all(&directory).is_err() {
            continue;
        }
        let destination = directory.join(file_name);
        if fs::rename(&canonical, &destination).is_err() {
            let _ = fs::remove_dir_all(&directory);
            continue;
        }
        let entry = QuarantineEntry {
            id,
            file_name: file_name.to_string(),
            original: path.to_string_lossy().to_string(),
            reason: finding.title.clone(),
            sha256: finding.sha256.clone(),
            quarantined_at_ms: now_ms(),
        };
        if write_json_atomic(&directory.join("manifest.json"), &entry).is_ok() {
            entries.push(entry);
        }
    }
    entries
}

pub fn list_quarantine(paths: &GamePaths) -> Vec<QuarantineEntry> {
    let directory = paths.managed.join(QUARANTINE_DIR);
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut items: Vec<QuarantineEntry> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| read_json::<QuarantineEntry>(&entry.path().join("manifest.json")).ok())
        .collect();
    items.sort_by(|a, b| b.quarantined_at_ms.cmp(&a.quarantined_at_ms));
    items
}

fn safe_quarantine_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

pub fn restore_quarantine(paths: &GamePaths, id: &str) -> AppResult<()> {
    if !safe_quarantine_id(id) {
        return Err(AppError::new("quarantine_invalid"));
    }
    let directory = paths.managed.join(QUARANTINE_DIR).join(id);
    let manifest = read_json::<QuarantineEntry>(&directory.join("manifest.json"))
        .map_err(|_| AppError::new("quarantine_missing"))?;
    let file_name = crate::util::sanitize_file_name(&manifest.file_name)?;
    let source = directory.join(&file_name);
    if !source.is_file() {
        return Err(AppError::new("quarantine_missing"));
    }
    let destination = PathBuf::from(&manifest.original);
    let root = fs::canonicalize(&paths.root).unwrap_or_else(|_| paths.root.clone());
    let parent = destination
        .parent()
        .ok_or_else(|| AppError::new("quarantine_invalid"))?;
    fs::create_dir_all(parent)?;
    // Compare canonical paths on both sides: on Windows `canonicalize` adds
    // the `\\?\` prefix, which a plain instance path never has.
    let parent = fs::canonicalize(parent).map_err(|_| AppError::new("quarantine_invalid"))?;
    if !parent.starts_with(&root) {
        return Err(AppError::new("quarantine_invalid"));
    }
    let destination = parent.join(&file_name);
    if destination.exists() {
        return Err(AppError::new("quarantine_conflict"));
    }
    fs::rename(&source, &destination)?;
    let _ = fs::remove_dir_all(&directory);
    Ok(())
}

/// Cheap fingerprint of the mods directories, used by the in-game watcher.
pub fn mods_signature(paths: &GamePaths) -> String {
    let mut parts = Vec::new();
    for directory in [&paths.mods, &paths.mods_disabled] {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            parts.push(format!(
                "{}:{}:{}",
                entry.file_name().to_string_lossy(),
                metadata.len(),
                crate::util::file_modified_ms(&entry.path())
            ));
        }
    }
    parts.sort();
    parts.join("|")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RuntimeConfig;
    use std::io::Write;

    fn instance() -> (tempfile::TempDir, GamePaths) {
        let directory = tempfile::tempdir().unwrap();
        let paths = GamePaths::new(
            &directory.path().join("instance"),
            &RuntimeConfig::default(),
        );
        for path in [
            &paths.mods,
            &paths.mods_disabled,
            &paths.resourcepacks,
            &paths.shaderpacks,
            &paths.managed,
        ] {
            fs::create_dir_all(path).unwrap();
        }
        (directory, paths)
    }

    fn write_jar(
        path: &Path,
        mod_id: Option<&str>,
        classes: &[&str],
        nested: Option<(&str, &[&str])>,
    ) {
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        if let Some(mod_id) = mod_id {
            zip.start_file("META-INF/neoforge.mods.toml", options)
                .unwrap();
            zip.write_all(
                format!("modLoader=\"javafml\"\n[[mods]]\nmodId=\"{mod_id}\"\n").as_bytes(),
            )
            .unwrap();
        }
        for class in classes {
            zip.start_file(self::class_path(class), options).unwrap();
            zip.write_all(b"x").unwrap();
        }
        if let Some((nested_name, nested_classes)) = nested {
            let mut inner_file = Vec::new();
            {
                let mut inner = zip::ZipWriter::new(Cursor::new(&mut inner_file));
                for class in nested_classes {
                    inner.start_file(self::class_path(class), options).unwrap();
                    inner.write_all(b"x").unwrap();
                }
                inner.finish().unwrap();
            }
            zip.start_file(format!("META-INF/jarjar/{nested_name}"), options)
                .unwrap();
            zip.write_all(&inner_file).unwrap();
        }
        zip.finish().unwrap();
    }

    fn class_path(class: &str) -> String {
        if class.ends_with(".class") {
            class.to_string()
        } else {
            format!("{class}.class")
        }
    }

    fn write_png(path: &Path, alpha: u8) {
        let file = File::create(path).unwrap();
        let mut encoder = png::Encoder::new(file, 16, 16);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let mut data = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..16 * 16 {
            data.extend_from_slice(&[0, 0, 0, alpha]);
        }
        writer.write_image_data(&data).unwrap();
    }

    fn write_pack(path: &Path, textures: &[(&str, u8)], description: &str) {
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("pack.mcmeta", options).unwrap();
        zip.write_all(
            serde_json::json!({
                "pack": { "pack_format": 34, "description": description }
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        for (name, alpha) in textures {
            let mut buffer = Vec::new();
            {
                let mut encoder = png::Encoder::new(Cursor::new(&mut buffer), 16, 16);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().unwrap();
                let mut data = Vec::with_capacity(16 * 16 * 4);
                for _ in 0..16 * 16 {
                    data.extend_from_slice(&[0, 0, 0, *alpha]);
                }
                writer.write_image_data(&data).unwrap();
            }
            zip.start_file(format!("assets/minecraft/textures/block/{name}"), options)
                .unwrap();
            zip.write_all(&buffer).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn clean_mods_are_not_flagged() {
        let (_directory, paths) = instance();
        write_jar(
            &paths.mods.join("sodium-0.6.0+mc1.21.1.jar"),
            Some("sodium"),
            &["net/caffeinemc/sodium/Sodium.class"],
            None,
        );
        write_jar(
            &paths.mods.join("flywheel-1.0.0.jar"),
            Some("flywheel"),
            &["dev/engine_room/flywheel/Flywheel.class"],
            None,
        );
        let report = scan(&paths, None, "", "");
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert_eq!(report.status, "clean");
        assert_eq!(report.mods_scanned, 2);
        assert_eq!(report.unverified, 2);
        assert!(!report.blocking);
    }

    #[test]
    fn flags_known_cheat_by_name_and_mod_id() {
        let (_directory, paths) = instance();
        write_jar(
            &paths.mods.join("Freecam-1.2.0.jar"),
            Some("freecam"),
            &["net/xolt/freecam/Freecam.class"],
            None,
        );
        let report = scan(&paths, None, "", "");
        assert!(report.blocking);
        assert_eq!(report.status, "violations");
        assert!(report
            .findings
            .iter()
            .any(
                |finding| finding.rule_id.as_deref() == Some("builtin-freecam")
                    && finding.severity == Severity::Critical
            ));
    }

    #[test]
    fn flags_a_renamed_jar_by_class_and_nested_content() {
        let (_directory, paths) = instance();
        write_jar(
            &paths.mods.join("utility-1.0.jar"),
            Some("utility"),
            &["com/example/utility/Main.class"],
            Some((
                "cheat.jar",
                &["meteordevelopment/meteorclient/MeteorClient"],
            )),
        );
        let report = scan(&paths, None, "", "");
        assert!(
            report
                .findings
                .iter()
                .any(|finding| finding.rule_id.as_deref() == Some("builtin-meteor")),
            "{:?}",
            report.findings
        );
    }

    #[test]
    fn flags_a_renamed_jar_by_mod_id() {
        let (_directory, paths) = instance();
        write_jar(&paths.mods.join("helper-2.0.jar"), Some("xray"), &[], None);
        let report = scan(&paths, None, "", "");
        assert!(report
            .findings
            .iter()
            .any(|finding| finding.rule_id.as_deref() == Some("builtin-xray")));
    }

    #[test]
    fn trusted_hash_suppresses_findings() {
        let (_directory, paths) = instance();
        let jar = paths.mods.join("freecam-1.0.jar");
        write_jar(&jar, Some("freecam"), &[], None);
        let hash = sha256_file(&jar).unwrap();
        let rules = GuardRemoteRules {
            trusted_hashes: vec![hash],
            ..Default::default()
        };
        let report = scan(&paths, Some(&rules), "", "");
        assert!(report.findings.is_empty());
        assert_eq!(report.trusted, 1);
    }

    #[test]
    fn detects_a_swapped_mod_through_the_ledger() {
        let (_directory, paths) = instance();
        let jar = paths.mods.join("sodium-0.6.0.jar");
        write_jar(&jar, Some("sodium"), &[], None);
        let first = sha256_file(&jar).unwrap();
        record_install(&paths.managed, "sodium-0.6.0.jar", &first, "AANobbMI").unwrap();
        assert!(scan(&paths, None, "", "").findings.is_empty());

        write_jar(&jar, Some("sodium"), &["net/evil/Injected"], None);
        let report = scan(&paths, None, "", "");
        assert!(report
            .findings
            .iter()
            .any(|finding| finding.code == "mod_modified" && finding.severity == Severity::High));
        assert!(report.blocking);
    }

    #[test]
    fn strict_mode_flags_unverified_mods() {
        let (_directory, paths) = instance();
        write_jar(
            &paths.mods.join("unknown-1.0.jar"),
            Some("unknown"),
            &[],
            None,
        );
        let loose = scan(&paths, None, "", "");
        assert!(loose.findings.is_empty());
        assert_eq!(loose.unverified, 1);

        let rules = GuardRemoteRules {
            strict: Some(true),
            ..Default::default()
        };
        let strict = scan(&paths, Some(&rules), "", "");
        assert!(strict
            .findings
            .iter()
            .any(|finding| finding.code == "unverified_mod"));
        assert!(
            !strict.blocking,
            "a medium finding is below the default high threshold"
        );
    }

    #[test]
    fn server_rules_add_bans_and_can_use_monitor_mode() {
        let (_directory, paths) = instance();
        write_jar(
            &paths.mods.join("freecam-1.0.jar"),
            Some("freecam"),
            &[],
            None,
        );
        let rules = GuardRemoteRules {
            enforcement: Some("monitor".to_string()),
            banned_names: vec!["customcheat".to_string()],
            ..Default::default()
        };
        let report = scan(&paths, Some(&rules), "", "");
        assert!(!report.blocking, "monitor mode never blocks");
        assert_eq!(report.enforcement, "monitor");
        assert!(report.status == "violations");
    }

    #[test]
    fn detects_xray_resource_packs_by_texture_transparency() {
        let (_directory, paths) = instance();
        write_pack(
            &paths.resourcepacks.join("clean-pack.zip"),
            &[("stone.png", 255), ("deepslate.png", 255)],
            "A normal pack",
        );
        write_pack(
            &paths.resourcepacks.join("something.zip"),
            &[("stone.png", 0), ("deepslate.png", 0)],
            "Nothing to see here",
        );
        let report = scan(&paths, None, "", "");
        assert!(
            report
                .findings
                .iter()
                .any(|finding| finding.code == "xray_textures"),
            "{:?}",
            report.findings
        );
        let flagged: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|finding| finding.code == "xray_textures")
            .collect();
        assert_eq!(flagged.len(), 1);
        assert_eq!(flagged[0].target, "something.zip");
    }

    #[test]
    fn flags_unsafe_launch_arguments() {
        let (_directory, paths) = instance();
        let report = scan(&paths, None, "-Xmx4G -javaagent:/tmp/cheat.jar", "");
        assert!(report
            .findings
            .iter()
            .any(|finding| finding.code == "unsafe_jvm_argument"));
    }

    #[test]
    fn quarantines_and_restores_flagged_files() {
        let (_directory, paths) = instance();
        let jar = paths.mods.join("freecam-1.0.jar");
        write_jar(&jar, Some("freecam"), &[], None);
        let report = scan(&paths, None, "", "");
        assert!(report.blocking);

        let moved = quarantine_findings(&paths, &report);
        assert_eq!(moved.len(), 1);
        assert!(!jar.exists());
        assert_eq!(list_quarantine(&paths).len(), 1);
        let rescan = scan(&paths, None, "", "");
        assert!(rescan.findings.is_empty());

        restore_quarantine(&paths, &moved[0].id).unwrap();
        assert!(jar.exists());
        assert!(list_quarantine(&paths).is_empty());
    }

    #[test]
    fn reports_and_history_persist() {
        let (_directory, paths) = instance();
        let report = scan(&paths, None, "", "");
        write_report(&paths, &report).unwrap();
        write_report(&paths, &report).unwrap();
        let history = read_history(&paths);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].status, "clean");
        assert!(paths.managed.join("guard/last-report.json").is_file());
    }

    #[test]
    fn mods_signature_changes_when_a_file_is_added() {
        let (_directory, paths) = instance();
        let before = mods_signature(&paths);
        write_jar(
            &paths.mods.join("freecam-1.0.jar"),
            Some("freecam"),
            &[],
            None,
        );
        assert_ne!(before, mods_signature(&paths));
    }
}
