//! "Update now": loads the file for this kind of installation through the daemon, checks it against the
//! signed list ([`crate::updater`]), and exchanges Downdeck for it. Until the last step the version that
//! runs stays as it is.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dm_protocol::error::ErrorCode;
use dm_protocol::v1::{
    CancelRequest, ChecksumAlgo, ChecksumSpec, DownloadDetail, DownloadState, EnqueueRequest,
    PriorityMode, SchemeOptions,
};
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Runtime};

use crate::commands::{CommandError, with_client};
use crate::daemon::Supervisor;
use crate::state::AppState;
use crate::updater::{
    LATEST_MANIFEST_URL, LATEST_SIG_URL, PINNED_RELEASE_PREFIX, UpdaterError,
    release_minisign_pubkey, verify_manifest_and_extract_artifact,
};
use crate::{lifecycle, validate};

/// Marks the downloads of this module. No window opens for them, and no message comes.
const TAG: &str = "updater";
/// Inside the data of Downdeck, which only the user can write to.
const FOLDER: &str = "updates";
const MAX_LIST_BYTES: u64 = 1024 * 1024;
const LIST_TIME: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// The update gives up when nothing has arrived for so long.
const STANDS_STILL: Duration = Duration::from_secs(600);
/// So many questions to the background program may fail one after the other.
const MAX_FAILED_LOOKS: u32 = 20;
/// So long the window shows that Downdeck starts again.
const LAST_WORDS: Duration = Duration::from_millis(1_500);

const RESTARTS: &str = "The new version is ready. Downdeck closes and starts again.";
const NEWEST: &str = "This is the newest version.";
const NO_FILE: &str = "The release has no update for this computer.";
#[cfg(target_os = "macos")]
const BY_HAND: &str = "macOS lets only you replace Downdeck. Quit it, then drag the new one onto \
                       Applications in the window that has opened.";

/// How Downdeck came onto this computer. The new version has to come the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
enum Kind {
    Exe,
    Msi,
    /// The folder `Downdeck.app`.
    App(PathBuf),
    /// The file that the user starts.
    AppImage(PathBuf),
    Deb,
    Rpm,
}

impl Kind {
    fn of_this_program(portable: bool) -> Option<Self> {
        if portable {
            return None;
        }
        let program = std::env::current_exe().ok()?;
        let app_image = std::env::var_os("APPIMAGE").map(PathBuf::from);
        Self::of(&tauri::utils::platform::bundle_type()?, &program, app_image)
    }

    fn of(bundle: &BundleType, program: &Path, app_image: Option<PathBuf>) -> Option<Self> {
        match bundle {
            BundleType::Nsis => Some(Self::Exe),
            BundleType::Msi => Some(Self::Msi),
            BundleType::Deb => Some(Self::Deb),
            BundleType::Rpm => Some(Self::Rpm),
            BundleType::AppImage => app_image.map(Self::AppImage),
            BundleType::App => {
                let folder = program.ancestors().nth(3)?;
                let is_app = program.parent()?.ends_with("Contents/MacOS")
                    && folder.extension().is_some_and(|ending| ending == "app");
                is_app.then(|| Self::App(folder.to_owned()))
            }
            _ => None,
        }
    }

    /// The name of the file in the signed list. Those without an ending are from version 0.3.0.
    fn key(&self) -> String {
        let ending = match self {
            Self::Exe | Self::App(_) | Self::Deb => "",
            Self::Msi => "-msi",
            Self::AppImage(_) => "-appimage",
            Self::Rpm => "-rpm",
        };
        let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
        format!("{system}-{processor}{ending}")
    }

    /// The installer ends the daemon at once. Elsewhere the new version replaces it when it is idle.
    fn ends_the_daemon(&self) -> bool {
        matches!(self, Self::Exe | Self::Msi)
    }
}

/// Whether this installation can exchange itself. Without the key in the build, nothing can be checked.
#[must_use]
pub fn is_possible(portable: bool) -> bool {
    release_minisign_pubkey().is_some() && Kind::of_this_program(portable).is_some()
}

/// Deletes what is left of an update.
pub fn tidy(data: &Path) {
    let _ = std::fs::remove_dir_all(data.join(FOLDER));
}

fn failed(message: impl Into<String>) -> CommandError {
    CommandError::Validation {
        message: message.into(),
    }
}

/// One update at a time, also when the window was closed and opened again meanwhile.
struct Turn;

static RUNS: AtomicBool = AtomicBool::new(false);

impl Turn {
    fn take() -> Option<Self> {
        // Not `then_some`: it would make a second turn first, and its end would end the running one.
        if RUNS.swap(true, Ordering::SeqCst) {
            None
        } else {
            Some(Self)
        }
    }
}

/// Whether this is a file of an update and not something that the user wants to have.
#[must_use]
pub fn is_own(download: &DownloadDetail) -> bool {
    download.tags.iter().any(|tag| tag == TAG)
}

#[must_use]
pub fn runs() -> bool {
    RUNS.load(Ordering::SeqCst)
}

impl Drop for Turn {
    fn drop(&mut self) {
        RUNS.store(false, Ordering::SeqCst);
    }
}

/// Installs the newest version, and returns what the user has to know.
///
/// # Errors
/// A text for the user. The version that runs is still there.
pub async fn install<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
) -> Result<&'static str, CommandError> {
    let kind = Kind::of_this_program(state.portable.portable);
    let (Some(kind), Some(pubkey)) = (kind, release_minisign_pubkey()) else {
        return Err(failed("This version cannot update itself."));
    };
    let _turn = Turn::take().ok_or_else(|| failed("The update is running already."))?;
    let sup = &state.supervisor;
    if kind.ends_the_daemon() {
        let health = with_client(sup, |c| async move { c.health().await }).await?;
        if health.can_restart == Some(false) {
            return Err(failed(
                "A running download would have to begin again. Update when it is done.",
            ));
        }
    }

    let folder =
        new_folder(sup.data_root()).map_err(|_| failed("There is no place to save the update."))?;
    let list = load_list(sup, &folder, LATEST_MANIFEST_URL, "latest.json").await?;
    let signature = load_list(sup, &folder, LATEST_SIG_URL, "latest.json.minisig").await?;
    let signature = String::from_utf8_lossy(&signature);
    let seen = state.ui.newest_version_seen();
    let found = verify_manifest_and_extract_artifact(
        &list,
        &signature,
        pubkey,
        env!("CARGO_PKG_VERSION"),
        seen.as_deref(),
        &kind.key(),
        PINNED_RELEASE_PREFIX,
    );
    let (list, file) = match found {
        Ok(found) => found,
        Err(UpdaterError::DowngradeOrEqual { .. }) => return Ok(NEWEST),
        Err(UpdaterError::MissingPlatform(_)) => return Err(failed(NO_FILE)),
        Err(error) => {
            eprintln!("downdeck-desktop: update refused: {error}");
            return Err(failed(
                "The list of the new version could not be trusted. Nothing was changed.",
            ));
        }
    };
    state.ui.note_version(&list.version);

    let wanted = Wanted {
        title: format!("Downdeck {}", list.version),
        name: file_name(&file.url)?,
        url: file.url,
        sha256: Some(file.sha256.clone()),
        patience: None,
    };
    let path = load(sup, &folder, wanted).await?;
    let kept = kind.clone();
    let what_next = tauri::async_runtime::spawn_blocking(move || {
        // The last look before the file is used.
        if dm_platform::sha256_of_file(&path).ok() != Some(file.sha256) {
            return Err("The file of the new version is damaged. Nothing was changed.".to_owned());
        }
        exchange(&kept, &path)
    })
    .await
    .map_err(|_| failed("The update did not work."))?
    .map_err(failed)?;

    if what_next == RESTARTS {
        let app = app.clone();
        let stop_daemon = kind == Kind::Msi;
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(LAST_WORDS).await;
            lifecycle::quit(&app, stop_daemon);
        });
    }
    Ok(what_next)
}

fn new_folder(data: &Path) -> std::io::Result<PathBuf> {
    let folder = data.join(FOLDER);
    tidy(data);
    #[cfg(unix)]
    dm_platform::create_private_dir(&folder).map_err(std::io::Error::other)?;
    // The data of the user on Windows is for nobody else anyway.
    #[cfg(not(unix))]
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

fn file_name(url: &str) -> Result<String, CommandError> {
    let name = url.rsplit('/').next().unwrap_or_default();
    Ok(validate::validate_filename(name)?)
}

struct Wanted {
    url: String,
    title: String,
    name: String,
    sha256: Option<String>,
    /// `None`: as long as it takes. The download is in the list, where the user can stop it.
    patience: Option<Duration>,
}

async fn load_list(
    sup: &Supervisor,
    folder: &Path,
    url: &str,
    name: &str,
) -> Result<Vec<u8>, CommandError> {
    let wanted = Wanted {
        url: url.to_owned(),
        title: "Downdeck update".to_owned(),
        name: name.to_owned(),
        sha256: None,
        patience: Some(LIST_TIME),
    };
    let path = load(sup, folder, wanted).await?;
    let size = std::fs::metadata(&path).map_or(u64::MAX, |file| file.len());
    if size > MAX_LIST_BYTES {
        return Err(failed("The list of the new version is too long."));
    }
    std::fs::read(&path).map_err(|_| failed("The list of the new version could not be read."))
}

/// Loads a file like every other download, and takes it out of the list again.
async fn load(sup: &Supervisor, folder: &Path, wanted: Wanted) -> Result<PathBuf, CommandError> {
    let request = EnqueueRequest {
        url: wanted.url,
        referrer_url: None,
        source_title: Some(wanted.title),
        headers: std::collections::BTreeMap::new(),
        dest_dir: Some(folder.to_string_lossy().into_owned()),
        filename: Some(wanted.name),
        priority_mode: PriorityMode::NormalSegmented,
        expected_checksum: wanted.sha256.map(|hex| ChecksumSpec {
            algo: ChecksumAlgo::Sha256,
            hex,
        }),
        proxy: None,
        max_conns: None,
        max_bps: None,
        allow_private_network: false,
        start_paused: false,
        tags: vec![TAG.to_owned()],
        notes: None,
        allowed_hosts: None,
        idempotency_key: None,
        scheme: SchemeOptions::default(),
    };
    let id = with_client(sup, |c| async move { c.enqueue(&request).await })
        .await?
        .id;
    let started = Instant::now();
    let (mut last_bytes, mut moved_at, mut failed_looks) = (0, Instant::now(), 0);
    let result = loop {
        let looked = with_client(sup, |c| {
            let id = id.clone();
            async move { c.get_download(&id).await }
        })
        .await;
        let found = match looked {
            Ok(detail) => detail.summary,
            Err(error) if failed_looks >= MAX_FAILED_LOOKS => break Err(error),
            Err(_) => {
                failed_looks += 1;
                tokio::time::sleep(LOOK_EVERY).await;
                continue;
            }
        };
        failed_looks = 0;
        if found.downloaded_bytes != last_bytes {
            last_bytes = found.downloaded_bytes;
            moved_at = Instant::now();
        }
        match found.state {
            DownloadState::Completed => {
                break found
                    .final_path
                    .map(PathBuf::from)
                    .ok_or_else(|| failed("The update could not be loaded."));
            }
            DownloadState::Cancelled => break Err(failed("The update was cancelled.")),
            DownloadState::Failed if found.error_code == Some(ErrorCode::NotFound) => {
                break Err(failed(NO_FILE));
            }
            DownloadState::Failed => {
                break Err(failed(
                    "The update could not be loaded. Try it again later.",
                ));
            }
            DownloadState::AwaitingRefresh => {
                break Err(failed(
                    "The update could not be loaded. Try it again later.",
                ));
            }
            DownloadState::Queued
                if found.error_code.is_none()
                    && wanted.patience.is_some_and(|time| started.elapsed() > time) =>
            {
                break Err(failed(
                    "Other downloads run now. Update when one of them is done, or pause one.",
                ));
            }
            _ if moved_at.elapsed() > STANDS_STILL => {
                break Err(failed(
                    "Nothing of the update has arrived for ten minutes. Try it again later.",
                ));
            }
            _ if wanted.patience.is_some_and(|time| started.elapsed() > time) => {
                break Err(failed("GitHub does not answer. Try it again later."));
            }
            _ => tokio::time::sleep(LOOK_EVERY).await,
        }
    };
    let failed = result.is_err();
    let _ = with_client(sup, |c| async move {
        if failed {
            let request = CancelRequest {
                delete_partial: true,
            };
            let _ = c.cancel(&id, request).await;
        }
        c.delete_download(&id, failed).await
    })
    .await;
    result
}

/// Runs a program of the system without a window and without input.
#[cfg_attr(windows, allow(dead_code))]
fn run<S: AsRef<std::ffi::OsStr>>(program: &str, args: &[S]) -> std::io::Result<Output> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        let problem = String::from_utf8_lossy(&output.stderr);
        eprintln!("downdeck-desktop: {program}: {}", problem.trim());
    }
    Ok(output)
}

/// Starts a program as soon as this one has ended, because only one Downdeck can run at a time.
#[cfg(unix)]
fn start_after_this(program: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    use std::os::unix::process::CommandExt as _;
    const WAIT: &str = "n=0; while [ $n -lt 300 ] && kill -0 \"$0\" 2>/dev/null; do n=$((n+1)); \
                        sleep 0.2; done; exec \"$@\"";
    Command::new("/bin/sh")
        .args(["-c", WAIT, &std::process::id().to_string()])
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
        .map_err(|_| "The new version is installed. Start Downdeck again.".to_owned())
}

#[cfg(windows)]
fn exchange(kind: &Kind, file: &Path) -> Result<&'static str, String> {
    let mut command = if *kind == Kind::Msi {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut command = Command::new(Path::new(&system).join("System32").join("msiexec.exe"));
        command.arg("/i").arg(file);
        command.args(["/passive", "/norestart", "AUTOLAUNCHAPP=True"]);
        command
    } else {
        let mut command = Command::new(file);
        // Without questions, start Downdeck again, keep the entries in the system.
        command.args(["/P", "/R", "/UPDATE"]);
        command
    };
    command
        .stdin(Stdio::null())
        .spawn()
        .map(|_| RESTARTS)
        .map_err(|_| "The installer did not start. Nothing was changed.".to_owned())
}

#[cfg(target_os = "macos")]
fn exchange(kind: &Kind, file: &Path) -> Result<&'static str, String> {
    let Kind::App(app) = kind else {
        return Err("This version cannot update itself.".to_owned());
    };
    // The signature of the list stands for this file. With the mark of a download, macOS would not
    // start the new version.
    let _ = run(
        "/usr/bin/xattr",
        &[
            "-d".as_ref(),
            "com.apple.quarantine".as_ref(),
            file.as_os_str(),
        ],
    );
    if let Err(problem) = replace_app(file, app) {
        eprintln!("downdeck-desktop: the application was not replaced: {problem}");
        let opened = run("/usr/bin/open", &[file]).is_ok_and(|done| done.status.success());
        return if opened {
            Ok(BY_HAND)
        } else {
            Err("macOS did not allow the update. Nothing was changed.".to_owned())
        };
    }
    start_after_this(Path::new("/usr/bin/open"), &[app.as_os_str()])?;
    Ok(RESTARTS)
}

/// Copies the application out of the image beside the present one, and exchanges both in one step.
#[cfg(target_os = "macos")]
fn replace_app(image: &Path, app: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    let step = |program: &str, args: &[&OsStr]| match run(program, args) {
        Ok(done) if done.status.success() => Ok(()),
        _ => Err(format!("{program} failed")),
    };
    let volume = image.with_extension("volume");
    let beside = app.with_file_name(".Downdeck-update");
    let _ = std::fs::remove_dir_all(&beside);
    std::fs::create_dir(&beside).map_err(|error| error.to_string())?;
    let new = beside.join("Downdeck.app");
    let attach = [
        "attach",
        "-nobrowse",
        "-readonly",
        "-noautoopen",
        "-mountpoint",
    ];
    let mut args = attach.map(OsStr::new).to_vec();
    args.extend([volume.as_os_str(), image.as_os_str()]);
    let done = step("/usr/bin/hdiutil", &args).and_then(|()| {
        let from = volume.join("Downdeck.app");
        let copied = step(
            "/usr/bin/ditto",
            &["--noqtn".as_ref(), from.as_os_str(), new.as_os_str()],
        );
        let _ = step(
            "/usr/bin/hdiutil",
            &["detach".as_ref(), volume.as_os_str(), "-force".as_ref()],
        );
        copied?;
        // The seal is whole: nothing got lost on the way.
        step(
            "/usr/bin/codesign",
            &[
                "--verify".as_ref(),
                "--deep".as_ref(),
                "--strict".as_ref(),
                new.as_os_str(),
            ],
        )?;
        dm_platform::macos::exchange(&new, app).map_err(|error| error.to_string())
    });
    // The new version if something went wrong, the old one if not.
    let _ = std::fs::remove_dir_all(&beside);
    done
}

#[cfg(target_os = "linux")]
fn exchange(kind: &Kind, file: &Path) -> Result<&'static str, String> {
    let program = match kind {
        Kind::AppImage(present) => {
            replace_file(file, present)
                .map_err(|_| "The file of Downdeck could not be replaced. Nothing was changed.")?;
            present.clone()
        }
        // After the installation, the system calls the old file "deleted".
        Kind::Deb | Kind::Rpm => {
            let program = std::env::current_exe().map_err(|error| error.to_string())?;
            install_package(kind, file)?;
            program
        }
        _ => return Err("This version cannot update itself.".to_owned()),
    };
    start_after_this(&program, &[])?;
    Ok(RESTARTS)
}

/// Exchanges a program in one step. A program that runs goes on with the old file.
#[cfg(target_os = "linux")]
fn replace_file(new: &Path, present: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut name = std::ffi::OsString::from(".");
    name.push(present.file_name().unwrap_or_default());
    name.push(".new");
    let beside = present.with_file_name(name);
    let done = std::fs::copy(new, &beside)
        .and_then(|_| {
            std::fs::set_permissions(&beside, std::fs::Permissions::from_mode(0o755))?;
            std::fs::File::open(&beside)?.sync_all()
        })
        .and_then(|()| std::fs::rename(&beside, present));
    if done.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    done
}

/// The system asks for the password.
#[cfg(target_os = "linux")]
fn install_package(kind: &Kind, file: &Path) -> Result<(), String> {
    const PKEXEC: &str = "/usr/bin/pkexec";
    const APT: &str = "/usr/bin/apt-get";
    if !Path::new(PKEXEC).exists() {
        return Err(
            "This system cannot ask for your password here. Load the package from the page of the \
             release."
                .to_owned(),
        );
    }
    // `apt-get` also gets what a new version needs. `rpm` changes nothing when something is missing.
    let command: &[&str] = if *kind == Kind::Rpm {
        &["/usr/bin/rpm", "-U"]
    } else if Path::new(APT).exists() {
        &[APT, "install", "-y"]
    } else {
        &["/usr/bin/dpkg", "-i"]
    };
    let mut args: Vec<&std::ffi::OsStr> = command.iter().map(AsRef::as_ref).collect();
    args.push(file.as_os_str());
    let done = run(PKEXEC, &args).map_err(|error| error.to_string())?;
    match done.status.code() {
        Some(0) => Ok(()),
        Some(126 | 127) => Err("Without your password nothing was changed.".to_owned()),
        _ => Err(
            "The system did not install the package. Load it from the page of the release."
                .to_owned(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_version_comes_the_way_the_old_one_came() {
        let program = Path::new("/usr/bin/downdeck-desktop");
        let of = |bundle: BundleType| Kind::of(&bundle, program, None);
        let base = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        for (bundle, ending) in [
            (BundleType::Nsis, ""),
            (BundleType::Msi, "-msi"),
            (BundleType::Deb, ""),
            (BundleType::Rpm, "-rpm"),
        ] {
            let kind = of(bundle).expect("known");
            assert_eq!(kind.key(), format!("{base}{ending}"));
        }
        // Started without its own file, for example from an unpacked one.
        assert_eq!(of(BundleType::AppImage), None);
        let image = PathBuf::from("/home/me/Downdeck.AppImage");
        let kind = Kind::of(&BundleType::AppImage, program, Some(image.clone())).expect("known");
        assert_eq!(kind, Kind::AppImage(image));
        assert_eq!(kind.key(), format!("{base}-appimage"));
        // The portable version is a folder that the user has put somewhere.
        assert_eq!(Kind::of_this_program(true), None);
        assert!(!is_possible(true));
    }

    #[test]
    fn on_a_mac_only_an_application_can_be_exchanged() {
        let of = |program: &str| Kind::of(&BundleType::App, Path::new(program), None);
        assert_eq!(
            of("/Applications/Downdeck.app/Contents/MacOS/downdeck-desktop"),
            Some(Kind::App("/Applications/Downdeck.app".into()))
        );
        assert_eq!(of("/work/target/release/downdeck-desktop"), None);
        assert_eq!(of("/work/Contents/MacOS/downdeck-desktop"), None);
    }

    #[test]
    fn only_one_update_runs() {
        let first = Turn::take();
        assert!(first.is_some());
        // A refused one must not end the turn of the first.
        assert!(Turn::take().is_none() && Turn::take().is_none());
        drop(first);
        assert!(Turn::take().is_some());
    }

    #[test]
    fn the_name_of_the_file_is_a_plain_name() {
        let url = format!("{PINNED_RELEASE_PREFIX}download/v0.5.0/Downdeck_0.5.0_x64-setup.exe");
        assert_eq!(file_name(&url).unwrap(), "Downdeck_0.5.0_x64-setup.exe");
        assert!(file_name(PINNED_RELEASE_PREFIX).is_err());
    }

    #[test]
    fn the_folder_is_empty_for_each_update() {
        let data = tempfile::tempdir().unwrap();
        let folder = new_folder(data.path()).unwrap();
        std::fs::write(folder.join("old.exe"), "x").unwrap();
        assert_eq!(new_folder(data.path()).unwrap(), folder);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        tidy(data.path());
        assert!(!folder.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_is_exchanged_as_a_whole_or_not_at_all() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let (new, present) = (
            folder.path().join("new"),
            folder.path().join("My App.AppImage"),
        );
        std::fs::write(&present, "old").unwrap();
        assert!(replace_file(&new, &present).is_err());
        assert_eq!(std::fs::read(&present).unwrap(), b"old");
        std::fs::write(&new, "new").unwrap();
        replace_file(&new, &present).unwrap();
        assert_eq!(std::fs::read(&present).unwrap(), b"new");
        let mode = std::fs::metadata(&present).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn the_next_program_starts_when_the_process_has_ended() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("started");
        start_after_this(Path::new("/usr/bin/touch"), &[note.as_os_str()]).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        assert!(!note.exists(), "this process still runs");
    }
}
