#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Args {
    installer: PathBuf,
    app_exe: PathBuf,
    // Only the Windows installer path replaces a directory tree; macOS swaps
    // the whole .app bundle and Linux replaces the AppImage file itself.
    #[cfg_attr(not(windows), allow(dead_code))]
    app_dir: PathBuf,
    data_dir: PathBuf,
    backup_dir: PathBuf,
    // Only Linux AppImage updates replace the AppImage file in place.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    app_image: Option<PathBuf>,
    run_id: String,
    expected_version: String,
    log_path: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut values = std::env::args().skip(1);
    let mut map = std::collections::HashMap::new();
    while let Some(flag) = values.next() {
        let key = flag.trim_start_matches("--").to_string();
        let Some(value) = values.next() else {
            return Err(format!("missing value for {flag}"));
        };
        map.insert(key, value);
    }
    let required = |key: &str| {
        map.get(key)
            .map(PathBuf::from)
            .ok_or_else(|| format!("missing --{key}"))
    };
    Ok(Args {
        installer: required("installer")?,
        app_exe: required("app-exe")?,
        app_dir: required("app-dir")?,
        data_dir: required("data-dir")?,
        backup_dir: required("backup-dir")?,
        app_image: map.get("app-image").map(PathBuf::from),
        run_id: map.get("run-id").cloned().ok_or("missing --run-id")?,
        expected_version: map
            .get("expected-version")
            .cloned()
            .ok_or("missing --expected-version")?,
        log_path: required("log")?,
    })
}

fn log(path: &Path, message: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(file, "[{stamp}] {message}");
    }
}

#[cfg(any(test, not(target_os = "macos")))]
fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let source = entry.path();
        let target = dst.join(entry.file_name());
        if source.is_dir() {
            copy_tree(&source, &target)?;
        } else if source.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn create_backup(args: &Args) -> Result<PathBuf, String> {
    let backup = args.backup_dir.join(format!(
        "app-{}-{}",
        args.expected_version,
        now_secs()
    ));
    if backup.exists() {
        let _ = fs::remove_dir_all(&backup);
    }
    copy_tree(&args.app_dir, &backup)
        .map_err(|error| format!("failed to back up current launcher: {error}"))?;
    log(
        &args.log_path,
        &format!("previous launcher backed up to {}", backup.display()),
    );
    Ok(backup)
}

#[cfg(windows)]
fn run_installer(args: &Args) -> Result<(), String> {
    let mut last_error = String::new();
    for attempt in 0..8 {
        let mut command = Command::new(&args.installer);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
            command.arg("/S");
        }
        #[cfg(not(windows))]
        {
            command.arg("--silent");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.status() {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => last_error = format!("installer exited with {status}"),
            Err(error) => last_error = format!("installer could not start: {error}"),
        }
        thread::sleep(Duration::from_millis(500 * (attempt + 1)));
    }
    Err(last_error)
}

fn health_ok(data_dir: &Path, run_id: &str, expected_version: &str) -> bool {
    let path = data_dir.join("update-health.json");
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    text.contains(run_id) && text.contains(expected_version)
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn launch_app(args: &Args) -> Result<(), String> {
    let _ = fs::remove_file(args.data_dir.join("update-health.json"));
    #[cfg(target_os = "macos")]
    if let Some(bundle) = macos::app_bundle_for_executable(&args.app_exe) {
        return macos::launch(&bundle, &args.run_id);
    }
    Command::new(&args.app_exe)
        .arg(format!("--snb-update-run={}", args.run_id))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("new launcher could not start: {error}"))
}

/// macOS updates replace the whole `.app` bundle instead of running an
/// installer, so they use their own stage/swap/rollback path.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos;

/// Linux AppImage updates replace the AppImage file in place.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod appimage;

#[cfg(windows)]
fn restore_backup(backup: &Path, app_dir: &Path) -> Result<(), String> {
    for entry in fs::read_dir(app_dir)
        .map_err(|error| format!("cannot read app dir: {error}"))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path == app_dir.join("snb-updater.exe") || path == app_dir.join("snb-updater") {
            continue;
        }
        if path.is_dir() {
            fs::remove_dir_all(&path).map_err(|error| error.to_string())?;
        } else {
            fs::remove_file(&path).map_err(|error| error.to_string())?;
        }
    }
    copy_tree(backup, app_dir).map_err(|error| format!("rollback copy failed: {error}"))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn relocate_out_of_install_dir() {
    if std::env::var("SNB_UPDATER_RELOCATED").is_ok() {
        return;
    }
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    let temp_dir = std::env::temp_dir().join(format!(
        "snb-updater-{}-{}",
        std::process::id(),
        now_secs()
    ));
    let name = if cfg!(windows) { "snb-updater.exe" } else { "snb-updater" };
    let relocated = temp_dir.join(name);
    if fs::create_dir_all(&temp_dir).is_err() || fs::copy(&current, &relocated).is_err() {
        return;
    }
    let child = Command::new(&relocated)
        .args(std::env::args().skip(1))
        .env("SNB_UPDATER_RELOCATED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if child.is_ok() {
        std::process::exit(0);
    }
}

fn main() {
    relocate_out_of_install_dir();
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("snb-updater: {error}");
            std::process::exit(2);
        }
    };
    log(&args.log_path, "updater helper started");
    thread::sleep(Duration::from_secs(2));

    #[cfg(target_os = "macos")]
    macos::update(&args);

    #[cfg(target_os = "linux")]
    {
        // A launcher launched from an extracted directory has no AppImage
        // file to replace safely. Refuse instead of touching the system.
        if args.app_image.is_none() {
            log(
                &args.log_path,
                "the launcher is not running from an AppImage; refusing in-place update",
            );
            let _ = Command::new(&args.app_exe).spawn();
            std::process::exit(7);
        }
        appimage::update(&args);
    }

    #[cfg(windows)]
    run_installer_flow(&args);
}

/// Waits up to two minutes for the relaunched launcher to report UI health.
fn wait_for_health(args: &Args) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(120) {
        if health_ok(&args.data_dir, &args.run_id, &args.expected_version) {
            return true;
        }
        thread::sleep(Duration::from_millis(500));
    }
    false
}

/// Keeps only the newest `keep` app backups. Each one is a full copy of the
/// launcher, so an unbounded directory grows by hundreds of megabytes per
/// release.
fn prune_backups(backup_dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(backup_dir) else {
        return;
    };
    let mut backups: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.starts_with("app-"))
                .unwrap_or(false)
        })
        .filter(|path| path.is_dir() || path.is_file())
        .filter_map(|path| {
            let modified = fs::metadata(&path).ok()?.modified().ok()?;
            Some((modified, path))
        })
        .collect();
    backups.sort_by_key(|(modified, _)| *modified);
    let excess = backups.len().saturating_sub(keep);
    for (_, path) in backups.into_iter().take(excess) {
        if path.is_dir() {
            let _ = fs::remove_dir_all(path);
        } else {
            let _ = fs::remove_file(path);
        }
    }
}

/// Windows runs the downloaded NSIS installer and restores a file-tree backup
/// when the new build does not start. Linux uses the AppImage path instead.
#[cfg(windows)]
fn run_installer_flow(args: &Args) -> ! {
    let backup = match create_backup(args) {
        Ok(backup) => backup,
        Err(error) => {
            log(&args.log_path, &error);
            std::process::exit(3);
        }
    };
    if let Err(error) = run_installer(args) {
        log(&args.log_path, &format!("install failed: {error}; rolling back"));
        let _ = restore_backup(&backup, &args.app_dir);
        let _ = Command::new(&args.app_exe).spawn();
        std::process::exit(4);
    }
    if let Err(error) = launch_app(args) {
        log(&args.log_path, &error);
        let _ = restore_backup(&backup, &args.app_dir);
        let _ = Command::new(&args.app_exe).spawn();
        std::process::exit(5);
    }
    if wait_for_health(args) {
        log(
            &args.log_path,
            &format!("new launcher {} passed its health check", args.expected_version),
        );
        // The installer is no longer needed. Keep the newest backups for an
        // emergency owner rollback, but do not grow forever.
        let _ = fs::remove_file(&args.installer);
        prune_backups(&args.backup_dir, 2);
        std::process::exit(0);
    }
    log(
        &args.log_path,
        "new launcher did not report UI health in time; rolling back",
    );
    let _ = restore_backup(&backup, &args.app_dir);
    let _ = Command::new(&args.app_exe).spawn();
    std::process::exit(6);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_a_directory_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        fs::write(dir.path().join("a/b/file.txt"), b"hello").unwrap();
        copy_tree(&dir.path().join("a"), &dir.path().join("copy")).unwrap();
        assert_eq!(fs::read(dir.path().join("copy/b/file.txt")).unwrap(), b"hello");
    }

    #[test]
    fn validates_health_marker() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("update-health.json"),
            br#"{"runId":"abc","version":"0.2.0"}"#,
        )
        .unwrap();
        assert!(health_ok(dir.path(), "abc", "0.2.0"));
        assert!(!health_ok(dir.path(), "different", "0.2.0"));
        assert!(!health_ok(dir.path(), "abc", "9.9.9"));
    }

    #[test]
    fn classifies_macos_update_artifacts() {
        assert_eq!(
            macos::artifact_kind("Sky-and-Beyond_0.4.0_universal.dmg"),
            Some("dmg")
        );
        assert_eq!(
            macos::artifact_kind("Sky-and-Beyond_0.4.0_universal.dmg.verified"),
            Some("dmg")
        );
        assert_eq!(macos::artifact_kind("Sky-and-Beyond.app.tar.gz"), None);
        assert_eq!(macos::artifact_kind("setup.exe"), None);
        assert_eq!(macos::artifact_kind("setup.exe.verified"), None);
    }

    #[test]
    fn locates_the_macos_bundle_for_a_binary_path() {
        assert_eq!(
            macos::app_bundle_for_executable(Path::new(
                "/Applications/Sky & Beyond.app/Contents/MacOS/sky-and-beyond"
            )),
            Some(PathBuf::from("/Applications/Sky & Beyond.app"))
        );
        assert_eq!(
            macos::app_bundle_for_executable(Path::new("/usr/bin/java")),
            None
        );
        assert_eq!(
            macos::app_bundle_for_executable(Path::new(
                "/Applications/Sky & Beyond.app/Contents/MacOS/helpers/binary"
            )),
            None
        );
    }

    #[test]
    fn finds_the_bundle_inside_a_mounted_image() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Sky & Beyond.app/Contents/MacOS")).unwrap();
        fs::create_dir_all(dir.path().join("Applications")).unwrap();
        assert_eq!(
            macos::app_in_dir(dir.path())
                .and_then(|path| path.file_name().map(|name| name.to_string_lossy().to_string())),
            Some("Sky & Beyond.app".to_string())
        );
    }

    #[test]
    fn refuses_an_update_that_lacks_the_launcher_binary() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged.app");
        fs::create_dir_all(staged.join("Contents/MacOS")).unwrap();
        fs::write(staged.join("Contents/Info.plist"), b"plist").unwrap();
        let error = macos::install_bundle(
            Path::new("/Applications/Sky & Beyond.app"),
            &staged,
            dir.path(),
            std::ffi::OsStr::new("sky-and-beyond"),
        )
        .unwrap_err();
        assert!(error.contains("sky-and-beyond"));
    }

    #[test]
    fn removes_interrupted_swap_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Sky & Beyond.app");
        fs::create_dir_all(&bundle).unwrap();
        let leftover = dir.path().join(".snb-update-123-4.app");
        fs::create_dir_all(&leftover).unwrap();
        let previous = dir.path().join(".snb-update-previous-123-4.app");
        fs::create_dir_all(&previous).unwrap();
        let unrelated = dir.path().join("Other.app");
        fs::create_dir_all(&unrelated).unwrap();
        macos::remove_swap_leftovers(&bundle);
        assert!(!leftover.exists());
        assert!(!previous.exists());
        assert!(bundle.exists());
        assert!(unrelated.exists());
    }

    #[test]
    fn swaps_a_bundle_and_restores_the_previous_copy() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Applications");
        let backup_dir = dir.path().join("backups");
        let bundle = install.join("Sky & Beyond.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join("Contents/MacOS/sky-and-beyond"), b"old").unwrap();

        let staged = dir.path().join("staged.app");
        fs::create_dir_all(staged.join("Contents/MacOS")).unwrap();
        fs::write(staged.join("Contents/Info.plist"), b"plist").unwrap();
        fs::write(staged.join("Contents/MacOS/sky-and-beyond"), b"new").unwrap();

        let backup = macos::install_bundle(
            &bundle,
            &staged,
            &backup_dir,
            std::ffi::OsStr::new("sky-and-beyond"),
        )
        .unwrap();

        assert_eq!(
            fs::read(bundle.join("Contents/MacOS/sky-and-beyond")).unwrap(),
            b"new"
        );
        assert_eq!(
            fs::read(backup.join("Contents/MacOS/sky-and-beyond")).unwrap(),
            b"old"
        );
        let leftovers: Vec<String> = fs::read_dir(&install)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with(".snb-update-"))
            .collect();
        assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");

        macos::restore_bundle(&backup, &bundle).unwrap();
        assert_eq!(
            fs::read(bundle.join("Contents/MacOS/sky-and-beyond")).unwrap(),
            b"old"
        );
    }

    #[test]
    fn keeps_the_bundle_when_the_swap_cannot_start() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Applications");
        let bundle = install.join("Sky & Beyond.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join("Contents/MacOS/sky-and-beyond"), b"old").unwrap();
        let staged = dir.path().join("staged.app");
        fs::create_dir_all(staged.join("Contents/MacOS")).unwrap();
        fs::write(staged.join("Contents/Info.plist"), b"plist").unwrap();
        fs::write(staged.join("Contents/MacOS/sky-and-beyond"), b"new").unwrap();
        // Occupy the path the current bundle is moved to, which is what happens
        // when another process holds the bundle open.
        let occupied = install.join(".snb-update-previous-locked.app");
        fs::create_dir_all(occupied.join("busy")).unwrap();
        fs::write(occupied.join("busy/file"), b"x").unwrap();

        let error = macos::install_bundle_with_stamp(
            &bundle,
            &staged,
            &dir.path().join("backups"),
            std::ffi::OsStr::new("sky-and-beyond"),
            "locked",
        )
        .unwrap_err();

        assert!(error.contains("moved aside"), "unexpected error: {error}");
        assert_eq!(
            fs::read(bundle.join("Contents/MacOS/sky-and-beyond")).unwrap(),
            b"old"
        );
        assert!(
            !install.join(".snb-update-locked.app").exists(),
            "the staged copy must not be left in the install directory"
        );
    }

    #[test]
    fn prunes_old_launcher_backups() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..4 {
            let backup = dir.path().join(format!("app-{index}"));
            fs::create_dir_all(&backup).unwrap();
            fs::write(backup.join("launcher"), b"x").unwrap();
            thread::sleep(Duration::from_millis(20));
        }
        fs::write(dir.path().join("unrelated.txt"), b"keep me").unwrap();
        prune_backups(dir.path(), 2);
        let mut left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec![
                "app-2".to_string(),
                "app-3".to_string(),
                "unrelated.txt".to_string()
            ]
        );
    }

    #[test]
    fn prunes_old_appimage_file_backups() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..4 {
            let backup = dir.path().join(format!("app-{index}.AppImage"));
            fs::write(&backup, b"x").unwrap();
            thread::sleep(Duration::from_millis(20));
        }
        prune_backups(dir.path(), 2);
        let mut left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec![
                "app-2.AppImage".to_string(),
                "app-3.AppImage".to_string()
            ]
        );
    }

    #[test]
    fn accepts_only_appimage_update_artifacts_for_linux() {
        assert!(appimage::is_appimage_artifact(
            "Sky-and-Beyond_0.4.0_amd64.AppImage"
        ));
        assert!(appimage::is_appimage_artifact(
            "Sky-and-Beyond_0.4.0_amd64.AppImage.verified"
        ));
        assert!(appimage::is_appimage_artifact("launcher.appimage"));
        assert!(!appimage::is_appimage_artifact("launcher.deb"));
        assert!(!appimage::is_appimage_artifact("setup.exe"));
        assert!(!appimage::is_appimage_artifact("Sky-and-Beyond.app.tar.gz"));
    }

    #[test]
    fn swaps_an_appimage_and_restores_the_previous_copy() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Applications");
        let backup_dir = dir.path().join("backups");
        fs::create_dir_all(&install).unwrap();
        let app_image = install.join("Sky-and-Beyond.AppImage");
        fs::write(&app_image, b"old launcher").unwrap();
        let installer = dir
            .path()
            .join("Sky-and-Beyond_0.4.0_amd64.AppImage.verified");
        fs::write(&installer, b"new launcher").unwrap();

        let backup =
            appimage::install_appimage_with_stamp(&app_image, &installer, &backup_dir, "test")
                .unwrap();

        assert_eq!(fs::read(&app_image).unwrap(), b"new launcher");
        assert_eq!(fs::read(&backup).unwrap(), b"old launcher");
        assert_eq!(
            backup.file_name().and_then(|name| name.to_str()),
            Some("app-test.AppImage")
        );
        let leftovers: Vec<String> = fs::read_dir(&install)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");

        appimage::restore_appimage(&backup, &app_image).unwrap();
        assert_eq!(fs::read(&app_image).unwrap(), b"old launcher");
        let leftovers: Vec<String> = fs::read_dir(&install)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "leftovers after restore: {leftovers:?}");
    }

    #[test]
    fn keeps_the_appimage_when_the_swap_cannot_move_it_aside() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Applications");
        let backup_dir = dir.path().join("backups");
        fs::create_dir_all(&install).unwrap();
        let app_image = install.join("Sky-and-Beyond.AppImage");
        fs::write(&app_image, b"old launcher").unwrap();
        let installer = dir
            .path()
            .join("Sky-and-Beyond_0.4.0_amd64.AppImage.verified");
        fs::write(&installer, b"new launcher").unwrap();
        let occupied = install.join(".Sky-and-Beyond.AppImage.snb-update-previous-locked.tmp");
        fs::create_dir_all(&occupied).unwrap();
        fs::write(occupied.join("busy"), b"x").unwrap();

        let error = appimage::install_appimage_with_stamp(
            &app_image,
            &installer,
            &backup_dir,
            "locked",
        )
        .unwrap_err();

        assert!(error.contains("moved aside"), "unexpected error: {error}");
        assert_eq!(fs::read(&app_image).unwrap(), b"old launcher");
        assert!(
            !install
                .join(".Sky-and-Beyond.AppImage.snb-update-locked.tmp")
                .exists(),
            "the staged copy must not be left in the install directory"
        );
        assert!(
            !backup_dir.join("app-locked.AppImage").exists(),
            "the failed swap must not leave a backup behind"
        );
    }

    #[test]
    fn refuses_a_non_appimage_update_package() {
        let dir = tempfile::tempdir().unwrap();
        let app_image = dir.path().join("Sky-and-Beyond.AppImage");
        fs::write(&app_image, b"old launcher").unwrap();
        let installer = dir.path().join("Sky-and-Beyond_0.4.0_amd64.deb");
        fs::write(&installer, b"debian package").unwrap();

        let error = appimage::install_appimage_with_stamp(
            &app_image,
            &installer,
            &dir.path().join("backups"),
            "deb",
        )
        .unwrap_err();

        assert!(error.contains("unsupported"), "unexpected error: {error}");
        assert_eq!(fs::read(&app_image).unwrap(), b"old launcher");
    }

    #[test]
    fn removes_interrupted_appimage_swap_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let app_image = dir.path().join("Sky-and-Beyond.AppImage");
        fs::write(&app_image, b"launcher").unwrap();
        let staged = dir.path().join(".Sky-and-Beyond.AppImage.snb-update-1-1.tmp");
        let previous = dir.path().join(".Sky-and-Beyond.AppImage.snb-update-previous-1-1.tmp");
        let unrelated = dir.path().join(".other.tmp");
        fs::write(&staged, b"x").unwrap();
        fs::write(&previous, b"x").unwrap();
        fs::write(&unrelated, b"x").unwrap();

        appimage::remove_swap_leftovers(&app_image);

        assert!(!staged.exists());
        assert!(!previous.exists());
        assert!(unrelated.exists());
        assert!(app_image.exists());
    }
}
