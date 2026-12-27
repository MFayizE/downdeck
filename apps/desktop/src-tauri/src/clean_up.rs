//! What the Windows uninstaller cannot do itself: it runs this program once more, before it deletes it.
//! Then no browser and no link leads to a program that is gone. With the tick for the data, the list,
//! the settings and the saved logins go too. A downloaded file is never deleted.

use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use dm_native_host::register::{BrowserKind, SystemRegistry, apply_uninstall, current_home_dir};
use dm_platform::uninstall::{end_programs_in, forget_credentials};
use dm_platform::{AppDirs, VAULT_SERVICE_NAME};

use crate::{daemon, link_programs, startup};

const FLAG: &str = "--clean-up";
const FLAG_WITH_DATA: &str = "--clean-up=all";

/// Where the browsers find the connector. Without their entries, nothing uses it.
const CONNECTOR: &str = "native-host";
/// The extension that a browser may have loaded from here stays until the data goes.
const DATA: &[&str] = &[
    "browser-extension",
    "config",
    "db",
    "keys",
    "logs",
    "plugins",
    "run",
    "sidecars",
    "tmp",
    "ui-state.json",
    "updates",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanUp {
    Entries,
    EntriesAndData,
}

/// Whether the uninstaller has started this program. A link or a file always comes after another option.
#[must_use]
pub fn wanted<S: AsRef<str>>(args: &[S]) -> Option<CleanUp> {
    match args {
        [_, flag] if flag.as_ref() == FLAG => Some(CleanUp::Entries),
        [_, flag] if flag.as_ref() == FLAG_WITH_DATA => Some(CleanUp::EntriesAndData),
        _ => None,
    }
}

/// Goes on after each problem: what is left does no harm.
pub fn run(dirs: &AppDirs, what: CleanUp) {
    if dirs.is_portable() {
        return;
    }
    if let Ok(this) = std::env::current_exe() {
        end_programs(&this);
    }
    link_programs::withdraw();
    let _ = startup::set(false, false);
    // The entries first, or a browser would start the connector again.
    if let Some(home) = current_home_dir() {
        let _ = apply_uninstall(&BrowserKind::ALL, &home, None, &SystemRegistry);
    }
    delete(&dirs.root_dir, &[CONNECTOR]);
    if what == CleanUp::EntriesAndData {
        let _ = forget_credentials(VAULT_SERVICE_NAME);
        delete(&dirs.root_dir, DATA);
        // Only when nothing is left in it.
        let _ = std::fs::remove_dir(&dirs.root_dir);
    }
}

/// The MSI takes the files away from programs that run, and the daemon would go on without its file.
/// Not all programs in the folder: the uninstaller can be one of them.
fn end_programs(this: &Path) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // The application first, because it would start the daemon again.
    end_programs_in(this);
    if let Some(daemon) = daemon::locate_daemon_binary(this, None, false) {
        // It writes everything down and ends, or gives up after 15 seconds.
        let _ = Command::new(&daemon)
            .arg("--stop")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        end_programs_in(&daemon);
    }
    end_programs_in(&this.with_file_name("downdeck-native-host.exe"));
}

/// Deletes only what Downdeck has made: in a special setup, the downloads are in the same folder.
fn delete(root: &Path, names: &[&str]) {
    for path in names.iter().map(|name| root.join(name)) {
        if path.is_dir() {
            end_programs_in(&path);
        }
        // A virus scanner can hold a file for a moment.
        for _ in 0..10 {
            let deleted = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if deleted.is_ok() || !path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_uninstaller_can_ask_for_it() {
        assert_eq!(wanted(&["app", FLAG]), Some(CleanUp::Entries));
        assert_eq!(
            wanted(&["app", FLAG_WITH_DATA]),
            Some(CleanUp::EntriesAndData)
        );
        // A page can choose the text of a link, and an option before it is what Windows adds.
        for args in [
            &["app"][..],
            &["app", "--open", FLAG_WITH_DATA],
            &["app", FLAG, "x"],
            &["app", "--clean-up=other"],
        ] {
            assert_eq!(wanted(args), None, "{args:?}");
        }
    }

    #[test]
    fn what_downdeck_did_not_make_stays() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for file in [
            "db/downdeck.db",
            "downloads/film.mp4",
            "native-host/host.exe",
            "ui-state.json",
        ] {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "x").unwrap();
        }
        delete(root, &[CONNECTOR]);
        assert!(!root.join("native-host").exists());
        assert!(root.join("db/downdeck.db").exists());
        delete(root, DATA);
        let left: Vec<_> = std::fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["downloads"]);
        assert!(root.join("downloads/film.mp4").exists());
    }
}
