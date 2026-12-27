//! What the Windows uninstaller cannot do itself: it runs this program once more, before it deletes it.
//! Then no browser and no link leads to a program that is gone. With the tick for the data, the list,
//! the settings and the saved logins go too. A downloaded file is never deleted.

use std::path::Path;
use std::time::Duration;

use dm_native_host::register::{BrowserKind, SystemRegistry, apply_uninstall, current_home_dir};
use dm_platform::uninstall::{end_programs_in, forget_credentials};
use dm_platform::{AppDirs, VAULT_SERVICE_NAME};

use crate::{link_programs, startup};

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
