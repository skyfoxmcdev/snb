# Launcher updates and emergency rollback

## Policy

Launcher updates are **mandatory**. In a release build the launcher fetches `launcher/update-manifest.json` at startup. It blocks normal use if:

- the remote version is newer than the installed version, or
- the installed version is below `minimumVersion`, or
- the manifest cannot be fetched or validated.

The one exception is macOS: a release with no macOS artifact does not block Macs, because it cannot be installed there. A missing **Windows** or **Linux** artifact still blocks: it means the manifest is broken rather than the platform being unsupported.

There is no hidden bypass. The update screen offers retry/log access. Debug builds skip the online check by default to allow local UI development; setting `SNB_FORCE_UPDATE_CHECK=1` tests the live behavior.

## Manifest format

```json
{
  "schemaVersion": 1,
  "version": "0.2.0",
  "minimumVersion": "0.1.0",
  "mandatory": true,
  "releasedAt": "2026-11-07T12:00:00Z",
  "notes": { "en": "Release notes", "fr": "Notes de version" },
  "platforms": {
    "windows-x86_64": {
      "url": "https://github.com/OWNER/REPO/releases/download/v0.2.0/Sky-and-Beyond_0.2.0_x64-setup.exe",
      "sha256": "64 lowercase hex characters",
      "size": 12345678,
      "signature": "optional base64 Ed25519 signature",
      "fileName": "Sky-and-Beyond_0.2.0_x64-setup.exe"
    },
    "macos-aarch64": {
      "url": "https://github.com/OWNER/REPO/releases/download/v0.2.0/Sky-and-Beyond_0.2.0_universal.dmg",
      "sha256": "64 lowercase hex characters",
      "size": 34567890,
      "signature": "optional base64 Ed25519 signature",
      "fileName": "Sky-and-Beyond_0.2.0_universal.dmg"
    },
    "macos-x86_64": {
      "url": "https://github.com/OWNER/REPO/releases/download/v0.2.0/Sky-and-Beyond_0.2.0_universal.dmg",
      "sha256": "64 lowercase hex characters",
      "size": 34567890,
      "signature": "optional base64 Ed25519 signature",
      "fileName": "Sky-and-Beyond_0.2.0_universal.dmg"
    },
    "linux-x86_64": {
      "url": "https://github.com/OWNER/REPO/releases/download/v0.2.0/Sky-and-Beyond_0.2.0_amd64.AppImage",
      "sha256": "64 lowercase hex characters",
      "size": 45678901,
      "signature": "optional base64 Ed25519 signature",
      "fileName": "Sky-and-Beyond_0.2.0_amd64.AppImage"
    }
  }
}
```

Rules:

- `schemaVersion` is exactly `1`.
- `version` and `minimumVersion` are valid semver.
- Platform keys are `windows-x86_64`, `macos-aarch64`, `macos-x86_64` and `linux-x86_64`; the launcher selects the key for the machine it runs on. A universal macOS DMG is published under **both** macOS keys with the same URL, size and hash.
- Every platform artifact has a direct HTTPS URL, a 64-character SHA-256, a positive size and a safe filename (`.exe`/`.msi` on Windows, `.dmg` on macOS, `.AppImage` on Linux). A Linux `.deb` is rejected before download because the helper cannot install it without root rights.
- A version bump must publish an artifact for every supported platform. On macOS a missing artifact is not a mandatory update (a Windows-only release must not brick Macs), but a missing Windows or Linux artifact still blocks. Publish every platform before bumping the manifest version.
- `mandatory: false` is accepted for data-only releases, but an installed version below `minimumVersion` is always blocked. For launcher binaries, keep `mandatory: true`.
- Use [scripts/prepare-release.mjs](../scripts/prepare-release.mjs) to fill hash and size safely.

## Optional Ed25519 signing

The checksum is mandatory. Signing is strongly recommended:

1. Generate a private key once, offline:
   ```bash
   openssl genpkey -algorithm ED25519 -out update-private.pem
   ```
   Keep this file offline and backed up. Never commit it.
2. Put the raw 32-byte public key, base64-encoded, in `src-tauri/resources/launcher-config.json` at `update.publicKey` (validated as exactly 32 bytes).
3. Sign the exact installer bytes:
   ```bash
   openssl pkeyutl -sign -inkey update-private.pem -rawin -in setup.exe -out signature.bin
   base64 -w0 signature.bin
   ```
   On Windows use `certutil -encode` or Git Bash `base64`.
4. Paste the base64 result into the manifest `signature` field.
5. If a public key is configured, a missing or invalid signature is a hard failure.

You can leave `publicKey` empty during early development; checksum verification still applies. Treat the key change as a security event.

## Transactional flow

1. Manifest fetched and validated; artifact selected for the current platform.
2. Installer downloaded to the launcher's `updates/` directory (`%APPDATA%\com.skyandbeyond.launcher\updates\` on Windows, `~/Library/Application Support/com.skyandbeyond.launcher/updates/` on macOS, `~/.local/share/com.skyandbeyond.launcher/updates/` on Linux).
3. Size and SHA-256 verified; optional Ed25519 verified.
4. External `snb-updater` sidecar starts. On every platform it copies itself out of the installation directory, so replacing the launcher cannot overwrite the helper while it runs.
5. Existing launcher directory is copied to `update-backups/app-<version>-<timestamp>` on Windows and the `.app` bundle is copied on macOS. On Linux the running `.AppImage` file is copied to `update-backups/app-<timestamp>.AppImage`.
6. Windows: NSIS installer runs silently. macOS: the `.dmg` is mounted, the new `Sky & Beyond.app` is copied with `ditto` next to the old bundle and then swapped into place. Linux: the new `.AppImage` is copied next to the old file and swapped into place with renames; the running AppImage is never modified inside its read-only mount.
7. New launcher starts with `--snb-update-run=<id>` (`open -n` on macOS; the new `.AppImage` file on Linux).
8. The UI calls the health command once bootstrap succeeds; the helper sees `update-health.json`.
9. On success, the helper exits and keeps the newest two previous-version backups for emergency use; older ones are pruned.
10. On installer failure, missing health marker (120 seconds) or startup failure, the helper restores the backup and relaunches the previous version. On macOS the previous `.app` is renamed back; if `/Applications` is not writable, the disk image is opened so the player can install manually. On Linux the previous `.AppImage` bytes are copied back and reopened. A launcher started from an extracted directory (no `APPIMAGE` path) refuses the in-place update and keeps running.

Logs: `<launcher data>/logs/updater.log`.

## Emergency owner rollback

Use this when a published version passed its health check but is functionally bad.

1. **Stop publishing the bad version.** Do not leave the manifest pointing at it.
2. Build a fixed release from the previous good commit with a **new, higher version number**.
3. Publish and verify the fixed installer.
4. Update `launcher/update-manifest.json` to the fixed version. Clients that installed the bad build will see the mandatory update on next launch.
5. If the bad build cannot start, players can install the previous installer manually from GitHub Releases. The automatic helper backup is at:
   - `%APPDATA%\com.skyandbeyond.launcher\update-backups\` (Windows)
   - `~/Library/Application Support/com.skyandbeyond.launcher/update-backups/` (macOS)
   - `~/.local/share/com.skyandbeyond.launcher/update-backups/` (Linux, `.AppImage` backups)
6. If the update service is down, the launcher intentionally blocks; restore Pages availability rather than instructing players to bypass it.
7. Record the incident in the repository release notes, preserve logs, and rotate signing keys only if a private key was compromised.

Never delete the only working installer or private key. Never publish a manifest whose artifact URL/hash is not already live.
