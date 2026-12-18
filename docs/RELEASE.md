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

Linux needs the standard Tauri 2 libraries (WebKitGTK 4.1, GTK 3, librsvg, patchelf, OpenSSL), for example on Ubuntu 22.04/24.04:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libgtk-3-dev libssl-dev
```

Windows needs the WebView2 runtime (installed by the NSIS package if missing) and the MSVC Rust toolchain. macOS needs the Xcode command line tools; `tauri dev` uses the system WKWebView.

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
provide a Developer ID Application certificate and set **all** of:

- `APPLE_CERTIFICATE` (base64 `.p12`) and `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY` (`Developer ID Application: … (TEAMID)`)
- `APPLE_TEAM_ID`
- `APPLE_ID` and `APPLE_PASSWORD` (an app-specific password), or the App Store
  Connect API key trio `APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_PATH`

The `Build and release` workflow exports whichever of these repository secrets
are set to the build environment. Tauri fails with `MissingTeamId` when
`APPLE_ID` is set without `APPLE_TEAM_ID`, so enable the whole set or none of it.
With credentials present, `tauri build` signs, notarizes and staples the app
automatically. Verify with `codesign --verify --deep --strict` and
`spctl --assess --type execute` before publishing. Never tell players to disable
Gatekeeper globally.

macOS updates do not run an installer. The helper mounts the verified `.dmg`,
copies the new bundle next to the old one with `ditto`, swaps it into place and rolls back the previous `.app` if the new build
does not report health within 120 seconds. `/Applications` must be writable for
the account; when it is not, the helper opens the disk image so the player can
drag the app in manually.

The release workflow mounts the finished DMG and fails the build unless the app
contains the launcher executable and the `snb-updater` sidecar, both slices are
present (`lipo -archs` shows `arm64` and `x86_64`), and `LSMinimumSystemVersion`
is set. It also boots the built app and waits for the UI health marker. Run the
manual checklist on a clean Mac (Apple Silicon and, if available, Intel):

1. Drag the app out of the disk image to `/Applications` and launch it.
2. Onboarding, Java download, Minecraft/NeoForge install and Play work.
3. The traffic lights minimise/zoom/close; the window is draggable.
4. Minecraft opens at the main menu and the launcher restores when it exits.
5. A version bump in the manifest installs and reopens the launcher.

## Linux AppImage

Linux builds produce one portable x86_64 AppImage. The launcher runs from the
read-only AppImage mount, so the update helper replaces the `.AppImage` file
itself instead of running a system package manager.

```bash
npm ci
npm run build
npm run sidecar
npm run tauri build -- --bundles appimage
```

Output: `target/release/bundle/appimage/*.AppImage`. `src-tauri/tauri.linux.conf.json`
selects the `appimage` bundle target and the Game category.

Players need FUSE 2 to run the AppImage directly (`libfuse2` on Ubuntu 22.04,
`libfuse2t64` on Ubuntu 24.04). Without FUSE they can run it with
`APPIMAGE_EXTRACT_AND_RUN=1` or extract it with `--appimage-extract`. The release
workflow extracts the AppImage without FUSE and verifies that the launcher
executable, the `snb-updater` sidecar and a `.desktop` entry are present. It then
boots the AppImage under Xvfb and waits for the UI health marker.

Only AppImage is published for Linux. A `.deb` needs root rights and a package
manager, so the non-elevated update helper cannot install it safely; do not add
`.deb` to the manifest. Linux update packages must end in `.AppImage`.

Run the manual checklist on a clean Linux desktop:

1. Make the AppImage executable and launch it.
2. Onboarding, Java 21 detection/download, Minecraft/NeoForge install and Play work.
3. The custom title bar buttons minimise, maximise and close the window.
4. Minecraft opens at the main menu and the launcher restores when it exits.
5. A version bump in the manifest replaces the AppImage, reopens it and keeps the
   player data and worlds.

## GitHub Actions

- `.github/workflows/release.yml` — **Build and release**. Runs on every push to
  `main`/`master`, every pull request, every `v*` tag, every `release/v*` branch
  and manual dispatch.
  - `version` checks that `package.json`, `src-tauri/tauri.conf.json` and the
    Cargo workspace version agree; on a tag it also requires `v<version>`, and
    on a `release/v*` branch it requires `release/v<version>`.
  - `windows`, `macos` and `linux` build and test their package in parallel and
    upload it as a workflow artifact. The macOS job verifies and boots the DMG;
    the Linux job verifies and boots the AppImage.
  - `publish` runs for `v*` tags and `release/v*` branches, after all three build
    jobs succeed. It verifies that all three named assets exist and creates or
    updates one GitHub Release with them. A failed platform build therefore
    blocks the release instead of publishing a partial one. Pushing a
    `release/vX.Y.Z` branch also lets the job create the matching `vX.Y.Z` tag
    at that commit, for maintainers or tools that cannot push tags directly.
- `.github/workflows/ci.yml` — quick Linux tests/compile and macOS compile on
  pushes and pull requests.
- `.github/workflows/pages.yml` — publishes `repository/` to GitHub Pages.
- `.github/workflows/release-windows.yml` and `release-macos.yml` were replaced by
  the unified workflow above.

The workflow does not update the Pages manifest automatically. After the release
is published and its assets are online, compute the digests and commit the
manifest as described below. Enable Pages once (Settings → Pages → Source:
GitHub Actions).

## Release procedure

1. Bump the version in `package.json`, `Cargo.toml` (`[workspace.package]`) and
   `src-tauri/tauri.conf.json`. Update `package-lock.json` and `Cargo.lock` with
   the package manager/tooling (`npm install --package-lock-only` and a Cargo
   check or test) and commit everything.
2. Push the commit to `main`. Wait for the `Build and release` workflow to pass
   all three platform jobs; download and smoke-test the workflow artifacts if
   needed.
3. Tag the commit and push the tag:

   ```bash
   git tag v0.4.0
   git push origin v0.4.0
   ```

   Alternatively push a release branch at that commit:

   ```bash
   git push origin HEAD:release/v0.4.0
   ```

   The workflow checks the tag or branch name against the version files,
   rebuilds all three platforms and publishes the GitHub Release (and, for a
   release branch, the matching tag) only when Windows, macOS and Linux all
   succeed.
4. Download the three release assets and update the update manifest for every
   platform key:

   ```bash
   base="https://github.com/skyfoxmcdev/snb/releases/download/v0.4.0"
   node scripts/prepare-release.mjs Sky-and-Beyond_0.4.0_x64-setup.exe 0.4.0 \
     "$base/Sky-and-Beyond_0.4.0_x64-setup.exe" stable windows-x86_64
   node scripts/prepare-release.mjs Sky-and-Beyond_0.4.0_universal.dmg 0.4.0 \
     "$base/Sky-and-Beyond_0.4.0_universal.dmg" stable macos-aarch64
   node scripts/prepare-release.mjs Sky-and-Beyond_0.4.0_universal.dmg 0.4.0 \
     "$base/Sky-and-Beyond_0.4.0_universal.dmg" stable macos-x86_64
   node scripts/prepare-release.mjs Sky-and-Beyond_0.4.0_amd64.AppImage 0.4.0 \
     "$base/Sky-and-Beyond_0.4.0_amd64.AppImage" stable linux-x86_64
   ```

   The universal macOS DMG is published under both macOS keys with the same URL,
   size and SHA-256. The script warns when any key is still missing. Refresh the
   release notes in `notes` and the informational versions/notes in
   `repository/config/launcher.json`, then commit `repository/` so Pages deploys
   the manifest. Do not commit a version bump to the manifest before all four
   entries point at live assets.
5. Optional: sign each artifact and put the base64 Ed25519 signature in its
   `signature` field. Keep the private key offline.

Do not publish a manifest with a placeholder URL, zero hash or size of 1.

## Version bump checklist

- `package.json` and `package-lock.json`
- `src-tauri/tauri.conf.json`
- `Cargo.toml` workspace version (`Cargo.lock` follows)
- any explicit crate versions
- `repository/launcher/update-manifest.json` after upload, with entries for
  **every** published platform: `windows-x86_64`, `macos-aarch64`,
  `macos-x86_64`, `linux-x86_64`
- release notes and `repository/config/launcher.json` announcements if desired

## Platform scope

- Windows: x86_64 NSIS installer.
- macOS: universal `.app`/`.dmg` (Apple Silicon + Intel), minimum macOS 11.0.
- Linux: x86_64 AppImage only. A native `.deb`/`.rpm` target would need an
  elevated package-manager update flow before it can join the manifest.
