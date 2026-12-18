//! In-place self-update for the Linux AppImage distribution.
//!
//! An AppImage runs from a read-only mount of a single file, so there is no
//! installer to run and the mount directory must never be modified. The helper
//! replaces the `.AppImage` file itself, starts the new file and restores the
//! previous bytes when the new launcher does not report UI health.
//!
//! The module is compiled on every host so the normal test run checks the swap
//! and rollback logic; only Linux calls it.

use super::*;

/// True for a Linux update package. The launcher stages verified downloads
/// with an extra `.verified` suffix, which is ignored here.
pub fn is_appimage_artifact(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    let name = lower.strip_suffix(".verified").unwrap_or(&lower);
    name.ends_with(".appimage")
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// `rename` replaces an existing file on Unix. Tests run on Windows too, where
/// the target must be removed first.
fn replace_file(source: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    if target.exists() {
        fs::remove_file(target)?;
    }
    fs::rename(source, target)
}

/// Copies the verified installer next to the current AppImage and swaps it in
/// with renames. Returns the backup copy of the previous AppImage.
pub fn install_appimage(
    app_image: &Path,
    installer: &Path,
    backup_dir: &Path,
) -> Result<PathBuf, String> {
    let stamp = format!("{}-{}", now_secs(), std::process::id());
    install_appimage_with_stamp(app_image, installer, backup_dir, &stamp)
}

/// [`install_appimage`] with a caller-chosen stamp, so tests can occupy the
/// paths the swap renames through and exercise the failure branches.
pub(crate) fn install_appimage_with_stamp(
    app_image: &Path,
    installer: &Path,
    backup_dir: &Path,
    stamp: &str,
) -> Result<PathBuf, String> {
    if !app_image.is_file() {
        return Err(format!(
            "the current AppImage does not exist: {}",
            app_image.display()
        ));
    }
    let installer_name = installer
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !is_appimage_artifact(installer_name) {
        return Err(format!(
            "unsupported Linux update artifact: {installer_name}"
        ));
    }
    if !installer.is_file() {
        return Err(format!("the update file is missing: {}", installer.display()));
    }
    let parent = app_image
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| "the AppImage has no parent directory".to_string())?;
    let file_name = app_image
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "the AppImage has an invalid file name".to_string())?;
    fs::create_dir_all(backup_dir)
        .map_err(|error| format!("could not create {}: {error}", backup_dir.display()))?;
    let backup = backup_dir.join(format!("app-{stamp}.AppImage"));
    if let Err(error) = fs::copy(app_image, &backup) {
        let _ = fs::remove_file(&backup);
        return Err(format!("could not back up the current AppImage: {error}"));
    }
    let staged = parent.join(format!(".{file_name}.snb-update-{stamp}.tmp"));
    let previous = parent.join(format!(".{file_name}.snb-update-previous-{stamp}.tmp"));
    let prepared = fs::copy(installer, &staged).and_then(|_| make_executable(&staged));
    if let Err(error) = prepared {
        let _ = fs::remove_file(&staged);
        let _ = fs::remove_file(&backup);
        return Err(format!(
            "the new AppImage could not be copied into place: {error}"
        ));
    }
    if let Err(error) = fs::rename(app_image, &previous) {
        let _ = fs::remove_file(&staged);
        let _ = fs::remove_file(&backup);
        return Err(format!(
            "the current AppImage could not be moved aside: {error}"
        ));
    }
    if let Err(error) = fs::rename(&staged, app_image) {
        let _ = fs::rename(&previous, app_image);
        let _ = fs::remove_file(&staged);
        let _ = fs::remove_file(&backup);
        return Err(format!(
            "the new AppImage could not be moved into place: {error}"
        ));
    }
    let _ = fs::remove_file(&previous);
    Ok(backup)
}

/// Restores the previous AppImage after a failed launch or health check.
pub fn restore_appimage(backup: &Path, app_image: &Path) -> Result<(), String> {
    if !backup.is_file() {
        return Err(format!("no backup at {}", backup.display()));
    }
    let parent = app_image
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| "the AppImage has no parent directory".to_string())?;
    let file_name = app_image
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "the AppImage has an invalid file name".to_string())?;
    let restored = parent.join(format!(
        ".{file_name}.snb-restore-{}-{}.tmp",
        std::process::id(),
        now_secs()
    ));
    if let Err(error) = fs::copy(backup, &restored).and_then(|_| make_executable(&restored)) {
        let _ = fs::remove_file(&restored);
        return Err(format!("could not restore the previous AppImage: {error}"));
    }
    if let Err(error) = replace_file(&restored, app_image) {
        let _ = fs::remove_file(&restored);
        return Err(format!("could not restore the previous AppImage: {error}"));
    }
    Ok(())
}

/// Removes staging debris left by an interrupted swap.
pub(crate) fn remove_swap_leftovers(app_image: &Path) {
    let Some(parent) = app_image.parent() else {
        return;
    };
    let Some(name) = app_image.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let swap_prefix = format!(".{name}.snb-update-");
    let restore_prefix = format!(".{name}.snb-restore-");
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let entry_name = entry.file_name();
        let entry_name = entry_name.to_string_lossy();
        if (entry_name.starts_with(&swap_prefix) || entry_name.starts_with(&restore_prefix))
            && entry_name.ends_with(".tmp")
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn launch(app_image: &Path, run_id: Option<&str>) -> Result<std::process::Child, String> {
    let mut command = Command::new(app_image);
    if let Some(run_id) = run_id {
        command.arg(format!("--snb-update-run={run_id}"));
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("launcher could not start: {error}"))
}

/// Entry point for the Linux helper. The launcher passes the path of the
/// running AppImage; without it there is nothing safe to replace, so the
/// running launcher is restarted and the update is refused.
pub fn update(args: &Args) -> ! {
    let Some(app_image) = args.app_image.as_deref() else {
        log(
            &args.log_path,
            "no AppImage path was provided; refusing in-place update",
        );
        let _ = Command::new(&args.app_exe).spawn();
        std::process::exit(7);
    };
    log(
        &args.log_path,
        &format!("replacing {}", app_image.display()),
    );
    remove_swap_leftovers(app_image);
    let backup = match install_appimage(app_image, &args.installer, &args.backup_dir) {
        Ok(backup) => backup,
        Err(error) => {
            log(&args.log_path, &format!("AppImage update failed: {error}"));
            let _ = launch(app_image, None);
            std::process::exit(4);
        }
    };
    let mut child = match launch(app_image, Some(&args.run_id)) {
        Ok(child) => child,
        Err(error) => {
            log(&args.log_path, &format!("{error}; rolling back"));
            let _ = restore_appimage(&backup, app_image);
            let _ = launch(app_image, None);
            std::process::exit(5);
        }
    };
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
    let _ = child.kill();
    let _ = child.wait();
    if let Err(error) = restore_appimage(&backup, app_image) {
        log(&args.log_path, &format!("rollback failed: {error}"));
    }
    let _ = launch(app_image, None);
    std::process::exit(6);
}
