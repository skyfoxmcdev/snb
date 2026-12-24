# Remote configuration reference

The launcher fetches four public files in parallel and validates each independently:

```text
config/server.json
config/launcher.json
config/appearance.json
config/news.json
```

A fifth file controls mandatory binary updates: `launcher/update-manifest.json`.

All files use `"schemaVersion": 1`. Invalid files are rejected individually; the last valid cache is used when available, otherwise safe defaults. An unavailable file never crashes the launcher. All remote URLs must be HTTPS; appearance image paths may also be app-relative (for example `/branding/logo.png`). The origin server IP is rejected.

Localized text accepts either a plain string (used for both languages) or an object:

```json
{ "en": "English text", "fr": "Texte français" }
```

## server.json

| Field | Type | Notes |
| --- | --- | --- |
| `schemaVersion` | number | Must be `1`. |
| `endpoint.host` | string | **Public Playit hostname only.** An IPv4/IPv6 literal is rejected. |
| `endpoint.port` | number | 1–65535. |
| `displayName` | string | Shown in the UI; max 80 chars. |
| `description` | localized | Short description. |
| `maintenance` | boolean | Shows a maintenance notice. |
| `maintenanceMessage` | localized | Maintenance text. |
| `info` | array | Optional rows: `{ "label": localized, "value": localized }`. |
| `distantHorizons` | object | Optional Distant Horizons LOD archive of the map (see below). |

The launcher pings the endpoint to display online/offline/unknown and writes the `servers.dat` entry named **Sky & Beyond**. It never auto-connects.

### distantHorizons

Publishes the server's pre-generated Distant Horizons LOD database so a player sees the whole map as soon as they join. The archive is downloaded and copied into the client's `Distant_Horizons_server_data/<folder>/` cache, which is where the mod reads multiplayer LOD data. The Distant Horizons mod URL-encodes the server name to name that folder (`Sky & Beyond` becomes `Sky+%26+Beyond`); the launcher applies the same encoding to `folder`.

```json
"distantHorizons": {
  "url": "https://skyfoxmcdev.github.io/snb/server/distant-horizons.zip",
  "sha256": "37495e30d9fad85da31d3f65190f1a59c547194355675e30b6a5da3eace29c4f",
  "size": 146802445,
  "parts": 2,
  "folder": "Sky & Beyond",
  "version": "2026-12-23"
}
```

| Field | Notes |
| --- | --- |
| `url` | HTTPS URL of a zip whose **contents** are the server folder (`<level folder>/DistantHorizons.sqlite`). |
| `sha256` | 64 hex characters. Empty means the launcher reads `<url>.sha256` (first token of a one-line file) next to the archive. |
| `size` | Size in bytes of the complete archive; `0` means it is read from the download. |
| `parts` | Optional. `2` or more means the archive is split into `<url>.part001`, `<url>.part002`, ... and joined before verification. `0` or `1` means `url` is the complete archive. GitHub rejects files over 100 MiB, so the 147 MB LOD archive is published in two parts. |
| `folder` | Server name under `Distant_Horizons_server_data` (`Sky & Beyond`). The launcher URL-encodes it like the mod does, so it is stored under `Sky+%26+Beyond`. Empty defaults to `displayName`, which is also the multiplayer entry name. |
| `version` | Opaque revision marker; change it to force a re-download. |

The launcher extracts the archive with path-traversal protection into a staging directory, then copies each file into `Distant_Horizons_server_data/<encoded folder>/`. For the Sky & Beyond map the archive root contains `lq8scdii8ckmq@minecraft@@overworld/DistantHorizons.sqlite`, so the final file is `Distant_Horizons_server_data/Sky+%26+Beyond/lq8scdii8ckmq@minecraft@@overworld/DistantHorizons.sqlite`. Every other `DistantHorizons.sqlite` found in a child folder of `Distant_Horizons_server_data` (another server folder name, an older launcher path, another dimension) is replaced with the published database too; stale `-wal`/`-shm` sidecars are removed and unrelated files are kept. Downloads are size/checksum-verified; when `parts` is set, the assembled archive is verified before extraction. An absent archive, invalid digest or offline network produces a warning (install step and log) and never blocks the launcher or the game.

Players can force a new download from **Settings → About → Distant Horizons data → Force download**. The button ignores the local revision marker and replaces the local databases with the published one. It is disabled while Minecraft is running. A progress bar shows the download and installation phases during the installation step, at startup and in the Settings window.

### Contract for the owner's server-side service

The separate service that owns the Playit tunnel must publish only:

```json
{
  "host": "current-public-endpoint.at.playit.gg",
  "port": 25565
}
```

It must never publish, log or return the origin IP. Keep origin credentials off this public path. The launcher can consume an endpoint-only update JSON if you adapt it, but the shipped schema expects the full `server.json`. The service should update the file when the tunnel changes. Clients receive endpoint changes on next startup; no continuous polling is required.

## launcher.json

| Field | Type | Notes |
| --- | --- | --- |
| `schemaVersion` | number | Must be `1`. |
| `latestVersion` | semver/null | Informational; the binary update manifest is authoritative. |
| `minimumVersion` | semver/null | Informational. |
| `notes` | localized | Release notes. |
| `announcements` | array | Up to 10. See below. |
| `buttons` | array | Up to 6 custom external buttons. |
| `links` | object | Optional `discord` and `website` HTTPS URLs. |
| `automodpack` | object | Optional newer AutoModpack JAR (see below). |
| `anticheat` | object | Optional Shield policy and extra rules (see below). |
| `maintenance.active` | boolean | Launcher maintenance notice. |
| `maintenance.message` | localized | Maintenance text. |

Announcement fields: `id`, `level` (`info`, `important`, `maintenance`, `event`, `warning`), `title`, `body`, optional `startsAt`, `endsAt`, `link`, and `dismissible`. Duplicate IDs are removed. Links must be HTTPS.

Button fields: `id`, `label` (localized), `url` (HTTPS), `icon` (short name), `style` (`primary` or `secondary`).

### automodpack

Publishes an AutoModpack JAR that supersedes the build bundled in the launcher:

```json
"automodpack": {
  "version": "custom-1.21.1-2",
  "url": "https://example.com/AutoModpack-Custom-1.21.1-neoforge.jar",
  "sha256": "<64 hex characters>",
  "fileName": "AutoModpack-Custom-1.21.1-neoforge.jar"
}
```

The launcher hashes the installed JAR at startup; if it differs it downloads this URL, verifies size/SHA-256 and the NeoForge mod manifest, then removes older AutoModpack JARs. A failed download falls back to the bundled JAR. Entries with a non-HTTPS URL, a malformed hash or an unsafe file name are ignored entirely.

### anticheat

Policy and extra rules for the client integrity guard. Every field is optional; an absent object keeps the built-in signatures and the default `block` policy at `high` severity.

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

| Field | Notes |
| --- | --- |
| `enforcement` | `monitor` (record only), `block` (refuse the launch), `quarantine` (move flagged files to `.snb/quarantine` and rescan). Default `block`. |
| `blockSeverity` | `low`, `medium`, `high` or `critical`. Default `high`. |
| `strict` | Also report mods the launcher did not install (medium severity). Default `false`. |
| `scanResourcepacks` / `scanShaders` | Enable pack analysis. Default `true`. |
| `bannedModIds` | Extra NeoForge/Fabric mod ids (lowercase). |
| `bannedNames` | Extra file-name tokens, matched as whole tokens (`freecam`, not `flywheel`). |
| `bannedHashes` | SHA-256 digests of banned files. |
| `trustedModIds` / `trustedHashes` | Allowlist that suppresses a finding for a legitimate mod. |

Invalid values (non-HTTPS is not applicable here; tokens with separators, malformed hashes, unknown enforcement values) are dropped during validation. The launcher caches the last valid file.

## appearance.json

| Field | Notes |
| --- | --- |
| `logoUrl` | Optional image: HTTPS URL or app-relative path (`/branding/logo.png`). |
| `backgroundUrl` | Optional main background: HTTPS URL or app-relative path. |
| `bannerUrl` | Optional banner: HTTPS URL or app-relative path. |
| `playerIconUrl` | Optional account icon: HTTPS URL or app-relative path. Players cannot change it in the UI. |
| `tagline` | Localized short tagline. |
| `colors` | Dark theme palette. |
| `lightColors` | Light theme palette (falls back to sensible light defaults per field). |
| `backgroundOverlay` | Number 0–0.9. |

Palette keys: `background`, `surface`, `text`, `muted`, `border`, `primary`, `secondary`, `accent`. Values must be valid hex colours. Invalid values fall back to defaults.

### Brand assets (developer only)

The launcher ships no logo, background photograph or player face. All of them come from `appearance.json`:

```json
{
  "logoUrl": "/branding/logo.png",
  "backgroundUrl": "/branding/background.jpg",
  "playerIconUrl": "/branding/player.png"
}
```

Put the files in `public/branding/` (they are bundled at build time), or use absolute HTTPS URLs so they can change without a new installer. `repository/config/appearance.json` is also compiled into the launcher as the build-time fallback, so local `/branding/...` values work even when the remote configuration is unreachable; a valid remote `appearance.json` takes precedence. When a value is empty or fails to load, the UI falls back to the theme gradient and a typographic monogram. These fields are not exposed in Settings: only the developer edits `appearance.json`, so players cannot replace the images from the launcher.

Changes take effect on the next launcher startup. Players can override theme mode (system/dark/light) and language in Settings.

## news.json

Fields per item: `id`, `title`, `summary`, `body`, optional `imageUrl` (HTTPS), optional `publishedAt` (ISO-8601), optional `link` (HTTPS), `pinned`. Titles are required; up to 30 items are kept. Items are sanitised and duplicate IDs removed.

## Update manifest

See [UPDATES-AND-ROLLBACK.md](UPDATES-AND-ROLLBACK.md). The shipped starter is `repository/launcher/update-manifest.json`.

## Distant Horizons data

The archive is fetched once per revision at startup and during installation; the `.snb/distant-horizons/installed.json` marker records the digest, revision and folder so an up-to-date client does not download it again. Publishing new LOD data requires uploading the zip parts (and the `.sha256` sidecar) to `repository/server/` and updating `sha256`, `size`, `parts` and `version` in `server.json`. Keep every part below 100 MiB for GitHub. The game must be closed while the cache is replaced; the startup sync is skipped while Minecraft runs.

## Caching and failure behavior

- Valid configuration is cached in the launcher data directory under `remote-cache/`.
- Each file falls back independently.
- The last valid Playit endpoint is stored separately and reused if the new `server.json` lacks one.
- The launch update manifest is **not** cached: a stale manifest could bypass or fabricate mandatory updates.
- Remote configuration can never execute commands or code.
- The launcher displays a warning and continues with cached/default settings when possible.
