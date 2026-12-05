# Sky & Beyond Launcher — Owner Guide

This guide is for the Sky & Beyond project owner. It explains what must be configured, how to publish the launcher, and how to operate it safely.

## 1. What you own

There are three separate pieces:

1. **Launcher repository** (this project): source code, Windows installer, macOS disk image, automatic updater helper.
2. **GitHub Pages repository**: JSON files in `repository/` that players fetch at startup.
3. **Server-side Playit/hosting service** (outside this project): publishes only the current public Playit endpoint.

The launcher never needs the origin server's public IP. Never publish it, paste it into JSON, or place it on the server machine's public web pages.

## 2. Configure the launcher internals

Edit `src-tauri/resources/launcher-config.json` before building:

| Field | Meaning |
| --- | --- |
| `remoteBaseUrl` | Root HTTPS URL of the published GitHub Pages site. Must end in `/`. |
| `minecraft.version` | Pinned Minecraft version (`1.21.1`). Change only with a tested release. |
| `minecraft.manifestUrl` | Official Mojang version manifest. |
| `neoforge.version` | Pinned NeoForge version (`21.1.248`). |
| `neoforge.mavenBase` | Official NeoForge Maven base. |
| `javaMajor` | Required major Java version (`21`). |
| `adoptiumApiBase` | Official Adoptium API base. |
| `automodpack.version/sha256/fileName` | Bundled custom AutoModpack JAR (`src-tauri/resources/`). The SHA-256 identifies the build and replaces older copies. |
| `update.channel` | `stable` or `beta`. Stable reads `launcher/update-manifest.json`. |
| `update.publicKey` | Optional raw 32-byte Ed25519 public key in base64. Empty means SHA-256-only updates. |
| `anticheat` | Server-published guard policy (see below). Optional; the built-in rules and `block` policy apply when absent. |
| `serverEntryName` | Name of the multiplayer entry (`Sky & Beyond`). |
| `backupFolderName` | Backup folder inside the instance (`snb-backups`). |

The launcher embeds this file at build time. Rebuild and release after changing it.

### In-launcher catalogue (Modrinth)

The Discover panel searches and installs mods, shaders and resource packs without leaving the launcher. Modrinth needs no configuration or API key. Downloads are limited to `*.modrinth.com`, and every file is verified (announced size plus SHA-1 when published) before it is written to `mods/`, `shaderpacks/` or `resourcepacks/`. The launcher never installs into `.minecraft`.

AutoModpack stays authoritative: a mod installed from the catalogue can be removed by AutoModpack on the next synchronisation if the server's pack does not contain it. The panel warns players about this.

Mods are listed across **every NeoForge version** of a project, not only builds published for Minecraft 1.21.1. Each row shows the versions it declares and the version picker highlights the recommended build (newest compatible release). Installing a build that does not declare this Minecraft version requires the player to confirm a warning: the launcher refuses the install otherwise. Shaders and resource packs keep a game-version filter.

### Publishing the map's Distant Horizons data

Distant Horizons stores pre-generated LODs on the server in its world folder (`world/data/DistantHorizons.sqlite`, `world/DIM-1/data/…`, `world/DIM1/data/…`; copy any `-wal`/`-shm` files with them). To let every player see the full map immediately:

1. Stop the server (or copy a consistent snapshot), then zip **the contents** of one dimension layout so the archive root contains `overworld/DistantHorizons.sqlite` (and `DIM-1/…`, `DIM1/…` as needed). Use the same layout the client's `Distant_Horizons_server_data/<server>/` folder uses.
2. Upload the zip to `repository/server/distant-horizons.zip` and publish a one-line `repository/server/distant-horizons.zip.sha256` containing the SHA-256 hex digest (optionally followed by the file name).
3. Leave `distantHorizons` in `repository/config/server.json` as shipped, or set `sha256`/`size` explicitly there. `folder` must match the multiplayer entry name (`Sky & Beyond`). Bump `version` whenever the archive changes if you set an explicit digest.

The launcher downloads and verifies the archive at startup and during installation, then copies it into `Distant_Horizons_server_data/`. Nothing is downloaded while Minecraft is running, and a missing/invalid archive only logs a warning.

### Shield (client integrity guard)

The Shield scans the dedicated instance before every launch and every 8 seconds while the game runs. It combines several layers:

- curated signatures for known cheat clients and mods (Freecam, X-Ray, Wurst, Meteor, Impact, LiquidBounce, Baritone, Kill Aura, Aimbot, ESP, Tracers, Nuker, Auto Clicker, Seed Cracker…), matched by file-name token, NeoForge/Fabric mod id and class package;
- JAR inspection, including nested `jar-in-jar` archives;
- SHA-256 bans and a trusted allowlist published in `config/launcher.json`;
- an install ledger (`.snb/mod-ledger.json`): a mod installed from Modrinth is pinned by hash, so a swapped file is reported as tampered;
- resource-pack texture analysis: two or more base block textures rendered mostly transparent (stone, deepslate, dirt…) identify an X-Ray pack even when it is renamed;
- launch-argument checks: `-javaagent`, `-agentlib`, `-agentpath`, boot classpath and coremod loading are reported.

Publish the policy in `repository/config/launcher.json`:

```json
"anticheat": {
  "rulesVersion": "2026.11",
  "enforcement": "block",
  "blockSeverity": "high",
  "strict": false,
  "scanResourcepacks": true,
  "scanShaders": true,
  "bannedModIds": ["example-cheat"],
  "bannedNames": ["examplecheat"],
  "bannedHashes": ["<64 hex characters>"],
  "trustedModIds": ["known-good-mod"],
  "trustedHashes": ["<64 hex characters>"]
}
```

- `enforcement`: `monitor` records findings only, `block` prevents the launch, `quarantine` moves the flagged files to `<instance>/.snb/quarantine/` and relaunches the scan (the launch proceeds only if the instance is then clean).
- `blockSeverity`: lowest severity that blocks (`low`, `medium`, `high`, `critical`; default `high`).
- `strict`: also reports mods the launcher did not install (medium, never blocks by default).
- `bannedNames` are matched as whole file-name tokens, so `freecam` matches `Freecam-1.2.0.jar` but not `flywheel`.
- `trustedModIds` / `trustedHashes` suppress false positives; add the id or file hash of a legitimate mod instead of lowering the policy.

Players can see the report, export it and restore a quarantined file from the Shield panel. Nothing is uploaded and no file outside the instance is read.

**Limits:** a client-side check is advisory. A player who patches the launcher or runs a custom client can bypass it. Use the Shield to keep an honest modpack clean and to give staff evidence; keep a server-side anti-cheat as the authority. The Shield never scans other processes, screens or network traffic.

## 3. Publish the GitHub Pages repository

Copy `repository/` to the public Pages repository. Replace all placeholders:

- `config/server.json` — Playit **hostname** and port only, never an IP.
- `config/launcher.json` — announcements, links, custom buttons, maintenance.
- `config/appearance.json` — logo/background/banner URLs and colours.
- `config/news.json` — news items.
- `launcher/update-manifest.json` — release manifest (see below).
- `assets/` — images referenced by HTTPS.

Every file has `schemaVersion: 1`. Validate JSON before pushing. This repository includes `.github/workflows/pages.yml`, which publishes `repository/` to `https://skyfoxmcdev.github.io/snb/`. In GitHub, open **Settings → Pages → Build and deployment** and set **Source** to **GitHub Actions** once. The default `GITHUB_TOKEN` cannot enable Pages by itself.

If Pages is unavailable, the launcher uses the last valid cached configuration and the last known valid endpoint. It warns but does not crash. The **Play** button remains available when the endpoint is cached, as required. If no endpoint has ever been cached, the installer still completes but the server entry cannot be prepared; the launcher warns.

## 4. Build the installers

Native packaging must run on the target operating system. Use one of:

- The included GitHub Actions workflows `.github/workflows/release-windows.yml` and `.github/workflows/release-macos.yml` (recommended).
- A Windows 10/11 machine with Node.js 20+, Rust MSVC, and the Tauri 2 prerequisites.
- A Mac with the Xcode command line tools, Node.js 20+ and Rust.

On Windows:

```powershell
npm ci
npm run build
npm run sidecar
npm run tauri build
```

The NSIS installer is written under `target/release/bundle/nsis/`. The sidecar `snb-updater.exe` is bundled and installed next to the launcher.

On macOS:

```bash
npm ci
npm run build
npm run sidecar:universal
npm run tauri build -- --target universal-apple-darwin --bundles dmg
```

The universal disk image is written under `target/universal-apple-darwin/release/bundle/dmg/`. It runs on Apple Silicon and Intel Macs; `snb-updater` is bundled inside `Sky & Beyond.app/Contents/MacOS/`.

The included workflows are the reproducible build paths; test each installer on a clean machine of that platform (Windows VM, and both Mac architectures where possible) before wide distribution.

## 5. Publish a release and update manifest

1. Set the launcher version in `package.json`, `Cargo.toml` workspace/package files and `src-tauri/tauri.conf.json`; keep every file identical.
2. Build and test the installers on Windows and macOS.
3. Upload the `.exe` and the `.dmg` to a GitHub Release.
4. Compute SHA-256 and size:
   ```bash
   sha256sum "Sky-and-Beyond_x.y.z_x64-setup.exe"
   stat -c %s "Sky-and-Beyond_x.y.z_x64-setup.exe"
   ```
   On Windows PowerShell:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\setup.exe
   (Get-Item .\setup.exe).Length
   ```
   On macOS:
   ```bash
   shasum -a 256 "Sky-and-Beyond_x.y.z_universal.dmg"
   stat -f%z "Sky-and-Beyond_x.y.z_universal.dmg"
   ```
5. Update `repository/launcher/update-manifest.json` with the **new** version, minimum version, exact HTTPS URL, size, SHA-256 and filename **for every platform**. The universal DMG is published under both `macos-aarch64` and `macos-x86_64`; `node scripts/prepare-release.mjs <artifact> <version> <url> stable <platform>` writes one entry at a time.
6. Optional: sign the installer and put the base64 Ed25519 signature in `signature`. Verify the public key in `launcher-config.json`.
7. Commit the manifest. Launch the old version once to verify the mandatory update prompt.

If you publish the manifest before the installer URL is live, players will be blocked. If you publish a bad release, follow [UPDATES-AND-ROLLBACK.md](UPDATES-AND-ROLLBACK.md).

## 6. Updates and rollback

The launcher checks the stable update manifest at every startup in release builds. If a newer version or a version below `minimumVersion` is published, a blocking update screen appears. The player cannot bypass it.

The update process:

1. Download to a staging directory.
2. Check size, SHA-256 and optional Ed25519 signature.
3. Start the external `snb-updater` helper.
4. Back up the current launcher (the whole `.app` on macOS).
5. Windows: run the NSIS package silently. macOS: mount the verified `.dmg`, copy the new `Sky & Beyond.app` next to the old bundle with `ditto`, and swap it into place.
6. Start the new launcher with a run identifier (`open -n` on macOS).
7. Wait for the UI health marker (120 seconds).
8. On failure, restore the backup, put the old `.app` back and relaunch it.

The newest two backups remain under `%APPDATA%\com.skyandbeyond.launcher\update-backups\` (Windows) or `~/Library/Application Support/com.skyandbeyond.launcher/update-backups/` (macOS). Updater logs are in the launcher data directory under `logs/updater.log`.

If the update service itself is unavailable, the launcher blocks normal use with a clear error instead of silently bypassing the mandatory check. Settings/diagnostics can still be opened from the blocked screen (logs are accessible via the button).

## 7. Player data and world safety

- Dedicated instance default: `%USERPROFILE%\.skyandbeyond` (or platform equivalent).
- Launcher data: `%APPDATA%\com.skyandbeyond.launcher`.
- Backups: `<instance>\snb-backups`, zipped and validated before the old backup policy applies.
- Automatic backups run before launch when the configured interval is due. A game must not be running for backup or restore.
- Restoring requires confirmation, creates a safety snapshot first, extracts into staging, then replaces `saves` transactionally.
- Repair never deletes worlds, settings, local mods or resource packs.

## 8. AutoModpack

The custom AutoModpack JAR is compiled into the launcher (`src-tauri/resources/AutoModpack-Custom-1.21.1-neoforge.jar`, identified by `automodpack.sha256` in `launcher-config.json`), so it is never downloaded during installation. At every startup and every install the launcher writes that JAR to `mods/` and removes every other AutoModpack JAR, including old copies in `mods-disabled/`. A JAR whose bytes differ from the expected build (an older version, a corrupt file or an AutoModpack self-update) is replaced. `automodpack/` configuration and downloaded packs are never modified, and launcher-managed AutoModpack files stay protected from the mod UI.

### Publishing a new AutoModpack JAR without a launcher release

Add an `automodpack` object to `repository/config/launcher.json` and upload the JAR to a public HTTPS URL (for example the Pages site or a GitHub release):

```json
"automodpack": {
  "version": "custom-1.21.1-2",
  "url": "https://skyfoxmcdev.github.io/snb/launcher/AutoModpack-Custom-1.21.1-neoforge.jar",
  "sha256": "<64 hex characters>",
  "fileName": "AutoModpack-Custom-1.21.1-neoforge.jar"
}
```

The launcher compares the installed JAR with `sha256` at startup, downloads the file when it differs, verifies size/SHA-256 and JAR structure, then replaces the old copy. If the download fails, the bundled JAR is used instead. Invalid entries (non-HTTPS URL, bad hash, unsafe file name) are ignored. Remove the object to fall back to the bundled build.

The custom build has **no pinned-mod-id feature**. Do not claim in-game that client-side mod conflicts are automatically prevented. Document conflicts to players; server-side AutoModpack remains authoritative for synchronised mods.

## 9. Privacy and security checklist

- [ ] No analytics, telemetry, crash upload or tracking.
- [ ] No origin IP in JSON, logs, diagnostics, errors, assets or releases.
- [ ] No GitHub write token, private key, Microsoft token or server credential in the launcher.
- [ ] All remote URLs HTTPS.
- [ ] Update manifest SHA-256 verified; optional Ed25519 key configured.
- [ ] Public repository contains only public JSON/assets/releases.
- [ ] Do not enable Windows auto-start.
- [ ] Keep launcher open while Minecraft runs; it minimises and restores itself.

## 10. Linux

Windows and macOS are supported distributions. The core engine, Tauri config, CI and UI are portable, but Linux is not packaged yet. To add it:

1. Add a native Tauri bundle target (AppImage/deb) and platform icon.
2. Add a platform-specific update artifact (`.AppImage`) to the manifest.
3. Update `snb-updater` installation commands for that platform.
4. Build and test on the target OS.
5. Change `bundle.targets` only when a real tested build is ready.

Do not advertise Linux support until those steps are complete.
