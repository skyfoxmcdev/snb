# Architecture

## Stack

- **Tauri 2** desktop shell, Rust backend, WebView frontend.
- **React 19 + TypeScript + Vite** UI, no telemetry SDK and no remote script execution.
- **`snb-core`**: pure testable Rust domain logic (no Tauri dependency).
- **`snb-updater`**: separate transactional update helper, bundled as a Tauri sidecar.
- Blocking `reqwest`/rustls downloads are executed in Tauri worker threads, never on the UI thread.

## Data boundaries

| Data | Default location |
| --- | --- |
| Launcher settings/logs/cache/update staging | OS app-data directory for `com.skyandbeyond.launcher` |
| Dedicated Minecraft instance | `~/.skyandbeyond` on Windows and Linux, `~/Library/Application Support/Sky & Beyond/instance` on macOS (player-selectable) |
| Worlds and backups | `<instance>/saves`, `<instance>/snb-backups` |
| Minecraft/NeoForge libraries/assets | `<instance>/versions`, `libraries`, `assets` |
| Launcher-managed marker/cache | `<instance>/.snb` |
| Guard reports/history, install ledger, quarantine | `<instance>/.snb/guard`, `.snb/mod-ledger.json`, `.snb/quarantine` |
| Distant Horizons multiplayer LOD cache | `<instance>/Distant_Horizons_server_data/<encoded server>/<level folder>/DistantHorizons.sqlite` (`Sky & Beyond` → `Sky+%26+Beyond`) |

The vanilla `.minecraft` directory is explicitly rejected as an instance directory during settings validation.

A single installation orchestrator runs ten idempotent steps: prepare, Java, Minecraft metadata/client, libraries, assets, NeoForge, AutoModpack, instance, server entry, verification. Each step emits real byte/file progress; no synthetic progress is used. All downloads are resumable `.part` files and checksum-verified before atomic rename. A failed step remains failed; the report is never marked ready unless the independent readiness checker passes.

## Modules

- `util`: atomic writes, hashes, safe joins, offline UUID, argument splitting, redaction/IP detection.
- `settings`: persisted preferences, memory/resolution validation, backup policy.
- `config` / `remote`: versioned remote schemas, HTTPS/IP validation, per-file caching and endpoint fallback.
- `http`: blocking downloader with resume, size/hash verification, cancellation and loopback test server.
- `server`: uncompressed NBT `servers.dat` create/update preserving other entries, plus server-list ping.
- `java`: detection, version parsing, Adoptium download, safe extraction, process execution with timeout/output limits.
- `minecraft`: Mojang manifest/version model, inheritance merge, rules, libraries, assets, completion marker.
- `neoforge`: checksum-verified official installer and generated profile validation.
- `automodpack`: bundled custom JAR installation, SHA-256 build identification, replacement of stale AutoModpack copies (enabled or disabled), optional verified download of a published JAR, protection, without touching AutoModpack config/packs.
- `catalog`: in-launcher Modrinth search across every NeoForge version of a project, per-project version list with the recommended build, explicit confirmation before a version not declared for this Minecraft version is installed, Modrinth-CDN only downloads, size/SHA-1 verification and install into `mods`, `shaderpacks` or `resourcepacks`.
- `distant_horizons`: verified download of the server's published LOD archive (optionally split into `<url>.partNNN` files), path-safe zip extraction into staging and per-file install into `Distant_Horizons_server_data/<server>/<level folder>/` (replacing an existing `DistantHorizons.sqlite` and its stale `-wal`/`-shm` sidecars), with a digest/revision marker so unchanged data is not downloaded again and a forced mode for the Settings button.
- `anticheat`: client integrity guard. Curated cheat signatures (name tokens, mod ids, class packages), SHA-256 bans, nested-JAR inspection, resource-pack PNG alpha analysis, launch-argument checks, install ledger, severity policy (monitor/block/quarantine), report history, quarantine and restore, plus a mods-folder watcher while the game runs. It only reads the instance directory and never uploads.
- `launch`: placeholder resolution, classpath, offline profile, argument construction, process spawning.
- `backups`: validated zip snapshots, retention, staging and transactional restore.
- `diagnostics`: local redacted zip export.
- `updater`: manifest, semver decisions, SHA-256 + optional Ed25519, staging and health markers.
- `snb-updater`: external transactional helper. Windows runs the NSIS installer, macOS swaps the `.app` bundle from the verified DMG, and Linux replaces the running `.AppImage` file in place; each path keeps a backup, checks UI health and rolls back on failure.
- Tauri `main.rs`: state, commands, events, window lifecycle, sidecar handoff.

## Offline identity

The launcher creates an offline UUID (MD5-based Java name UUID), no Microsoft token and no fake premium API. The server must legitimately support the resulting offline/forwarding mode. This restriction is intentional and documented; the launcher is not responsible for the server's authentication configuration.

## Security model

- HTTPS-only remote URLs; loopback HTTP allowed only for local tests/debug.
- Catalogue downloads are restricted to `*.modrinth.com` and every file is size/checksum-verified before it is moved into the instance.
- The guard is scoped to the dedicated instance and to launch arguments. It performs no process, screen or network inspection and never uploads a report; a patched client can bypass it, so it is explicitly not a replacement for server-side anti-cheat.
- Endpoint cannot be a literal IP, localhost or an internal suffix; remote JSON is scanned for IP literals before acceptance.
- All remote text is length-limited and sanitised; URLs are validated; no remote command execution.
- Path traversal protections on downloads, jars, archives, backups, assets and diagnostics.
- Logs are redacted at write time; diagnostics redact IPs, secrets, tokens and the home directory.
- No admin elevation, no Windows auto-start, no background daemon.
- Auto-update helper is external to the running app directory and restores a full directory backup on any failure.

## Process lifecycle

Play verifies installation and Java, runs the integrity guard (blocking or auto-quarantining before Java starts), refreshes `servers.dat`, optionally creates a due automatic world backup, spawns Java with redirected logs, minimises the launcher, and starts a waiter thread plus a mods-folder watcher. When Minecraft exits, the launcher restores and focuses itself and emits `game-exited`. A shared atomic flag prevents duplicate game/install/update activity.

## Constraints

- Minecraft/NeoForge version changes require code-level testing; the runtime configuration is intentionally internal.
- Windows, macOS and Linux are packaged. macOS uses a native overlay title bar, a universal `.app`/`.dmg` and a bundle-swap updater instead of an installer executable. Linux ships as an x86_64 AppImage with an in-place file-swap updater; `.deb`/`.rpm` packages are not published because they need an elevated package-manager update flow.
- The custom AutoModpack build does not expose pinned mod IDs; local/server conflict prevention is not claimed.
