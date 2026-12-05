# Building and releasing

## Local checks

```bash
npm ci
npm run build
cargo test -p snb-core -p snb-updater
npm run sidecar
cargo check --workspace
```

`npm run sidecar` builds `snb-updater` and copies it to `src-tauri/binaries/snb-updater-<rust-host-triple>[.exe]`. Tauri requires this file before bundling. On macOS, `npm run sidecar:universal` builds both architectures, writes `snb-updater-aarch64-apple-darwin` and `snb-updater-x86_64-apple-darwin` (each universal build pass resolves the sidecar by its own triple) and merges them with `lipo` into `snb-updater-universal-apple-darwin` for the bundling pass. All three names are required.

## Desktop development

```bash
npm run tauri dev
```

Linux needs the standard Tauri 2 libraries (WebKitGTK 4.1, GTK 3, librsvg, patchelf, OpenSSL). Windows needs the WebView2 runtime (installed by the NSIS package if missing) and the MSVC Rust toolchain. macOS needs the Xcode command line tools; `tauri dev` uses the system WKWebView.

## Windows installer

```powershell
npm ci
npm run build
npm run sidecar
npm run tauri build
```

Output: `target/release/bundle/nsis/*.exe`.

The app uses an NSIS current-user install. Verify on a clean Windows 10/11 VM:

1. Installer runs without admin.
2. Launcher opens and onboarding works.
3. Java, Minecraft, NeoForge, AutoModpack install.
4. Worlds/backups are in the selected instance, not `.minecraft`.
5. Play opens Minecraft at the main menu; launcher minimizes/restores.
6. Uninstall leaves player data intact.

## macOS disk image

```bash
npm ci
npm run build
npm run sidecar:universal
npm run tauri build -- --target universal-apple-darwin --bundles dmg
```

Output: `target/universal-apple-darwin/release/bundle/dmg/*.dmg`. The disk image contains
`Sky & Beyond.app` and an Applications shortcut; players drag the app into
`/Applications`.

The build is unsigned by default. macOS 15 removed the Control-click → **Open**
bypass for downloaded apps, so players have to launch it once and allow it in
System Settings → Privacy & Security → **Open Anyway** (older releases may still
show the right-click prompt). Signing and notarizing removes that step; to do it,
provide a Developer ID Application certificate in the build environment and set
**all** of:

- `APPLE_CERTIFICATE` (base64 `.p12`) and `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY` (`Developer ID Application: … (TEAMID)`)
- `APPLE_TEAM_ID`
- `APPLE_ID` and `APPLE_PASSWORD` (an app-specific password), or the App Store
  Connect API key trio `APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_PATH`

Tauri fails with `MissingTeamId` when `APPLE_ID` is set without `APPLE_TEAM_ID`,
so enable the whole set or none of it. With credentials present, `tauri build`
signs, notarizes and staples the app automatically. Verify with
`codesign --verify --deep --strict` and `spctl --assess --type execute` before
publishing. Never tell players to disable Gatekeeper globally.

macOS updates do not run an installer. The helper mounts the verified `.dmg`,
copies the new bundle next to the old one with `ditto`, swaps it into place and rolls back the previous `.app` if the new build
does not report health within 120 seconds. `/Applications` must be writable for
the account; when it is not, the helper opens the disk image so the player can
drag the app in manually.

The release workflow mounts the finished DMG and fails the build unless the app
contains the launcher executable and the `snb-updater` sidecar, both slices are
present (`lipo -archs` shows `arm64` and `x86_64`), and `LSMinimumSystemVersion`
is set. Run the manual checklist on a clean Mac (Apple Silicon and, if
available, Intel):

1. Drag the app out of the disk image to `/Applications` and launch it.
2. Onboarding, Java download, Minecraft/NeoForge install and Play work.
3. The traffic lights minimise/zoom/close; the window is draggable.
4. Minecraft opens at the main menu and the launcher restores when it exits.
5. A version bump in the manifest installs and reopens the launcher.

## GitHub Actions

- `.github/workflows/ci.yml`: Linux tests/build and workspace compile, plus a macOS job that runs the same tests and compiles the macOS launcher on every push.
- `.github/workflows/pages.yml`: publishes `repository/` to GitHub Pages.
- `.github/workflows/release-windows.yml`: Windows tests, sidecar, NSIS build, artifact upload; on a version tag it also creates/updates a GitHub Release.
- `.github/workflows/release-macos.yml`: macOS tests, universal sidecar, universal DMG, artifact upload; on a version tag it attaches the DMG to the same GitHub Release.

The Windows and macOS workflows are the reproducible build paths. Neither workflow publishes the Pages update manifest automatically. Enable Pages once (Settings → Pages → Source: GitHub Actions), then update the manifest after testing the generated installer, following [OWNER-GUIDE.md](OWNER-GUIDE.md#5-publish-a-release-and-update-manifest).

## Version bump checklist

- `package.json`
- `src-tauri/tauri.conf.json`
- `Cargo.toml` workspace version
- any explicit crate versions
- `repository/launcher/update-manifest.json` after upload, with an entry for **every** published platform (`windows-x86_64`, `macos-aarch64`, `macos-x86_64`); the first macOS update also needs `version`/`minimumVersion` above the build players already have, because a Mac on 0.3.1 ignores a manifest that still says 0.3.1
- release notes/`config/launcher.json` announcements if desired

Do not publish a manifest with a placeholder URL, zero hash or size of 1.

## Future targets

Add a Linux target only after implementing a native bundle and updater commands. `tauri.conf.json` advertises NSIS, `tauri.macos.conf.json` advertises `app`/`dmg`; do not claim support for a platform without a tested package.
