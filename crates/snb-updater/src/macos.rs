//! Replaces the macOS `.app` bundle during a launcher update.
//!
//! macOS has no installer executable to run in place of an app: the verified
//! DMG is mounted, the bundle is copied next to the old one
//! with `ditto` and swapped in with a rename. The previous bundle is kept as a
//! rollback target until the new launcher reports UI health.
//!
//! The module is compiled on every host so the normal test run checks it; only
//! macOS calls it.

use std::ffi::OsStr;

use super::*;

/// `<...>/Sky & Beyond.app/Contents/MacOS/sky-and-beyond` points at the
/// bundle that must be replaced. Anything that is not inside an `.app`
/// returns `None`, and the caller keeps the cross-platform behaviour.
pub fn app_bundle_for_executable(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()? != OsStr::new("MacOS") {
        return None;
    }
    let contents = macos_dir.parent()?;
    if contents.file_name()? != OsStr::new("Contents") {
        return None;
    }
    let bundle = contents.parent()?;
    if bundle.extension()? != OsStr::new("app") {
        return None;
    }
    Some(bundle.to_path_buf())
}

/// Starts the replaced bundle through LaunchServices, so macOS treats it
/// as a normal app launch instead of a detached child of this short-lived
/// helper. The health marker is the proof that it actually started.
pub fn launch(bundle: &Path, run_id: &str) -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .arg("-n")
        .arg(bundle)
        .arg("--args")
        .arg(format!("--snb-update-run={run_id}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("new launcher could not start: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("the new launcher could not be opened: {status}"))
    }
}

/// First `.app` bundle directly inside `dir` (a mounted disk image or an
/// unpacked archive), sorted so two runs pick the same entry.
pub fn app_in_dir(dir: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension() == Some(OsStr::new("app")) && path.is_dir())
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

/// Which staging path an update artifact needs, from its file name. The
/// launcher downloads verified files with an extra `.verified` suffix, so
/// that suffix is ignored here.
pub fn artifact_kind(file_name: &str) -> Option<&'static str> {
    let lower = file_name.to_ascii_lowercase();
    let name = lower.strip_suffix(".verified").unwrap_or(&lower);
    if name.ends_with(".dmg") {
        Some("dmg")
    } else {
        None
    }
}

fn run(program: &str, args: &[&OsStr]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program} could not start: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{program} failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

/// `ditto` is Apple's documented way to copy a bundle: it preserves the
/// resource forks and extended attributes a plain recursive copy drops.
#[cfg(target_os = "macos")]
fn copy_bundle(source: &Path, destination: &Path) -> Result<(), String> {
    run(
        "/usr/bin/ditto",
        &[source.as_os_str(), destination.as_os_str()],
    )
}

/// Every other host copies the tree directly. The swap, backup and rollback
/// logic is identical everywhere, so the normal test run exercises it without
/// a Mac; only the copy primitive differs.
#[cfg(not(target_os = "macos"))]
fn copy_bundle(source: &Path, destination: &Path) -> Result<(), String> {
    copy_tree(source, destination).map_err(|error| format!("copy failed: {error}"))
}

/// Copies a bundle, replacing whatever is at `destination`.
fn ditto(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        fs::remove_dir_all(destination)
            .or_else(|_| fs::remove_file(destination))
            .map_err(|error| {
                format!("could not clear {}: {error}", destination.display())
            })?;
    }
    copy_bundle(source, destination)
}

/// Unpacks the verified update into `work` and returns the staged `.app`.
pub fn stage(installer: &Path, work: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(work)
        .map_err(|error| format!("could not create {}: {error}", work.display()))?;
    let file_name = installer
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string();
    match artifact_kind(&file_name) {
        Some(_) => {
            let mount = work.join("volume");
            fs::create_dir_all(&mount)
                .map_err(|error| format!("could not create the mount point: {error}"))?;
            run(
                "/usr/bin/hdiutil",
                &[
                    OsStr::new("attach"),
                    OsStr::new("-nobrowse"),
                    OsStr::new("-readonly"),
                    OsStr::new("-mountpoint"),
                    mount.as_os_str(),
                    installer.as_os_str(),
                ],
            )?;
            let staged = work.join("staged.app");
            let copied = app_in_dir(&mount)
                .ok_or_else(|| "the disk image does not contain a .app bundle".to_string())
                .and_then(|app| ditto(&app, &staged));
            // Always detach, even when the copy failed, so a failed update
            // never leaves the image mounted.
            let _ = run(
                "/usr/bin/hdiutil",
                &[OsStr::new("detach"), OsStr::new("-force"), mount.as_os_str()],
            );
            copied?;
            Ok(staged)
        }
        None => Err(format!("unsupported macOS update artifact: {file_name}")),
    }
}

/// Replaces `bundle` with `staged` after copying the current bundle to
/// `backup_dir`. Returns the backup path for a rollback.
pub fn install_bundle(
    bundle: &Path,
    staged: &Path,
    backup_dir: &Path,
    expected_executable: &OsStr,
) -> Result<PathBuf, String> {
    let stamp = format!("{}-{}", now_secs(), std::process::id());
    install_bundle_with_stamp(bundle, staged, backup_dir, expected_executable, &stamp)
}

/// [`install_bundle`] with a caller-chosen stamp. Tests use it to occupy the
/// paths the swap renames through, which is the only portable way to force the
/// failure branches that protect a player's working launcher.
pub(crate) fn install_bundle_with_stamp(
    bundle: &Path,
    staged: &Path,
    backup_dir: &Path,
    expected_executable: &OsStr,
    stamp: &str,
) -> Result<PathBuf, String> {
    if !staged.join("Contents").join("Info.plist").is_file() {
        return Err("the update is not a macOS application bundle".to_string());
    }
    if !staged
        .join("Contents")
        .join("MacOS")
        .join(expected_executable)
        .is_file()
    {
        return Err(format!(
            "the update does not contain {}",
            expected_executable.to_string_lossy()
        ));
    }
    fs::create_dir_all(backup_dir)
        .map_err(|error| format!("could not create {}: {error}", backup_dir.display()))?;
    let backup = backup_dir.join(format!("app-{stamp}.app"));
    if let Err(error) = ditto(bundle, &backup) {
        // A half-copied backup must not look like a rollback target.
        let _ = fs::remove_dir_all(&backup);
        return Err(error);
    }
    let parent = bundle
        .parent()
        .ok_or_else(|| "the application bundle has no parent directory".to_string())?;
    let staged_tmp = parent.join(format!(".snb-update-{stamp}.app"));
    let previous = parent.join(format!(".snb-update-previous-{stamp}.app"));
    if let Err(error) = ditto(staged, &staged_tmp) {
        let _ = fs::remove_dir_all(&staged_tmp);
        return Err(format!("the new launcher could not be copied into place: {error}"));
    }
    if let Err(error) = fs::rename(bundle, &previous) {
        // Never leave the new copy behind in the install directory.
        let _ = fs::remove_dir_all(&staged_tmp);
        return Err(format!(
            "the current launcher could not be moved aside: {error}"
        ));
    }
    if let Err(error) = fs::rename(&staged_tmp, bundle) {
        let _ = fs::rename(&previous, bundle);
        let _ = fs::remove_dir_all(&staged_tmp);
        return Err(format!(
            "the new launcher could not be moved into place: {error}"
        ));
    }
    let _ = fs::remove_dir_all(&previous);
    Ok(backup)
}

/// Restores a bundle copied by [`install_bundle`].
pub fn restore_bundle(backup: &Path, bundle: &Path) -> Result<(), String> {
    if !backup.is_dir() {
        return Err(format!("no backup at {}", backup.display()));
    }
    if bundle.exists() {
        fs::remove_dir_all(bundle)
            .map_err(|error| format!("could not remove the failed launcher: {error}"))?;
    }
    ditto(backup, bundle)
}

/// When the bundle cannot be replaced (for example `/Applications` is not
/// writable for this account), open the disk image so the player can drag
/// the launcher into place manually.
fn offer_manual_install(installer: &Path) {
    // The verified download keeps a `.verified` suffix, and macOS decides
    // how to open a file from its extension. Restore the original name in
    // the temporary folder before handing it to Finder.
    let mut target = installer.to_path_buf();
    if let Some(name) = installer.file_name().and_then(|name| name.to_str()) {
        if let Some(original) = name.strip_suffix(".verified") {
            let copy = std::env::temp_dir().join(original);
            // Replace the previous copy instead of leaking one 50 MB disk
            // image every time a player retries a failed update.
            let _ = fs::remove_file(&copy);
            if fs::copy(installer, &copy).is_ok() {
                target = copy;
            }
        }
    }
    let _ = Command::new("/usr/bin/open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Entry point for the macOS helper. A launcher outside an `.app` bundle
/// cannot be swapped safely, so the installer path is refused instead.
pub fn update(args: &Args) -> ! {
    match app_bundle_for_executable(&args.app_exe) {
        Some(bundle) => install(args, &bundle),
        None => {
            log(
                &args.log_path,
                "the launcher is not running from an application bundle; refusing to run the installer",
            );
            let _ = launch_app(args);
            std::process::exit(7);
        }
    }
}

/// Removes bundle debris left by an interrupted swap. This helper is the only
/// process that moves bundles, so anything with the staging prefix at the
/// start of an update is safe to delete.
pub(crate) fn remove_swap_leftovers(bundle: &Path) {
    let Some(parent) = bundle.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(".snb-update-") && name.ends_with(".app") {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Replaces the running bundle, relaunches it and rolls back when the new
/// build does not report UI health. Always exits.
pub fn install(args: &Args, bundle: &Path) -> ! {
    let staging = std::env::temp_dir().join(format!(
        "snb-macos-update-{}-{}",
        std::process::id(),
        now_secs()
    ));
    let expected = args
        .app_exe
        .file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_default();
    log(&args.log_path, &format!("replacing {}", bundle.display()));
    remove_swap_leftovers(bundle);
    let staged = match stage(&args.installer, &staging) {
        Ok(staged) => staged,
        Err(error) => fail(
            args,
            &staging,
            3,
            &format!("macOS update could not be staged: {error}"),
        ),
    };
    let backup = match install_bundle(bundle, &staged, &args.backup_dir, &expected) {
        Ok(backup) => backup,
        Err(error) => fail(args, &staging, 4, &format!("macOS update failed: {error}")),
    };
    let _ = fs::remove_dir_all(&staging);
    if let Err(error) = launch_app(args) {
        log(&args.log_path, &format!("{error}; rolling back"));
        let _ = restore_bundle(&backup, bundle);
        let _ = launch_app(args);
        std::process::exit(5);
    }
    if wait_for_health(args) {
        log(
            &args.log_path,
            &format!(
                "new launcher {} passed its health check",
                args.expected_version
            ),
        );
        let _ = fs::remove_file(&args.installer);
        prune_backups(&args.backup_dir, 2);
        std::process::exit(0);
    }
    log(
        &args.log_path,
        "new launcher did not report UI health in time; rolling back",
    );
    let _ = restore_bundle(&backup, bundle);
    let _ = launch_app(args);
    std::process::exit(6);
}

/// Reports a failed update, cleans the staging folder, offers the disk image
/// for a manual install and restores the old launcher. Always exits.
fn fail(args: &Args, staging: &Path, code: i32, message: &str) -> ! {
    log(&args.log_path, message);
    let _ = fs::remove_dir_all(staging);
    offer_manual_install(&args.installer);
    let _ = launch_app(args);
    std::process::exit(code);
}
