# Sky & Beyond Launcher — Owner Guide

This guide is for the Sky & Beyond project owner. It explains what must be configured, how to publish the launcher, and how to operate it safely.

## 1. What you own

There are three separate pieces:

1. **Launcher repository** (this project): source code, Windows installer, universal macOS disk image, Linux AppImage, automatic updater helper.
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

1. Stop the server (or copy a consistent snapshot), then zip the file so the archive root contains the client level folder the mod uses, for example `lq8scdii8ckmq@minecraft@@overworld/DistantHorizons.sqlite`. The launcher extracts this inside `Distant_Horizons_server_data/<encoded server folder>/`. The Distant Horizons mod URL-encodes the server name, so for `Sky & Beyond` the final file is `Distant_Horizons_server_data/Sky+%26+Beyond/lq8scdii8ckmq@minecraft@@overworld/DistantHorizons.sqlite`.
2. GitHub rejects files over 100 MiB. A larger zip is split into byte-identical parts named `distant-horizons.zip.part001`, `distant-horizons.zip.part002`, ... under `repository/server/`. Publish a one-line `repository/server/distant-horizons.zip.sha256` containing the SHA-256 of the complete zip (optionally followed by the file name).
3. Update `distantHorizons` in `repository/config/server.json`: `sha256` (complete zip), `size` (complete zip in bytes), `parts` (number of part files, or `0`/`1` for a single file), `folder` (`Sky & Beyond`, the server name before URL-encoding), and bump `version` whenever the archive changes or the target folder encoding changes.

The launcher downloads and verifies the archive at startup and during installation, then copies its files into `Distant_Horizons_server_data/<encoded folder>/` and replaces every other `DistantHorizons.sqlite` found in the child folders of `Distant_Horizons_server_data`. Nothing is downloaded while Minecraft is running, and a missing/invalid archive only logs a warning. Progress bars show the download and installation phases. Players can force a fresh download and replacement from **Settings → About → Distant Horizons data**.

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

Native packaging runs on the target operating system. The recommended path is the unified GitHub Actions workflow `.github/workflows/release.yml`: it builds Windows, macOS and Linux on every push and pull request, and publishes one GitHub Release when a `v*` tag is pushed. Local packaging is also possible:

- A Windows 10/11 machine with Node.js 20+, Rust MSVC and the Tauri 2 prerequisites.
- A Mac with the Xcode command line tools, Node.js 20+ and Rust.
- A Linux machine with the Tauri 2 libraries (WebKitGTK 4.1, GTK 3, librsvg, patchelf, OpenSSL), Node.js 20+ and Rust.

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

On Linux:

```bash
npm ci
npm run build
npm run sidecar
npm run tauri build -- --bundles appimage
```

The AppImage is written under `target/release/bundle/appimage/`. `snb-updater` is bundled next to the launcher and replaces the AppImage file during updates. Linux releases are AppImage only; `.deb` is not published because the non-elevated updater cannot install it.

The included workflow is the reproducible build path; test each package on a clean machine of that platform before wide distribution.

## 5. Publish a release and update manifest

1. Set the launcher version in `package.json`, `package-lock.json`, `Cargo.toml` workspace/package files, `Cargo.lock` and `src-tauri/tauri.conf.json`; keep every file identical.
2. Push the commit to `main` and wait for the `Build and release` workflow to pass Windows, macOS and Linux.
3. Push the tag `vX.Y.Z` (or push a `release/vX.Y.Z` branch if you cannot push tags). The workflow verifies the name against the version files, builds all three packages again and publishes **one** GitHub Release with the `.exe`, the `.dmg` and the `.AppImage` only after all three jobs succeed. On a `release/vX.Y.Z` branch the publish job also creates the `vX.Y.Z` tag.
4. Download the three release assets; do not hand-write hashes. `scripts/prepare-release.mjs` computes SHA-256 and size and updates one platform entry at a time:
   ```bash
   base="https://github.com/skyfoxmcdev/snb/releases/download/vX.Y.Z"
   node scripts/prepare-release.mjs "Sky-and-Beyond_X.Y.Z_x64-setup.exe" X.Y.Z "$base/Sky-and-Beyond_X.Y.Z_x64-setup.exe" stable windows-x86_64
   node scripts/prepare-release.mjs "Sky-and-Beyond_X.Y.Z_universal.dmg" X.Y.Z "$base/Sky-and-Beyond_X.Y.Z_universal.dmg" stable macos-aarch64
   node scripts/prepare-release.mjs "Sky-and-Beyond_X.Y.Z_universal.dmg" X.Y.Z "$base/Sky-and-Beyond_X.Y.Z_universal.dmg" stable macos-x86_64
   node scripts/prepare-release.mjs "Sky-and-Beyond_X.Y.Z_amd64.AppImage" X.Y.Z "$base/Sky-and-Beyond_X.Y.Z_amd64.AppImage" stable linux-x86_64
   ```
   The universal DMG is published under both `macos-aarch64` and `macos-x86_64`. The script warns when a key is missing; finish all four entries before committing the new manifest version.
5. Update `notes` in `repository/launcher/update-manifest.json` and the informational versions/notes in `repository/config/launcher.json` if desired.
6. Optional: sign each package and put the base64 Ed25519 signature in its `signature` field. Verify the public key in `launcher-config.json`.
7. Commit `repository/` so the Pages workflow deploys the manifest. Launch the old version once to verify the mandatory update prompt.

If you publish the manifest before the installer URL is live, players will be blocked. If you publish a bad release, follow [UPDATES-AND-ROLLBACK.md](UPDATES-AND-ROLLBACK.md).

## 6. Updates and rollback

The launcher checks the stable update manifest at every startup in release builds. If a newer version or a version below `minimumVersion` is published, a blocking update screen appears. The player cannot bypass it.

The update process:

1. Download to a staging directory.
2. Check size, SHA-256 and optional Ed25519 signature.
3. Start the external `snb-updater` helper.
4. Back up the current launcher (the whole `.app` on macOS).
5. Windows: run the NSIS package silently. macOS: mount the verified `.dmg`, copy the new `Sky & Beyond.app` next to the old bundle with `ditto`, and swap it into place. Linux: copy the new `.AppImage` next to the old file and swap it into place; the running AppImage is never modified inside its read-only mount.
6. Start the new launcher with a run identifier (`open -n` on macOS; the new AppImage file on Linux).
7. Wait for the UI health marker (120 seconds).
8. On failure, restore the backup, put the old launcher back and relaunch it. Linux restores the previous `.AppImage` bytes.

The newest two backups remain under `%APPDATA%\com.skyandbeyond.launcher\update-backups\` (Windows), `~/Library/Application Support/com.skyandbeyond.launcher/update-backups/` (macOS) or `~/.local/share/com.skyandbeyond.launcher/update-backups/` (Linux). Updater logs are in the launcher data directory under `logs/updater.log`.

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

Linux is supported as a portable x86_64 **AppImage**. `src-tauri/tauri.linux.conf.json` selects the AppImage bundle target, and the release workflow verifies and boots it in CI before publishing.

- Players need FUSE 2 (`libfuse2` on Ubuntu 22.04, `libfuse2t64` on Ubuntu 24.04). Without FUSE they can run the AppImage with `APPIMAGE_EXTRACT_AND_RUN=1` or extract it with `--appimage-extract`.
- Publish the AppImage under `linux-x86_64` in the update manifest. Its filename must end in `.AppImage`.
- The updater only supports replacing an AppImage in place. A launcher started from an extracted directory refuses the automatic update. `.deb` and `.rpm` are not published because they require an elevated package-manager update flow.
- Player data defaults to `~/.skyandbeyond`; launcher data, updates and backups live under `~/.local/share/com.skyandbeyond.launcher/`.
