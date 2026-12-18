# Sky & Beyond Launcher

Official desktop launcher for the **Sky & Beyond** Minecraft server. It installs a dedicated Minecraft **1.21.1** / NeoForge **21.1.248** / Java **21** instance, keeps the server address up to date from public GitHub Pages JSON, and manages mods, content, worlds, backups and diagnostics without touching the player's `.minecraft` folder.

The launcher is packaged as a Windows NSIS installer, a universal macOS disk image (Apple Silicon and Intel in one `.app`) and a Linux x86_64 AppImage. All three are built from the same source by `.github/workflows/release.yml`: every push to `main` and every pull request builds the three packages, and a `v*` tag publishes one GitHub Release after all three builds pass. The macOS DMG and Linux AppImage are also booted in CI until the UI writes its health marker.

## Player experience

- One central **Play** button; Minecraft opens at the main menu and never auto-connects.
- First-run wizard: username, installation directory, then real step-by-step installation.
- Automatic Java 21 detection or Eclipse Temurin JRE download from Adoptium.
- Official Mojang metadata and checksums; the official NeoForge installer creates the loader profile.
- Custom AutoModpack 1.21.1 build bundled inside the launcher and protected. A newer JAR can be published in the remote configuration and is downloaded, verified and installed automatically; older AutoModpack copies are replaced. Server modpack synchronisation is left entirely to AutoModpack.
- French and English, dark and light themes, local preferences.
- Mods, shaders and resource packs with add/remove/disable; AutoModpack files cannot be disabled or removed.
- In-launcher **Discover** panel: search and install mods, shaders and resource packs from **Modrinth** without leaving the launcher. Every download is restricted to Modrinth's CDN and verified (size and SHA-1) before installation.
- **Shield**: a local integrity guard that scans the instance before every launch and while the game runs. It recognises known cheat clients/mods (Freecam, X-Ray, Wurst, Meteor, Baritone, Kill Aura…), inspects JAR contents and nested JARs, detects X-Ray resource packs by their transparent base textures, verifies files against the launcher's install ledger, checks launch arguments, and can block or quarantine. Owner-published rules and a trusted allowlist update it without a new release.
- Verified zip backups of all worlds, configurable retention, restore with confirmation and a safety snapshot.
- Local diagnostic archive, redacted; nothing is uploaded.
- Mandatory transactional launcher updates with checksum/signature verification, rollback helper and health check.

## Security and privacy

- No telemetry, analytics, tracking or automatic uploads.
- Only the public **Playit** endpoint is used. The origin server IP is rejected in remote configuration, logs, diagnostics and user-facing errors.
- All remote configuration URLs require HTTPS. Downloads use size + SHA-1/SHA-256 checks; update installers can additionally use Ed25519 signatures.
- Catalogue downloads accept only `*.modrinth.com` HTTPS URLs.
- The Shield only reads the launcher's own instance directory and never uploads anything. It is an advisory gate for a cooperative modpack: a patched client can bypass it, so server-side anti-cheat remains required.
- No Microsoft credentials, GitHub write token or server credential is embedded. Offline profiles are explicitly documented as offline-only.

## Branding (developer)

All in-app artwork comes from `appearance.json`: `logoUrl`, `backgroundUrl` and `playerIconUrl`. Drop files in `public/branding/` and use `/branding/...` paths, or use absolute HTTPS URLs. `repository/config/appearance.json` is compiled in as the build-time fallback, so these local values work without publishing the remote config; a remote config still overrides them. These values are developer-controlled; there is no player-facing image setting. With no values, the launcher uses a theme gradient and typographic monograms, and no artwork is hardcoded in the UI.

## Development

Requirements: Node.js 20+, Rust 1.77.2+, and the Tauri 2 Linux/Windows/macOS prerequisites. Java is not required to build. On macOS, install the Xcode command line tools first (`xcode-select --install`).

```bash
npm ci
npm run build                 # TypeScript + Vite production build
cargo test -p snb-core -p snb-updater
npm run sidecar               # builds the update helper for this host
cargo check --workspace
npm run tauri dev             # desktop development
```

On Windows, `npm run sidecar && npm run tauri build` produces the NSIS `.exe` installer under `target/release/bundle/nsis/`. On macOS, `npm run sidecar && npm run tauri build -- --bundles dmg` produces `target/release/bundle/dmg/*.dmg`; `npm run sidecar:universal` followed by `npm run tauri build -- --target universal-apple-darwin --bundles dmg` builds the single universal disk image used for releases. On Linux, `npm run sidecar && npm run tauri build -- --bundles appimage` produces the portable `.AppImage` under `target/release/bundle/appimage/`; the updater replaces this file in place, so Linux releases are AppImage only. `.github/workflows/release.yml` builds all three packages on every change and publishes them together on a version tag. See [docs/RELEASE.md](docs/RELEASE.md).

## Repository layout

```text
crates/snb-core/       configuration, downloads, Minecraft/NeoForge, catalogue, backups, diagnostics, updates
crates/snb-updater/    external transactional update/rollback helper (Tauri sidecar)
src-tauri/             Tauri commands, window lifecycle, packaging
src/                   React 19 + TypeScript UI (FR/EN, themes)
repository/            starter GitHub Pages JSON and asset folders
.github/workflows/     Build and release pipeline, CI and GitHub Pages deploy
docs/                  owner, architecture, audit, remote-config, release and troubleshooting guides
```

## Before publishing

1. `remoteBaseUrl` is set to the project Pages URL (`https://skyfoxmcdev.github.io/snb/`); update it if the repository is renamed.
2. Enable GitHub Pages with **GitHub Actions** as the source; the `Pages` workflow publishes `repository/` (replace every `change-me` endpoint/asset URL).
3. Set the update public key if signed updates are required, or leave it empty to require only SHA-256.
4. Push the version commit to `main` (builds all three packages), then push a `vX.Y.Z` tag to publish the Windows installer, universal macOS DMG and Linux AppImage together in one GitHub Release.
5. Update `repository/launcher/update-manifest.json` with the final version, size, hash and URL for `windows-x86_64`, `macos-aarch64`, `macos-x86_64` and `linux-x86_64`.

See **docs/OWNER-GUIDE.md** for non-developer instructions.

## Verification status

Checked on a Windows host (Rust 1.96, Node 18) after the macOS support was added:

- `cargo test -p snb-core -p snb-updater` — **138 tests passed** (128 core tests including the 13 Shield detection/quarantine tests, catalogue parsing, update-manifest and starter-JSON validation and the platform-scoped update-package check, plus 10 updater-helper tests including the macOS bundle swap, the forced rename-failure path, rollback, staging, swap-cleanup and backup-pruning helpers), 0 failed.
- `npm run build` — TypeScript and Vite production build succeeded.
- `cargo check --workspace` — succeeded.

Also run on GitHub's macOS runners (`macos-15`):

- `.github/workflows/ci.yml` — 128 core tests and 10 updater tests passed, `npm run sidecar` built the sidecar, and `cargo check -p sky-and-beyond-launcher` compiled the macOS launcher.
- `.github/workflows/release-macos.yml` — built the universal `.dmg` (about 50 MB) and passed its verification step: `Sky & Beyond.app` with a working executable, the `snb-updater` sidecar in `Contents/MacOS`, `arm64` + `x86_64` in both binaries, and `LSMinimumSystemVersion` set.

Not claimed as tested: a full real Minecraft launch, a live Playit connection, a real GitHub Pages deployment, an installed Windows build, and **a launched macOS app**. The `.dmg` is built by CI, its structure is verified, and a smoke test boots the built app on the macOS runner until the frontend writes the same `update-health.json` marker the updater's rollback waits for, but Gatekeeper, the in-app `.app` swap and a real Minecraft launch on a Mac have not been executed anywhere yet; run the macOS checklist in [docs/RELEASE.md](docs/RELEASE.md) on real hardware. The updater's bundle swap, backup and rollback now run as a unit test on every host (through a plain tree copy instead of `ditto`), so the swap order and rollback are exercised, but `ditto` itself is not.

## License

Proprietary — Sky & Beyond. All rights reserved.
