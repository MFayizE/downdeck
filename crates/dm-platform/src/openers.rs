//! Which program the system opens a kind of link or of file with, and how a program becomes that one.
//!
//! Always for this user only. On Windows the program registers itself. On macOS and Linux the package
//! brings the registration, apart from an `AppImage`, which gets a desktop file here.

use std::path::PathBuf;

use crate::error::PlatformError;

/// A kind of link or of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    /// The scheme of a link, or the ending of a file with its dot.
    pub name: &'static str,
    /// What the system shows for it.
    pub title: &'static str,
    /// Its type on Linux.
    pub mime: &'static str,
    /// The type of a file on macOS.
    pub content_type: &'static str,
}

impl Kind {
    /// The other ones are files.
    #[must_use]
    pub fn is_link(&self) -> bool {
        !self.name.starts_with('.')
    }
}

/// A program that can open links and files.
#[derive(Debug, Clone)]
pub struct Opener {
    /// Reverse domain name.
    pub id: &'static str,
    /// The name that the system shows.
    pub name: &'static str,
    pub about: &'static str,
    pub program: PathBuf,
    /// Comes before the link or the file. Everything after it is no option of the program.
    pub argument: &'static str,
    pub kinds: &'static [Kind],
    /// A picture for a program that no package has installed (PNG, 128 pixels).
    pub icon: &'static [u8],
}

/// The program that opens a kind now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Present {
    This,
    Other(String),
    Nobody,
}

impl Opener {
    pub fn present(&self, kind: &Kind) -> Result<Present, PlatformError> {
        os::present(self, kind)
    }

    /// Corrects the entries that this program has made, when it is at another place now. Makes none.
    pub fn keep_current(&self) -> Result<(), PlatformError> {
        os::keep_current(self)
    }

    /// Opens this kind from now on, if the system lets a program decide that. [`Opener::present`] tells
    /// whether it did.
    pub fn take(&self, kind: &Kind) -> Result<(), PlatformError> {
        os::take(self, kind)
    }

    /// Removes all that [`Opener::take`] has written. The program from before opens the links and files
    /// again.
    pub fn withdraw(&self) -> Result<(), PlatformError> {
        os::withdraw(self)
    }

    /// `true` only once on this computer, until [`Opener::withdraw`].
    #[cfg(windows)]
    pub fn first_time(&self) -> Result<bool, PlatformError> {
        os::first_time(self)
    }
}

#[cfg(windows)]
mod os {
    use super::{Kind, Opener, PlatformError, Present};
    use crate::windows::{
        AssociationText, association, associations_changed, hkcu_delete_subkey, hkcu_delete_value,
        hkcu_get_default_string, hkcu_get_string, hkcu_set_default_string, hkcu_set_string,
    };

    const CLASSES: &str = "Software\\Classes";
    const REGISTERED: &str = "Software\\RegisteredApplications";

    /// The name of the type that belongs to this program.
    fn type_name(opener: &Opener, kind: &Kind) -> String {
        format!("{}.{}", opener.name, kind.name.trim_start_matches('.'))
    }

    fn own(opener: &Opener) -> String {
        format!("Software\\{}", opener.name)
    }

    fn command(opener: &Opener) -> String {
        format!(
            "\"{}\" {} \"%1\"",
            opener.program.display(),
            opener.argument
        )
    }

    fn group(kind: &Kind) -> &'static str {
        if kind.is_link() {
            "UrlAssociations"
        } else {
            "FileAssociations"
        }
    }

    /// Where a program that knows no choice of the user puts itself: the command of a link, or the type
    /// of a file.
    fn usual_place(kind: &Kind) -> String {
        if kind.is_link() {
            format!("{CLASSES}\\{}\\shell\\open\\command", kind.name)
        } else {
            format!("{CLASSES}\\{}", kind.name)
        }
    }

    /// What this program writes at the usual place.
    fn usual_value(opener: &Opener, kind: &Kind) -> String {
        if kind.is_link() {
            command(opener)
        } else {
            type_name(opener, kind)
        }
    }

    /// `true` for each command that starts this program, also at a place where it was before.
    fn is_own(opener: &Opener, kind: &Kind, value: &str) -> bool {
        if !kind.is_link() {
            return value.eq_ignore_ascii_case(&type_name(opener, kind));
        }
        let file = |path: &str| {
            let name = path.rsplit('\\').next().unwrap_or_default();
            name.to_lowercase()
        };
        let program = value.trim_start_matches('"').split('"').next();
        program.is_some_and(|program| file(program) == file(&opener.program.to_string_lossy()))
            && value.contains(opener.argument)
    }

    pub fn present(opener: &Opener, kind: &Kind) -> Result<Present, PlatformError> {
        let text = |what| association(kind.name, kind.is_link(), what);
        if let Some(program) = text(AssociationText::Program)? {
            let program = std::path::PathBuf::from(program);
            let same = |a: &std::path::Path, b: &std::path::Path| {
                a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
            };
            if same(&program, &opener.program) {
                return Ok(Present::This);
            }
            // The entry of a program that is no longer installed opens nothing.
            if !program.exists() {
                return Ok(Present::Nobody);
            }
            let stem = program.file_stem().unwrap_or_default();
            let name = text(AssociationText::Name)?;
            return Ok(Present::Other(
                name.unwrap_or_else(|| stem.to_string_lossy().into_owned()),
            ));
        }
        // An app of the store has no program file.
        if text(AssociationText::Type)?.is_none() {
            return Ok(Present::Nobody);
        }
        Ok(text(AssociationText::Name)?.map_or(Present::Nobody, Present::Other))
    }

    fn own_command_place(opener: &Opener, kind: &Kind) -> String {
        format!(
            "{CLASSES}\\{}\\shell\\open\\command",
            type_name(opener, kind)
        )
    }

    pub fn keep_current(opener: &Opener) -> Result<(), PlatformError> {
        for kind in opener.kinds {
            let now = hkcu_get_default_string(&own_command_place(opener, kind))?;
            if now.is_none_or(|now| now == command(opener)) {
                continue;
            }
            write_type(opener, kind)?;
            let usual = usual_place(kind);
            if kind.is_link()
                && hkcu_get_default_string(&usual)?.is_some_and(|now| is_own(opener, kind, &now))
            {
                hkcu_set_default_string(&usual, &command(opener))?;
            }
            associations_changed();
        }
        Ok(())
    }

    /// The type of this program for the kind. It opens nothing as long as nothing points to it.
    fn write_type(opener: &Opener, kind: &Kind) -> Result<(), PlatformError> {
        let class = format!("{CLASSES}\\{}", type_name(opener, kind));
        hkcu_set_default_string(&class, kind.title)?;
        if kind.is_link() {
            hkcu_set_string(&class, "URL Protocol", "")?;
        }
        let icon = format!("\"{}\",0", opener.program.display());
        hkcu_set_default_string(&format!("{class}\\DefaultIcon"), &icon)?;
        hkcu_set_default_string(&own_command_place(opener, kind), &command(opener))
    }

    /// Windows prefers each of these entries to a program that has registered itself in the old way.
    /// So there is no entry that only stands beside it, and none is made before the user wants it.
    pub fn take(opener: &Opener, kind: &Kind) -> Result<(), PlatformError> {
        write_type(opener, kind)?;
        let usual = usual_place(kind);
        let before = hkcu_get_default_string(&usual)?.filter(|now| !now.is_empty());
        if let Some(before) = before
            && !is_own(opener, kind, &before)
        {
            hkcu_set_string(&format!("{}\\Before", own(opener)), kind.name, &before)?;
        }
        let own_type = type_name(opener, kind);
        let class = format!("{CLASSES}\\{}", kind.name);
        if kind.is_link() {
            if hkcu_get_default_string(&class)?.is_none() {
                hkcu_set_default_string(&class, kind.title)?;
            }
            hkcu_set_string(&class, "URL Protocol", "")?;
        } else {
            hkcu_set_string(&format!("{class}\\OpenWithProgids"), &own_type, "")?;
        }
        hkcu_set_default_string(&usual, &usual_value(opener, kind))?;
        // With this, the settings of Windows show the program too.
        let capabilities = format!("{}\\Capabilities", own(opener));
        hkcu_set_string(&capabilities, "ApplicationName", opener.name)?;
        hkcu_set_string(&capabilities, "ApplicationDescription", opener.about)?;
        let list = format!("{capabilities}\\{}", group(kind));
        hkcu_set_string(&list, kind.name, &own_type)?;
        hkcu_set_string(REGISTERED, opener.name, &capabilities)?;
        associations_changed();
        Ok(())
    }

    /// Deletes a key and its parents up to `stop`, as long as nothing else is in them.
    fn delete_branch(key: &str, stop: &str) {
        let mut key = key;
        while key.len() > stop.len() && hkcu_delete_subkey(key).unwrap_or(false) {
            let Some((parent, _)) = key.rsplit_once('\\') else {
                return;
            };
            key = parent;
        }
    }

    pub fn withdraw(opener: &Opener) -> Result<(), PlatformError> {
        let root = own(opener);
        let before = format!("{root}\\Before");
        let capabilities = format!("{root}\\Capabilities");
        hkcu_delete_value(REGISTERED, opener.name)?;
        for kind in opener.kinds {
            let usual = usual_place(kind);
            if hkcu_get_default_string(&usual)?.is_some_and(|now| is_own(opener, kind, &now)) {
                if let Some(before) = hkcu_get_string(&before, kind.name)? {
                    hkcu_set_default_string(&usual, &before)?;
                } else if kind.is_link() {
                    // The key of the scheme is deleted with it: this program has made it.
                    delete_branch(&usual, CLASSES);
                } else {
                    hkcu_delete_value(&usual, "")?;
                }
            }
            let own_type = type_name(opener, kind);
            if !kind.is_link() {
                let with = format!("{CLASSES}\\{}\\OpenWithProgids", kind.name);
                hkcu_delete_value(&with, &own_type)?;
            }
            let class = format!("{CLASSES}\\{own_type}");
            let _ = hkcu_delete_subkey(&format!("{class}\\DefaultIcon"));
            delete_branch(&format!("{class}\\shell\\open\\command"), CLASSES);
            let _ = hkcu_delete_subkey(&format!("{capabilities}\\{}", group(kind)));
        }
        let _ = hkcu_delete_subkey(&before);
        let _ = hkcu_delete_subkey(&capabilities);
        let _ = hkcu_delete_subkey(&root);
        associations_changed();
        Ok(())
    }

    pub fn first_time(opener: &Opener) -> Result<bool, PlatformError> {
        const NOTE: &str = "Offered";
        let root = own(opener);
        if hkcu_get_string(&root, NOTE)?.is_some() {
            return Ok(false);
        }
        hkcu_set_string(&root, NOTE, "1")?;
        Ok(true)
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::{Kind, Opener, PlatformError, Present};
    use crate::macos::{default_opener, set_default_opener};

    pub fn present(opener: &Opener, kind: &Kind) -> Result<Present, PlatformError> {
        let Some((id, app)) = default_opener(kind.name, kind.content_type) else {
            return Ok(Present::Nobody);
        };
        if id.eq_ignore_ascii_case(opener.id) {
            return Ok(Present::This);
        }
        let name = app.as_deref().and_then(std::path::Path::file_stem);
        Ok(Present::Other(
            name.map_or(id, |name| name.to_string_lossy().into_owned()),
        ))
    }

    /// The system finds the app itself.
    #[allow(clippy::unnecessary_wraps)]
    pub fn keep_current(_opener: &Opener) -> Result<(), PlatformError> {
        Ok(())
    }

    pub fn take(opener: &Opener, kind: &Kind) -> Result<(), PlatformError> {
        set_default_opener(kind.name, kind.content_type, opener.id)
    }

    /// The entries of an app are gone with the app.
    #[allow(clippy::unnecessary_wraps)]
    pub fn withdraw(_opener: &Opener) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod os {
    use std::io::ErrorKind;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{Kind, Opener, PlatformError, Present};

    /// The folders for the data of programs, the one of the user first.
    fn data_folders() -> Vec<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let own = own
            .filter(|folder| folder.is_absolute())
            .or_else(|| home.map(|home| home.join(".local/share")));
        let shared = std::env::var_os("XDG_DATA_DIRS").filter(|dirs| !dirs.is_empty());
        let shared = shared.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        own.into_iter()
            .chain(std::env::split_paths(&shared).filter(|folder| folder.is_absolute()))
            .collect()
    }

    /// The desktop file with this name that counts.
    fn find(name: &str) -> Option<PathBuf> {
        data_folders()
            .into_iter()
            .map(|folder| folder.join("applications").join(name))
            .find(|file| file.is_file())
    }

    /// The value of a key in the first group of a desktop file.
    fn value_of(file: &Path, key: &str) -> Option<String> {
        let text = std::fs::read_to_string(file).ok()?;
        super::desktop_value(&text, key).map(str::to_owned)
    }

    /// The desktop file for this program that is made here.
    fn own_name(opener: &Opener) -> String {
        format!("{}.desktop", opener.id)
    }

    /// The desktop file of this program: the one of the package, or the own one.
    fn desktop_file(opener: &Opener) -> Option<String> {
        let packaged = format!("{}.desktop", opener.name);
        let file_name = opener.program.file_name()?.to_string_lossy().into_owned();
        let of_package = find(&packaged).filter(|file| {
            value_of(file, "Exec").is_some_and(|exec| {
                super::program_of_exec(&exec)
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name == file_name)
            })
        });
        if of_package.is_some() {
            return Some(packaged);
        }
        find(&own_name(opener)).map(|_| own_name(opener))
    }

    /// `xdg-mime` is a script of the system. The libraries of an `AppImage` are not for it.
    fn xdg_mime(arguments: &[&str]) -> Result<String, PlatformError> {
        let output = Command::new("xdg-mime")
            .args(arguments)
            .env_remove("LD_LIBRARY_PATH")
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|error| match error.kind() {
                ErrorKind::NotFound => {
                    PlatformError::Unsupported("this system has no xdg-mime".to_owned())
                }
                _ => error.into(),
            })?;
        if !output.status.success() {
            return Err(PlatformError::Unsupported(
                "xdg-mime did not take the change".to_owned(),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    pub fn present(opener: &Opener, kind: &Kind) -> Result<Present, PlatformError> {
        let name = xdg_mime(&["query", "default", kind.mime])?;
        // Several ones are possible, with the best one first.
        let name = name.split([';', '\n']).next().unwrap_or_default().trim();
        if name.is_empty() {
            return Ok(Present::Nobody);
        }
        if desktop_file(opener).is_some_and(|own| own == name) {
            return Ok(Present::This);
        }
        let Some(file) = find(name) else {
            return Ok(Present::Nobody);
        };
        Ok(Present::Other(value_of(&file, "Name").unwrap_or_else(
            || name.trim_end_matches(".desktop").to_owned(),
        )))
    }

    /// The desktop file of a package is not changed.
    pub fn keep_current(opener: &Opener) -> Result<(), PlatformError> {
        if desktop_file(opener).is_some_and(|name| name == own_name(opener)) {
            write_own(opener)?;
        }
        Ok(())
    }

    fn write_own(opener: &Opener) -> Result<(), PlatformError> {
        let folders = data_folders();
        let folder = folders
            .first()
            .ok_or_else(|| PlatformError::NotFound("the home folder".to_owned()))?;
        let icon = folder.join(format!("icons/hicolor/128x128/apps/{}.png", opener.id));
        let file = folder.join("applications").join(own_name(opener));
        let text = super::desktop_file(opener);
        if std::fs::read_to_string(&file).is_ok_and(|now| now == text) {
            return Ok(());
        }
        for (path, content) in [(&icon, opener.icon), (&file, text.as_bytes())] {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // Another file first: a half written one would be worse than none.
            let new = path.with_extension("new");
            std::fs::write(&new, content)?;
            std::fs::rename(&new, path)?;
        }
        if let Some(applications) = file.parent() {
            // Desktops look themselves too, only later. Not every system has it.
            let _ = Command::new("update-desktop-database")
                .arg("-q")
                .arg(applications)
                .env_remove("LD_LIBRARY_PATH")
                .status();
        }
        Ok(())
    }

    pub fn take(opener: &Opener, kind: &Kind) -> Result<(), PlatformError> {
        let name = if let Some(name) = desktop_file(opener) {
            name
        } else {
            write_own(opener)?;
            own_name(opener)
        };
        xdg_mime(&["default", &name, kind.mime]).map(drop)
    }

    pub fn withdraw(opener: &Opener) -> Result<(), PlatformError> {
        let Some(folder) = data_folders().into_iter().next() else {
            return Ok(());
        };
        for file in [
            folder.join("applications").join(own_name(opener)),
            folder.join(format!("icons/hicolor/128x128/apps/{}.png", opener.id)),
        ] {
            match std::fs::remove_file(file) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_file(opener: &Opener) -> String {
    let program = opener.program.to_string_lossy();
    // Without a desktop such as GNOME or KDE, `xdg-open` takes quotes for a part of the name. So they
    // are there only when the name needs them.
    let is_plain = |c: char| c.is_alphanumeric() || "/._-+".contains(c);
    let exec = if program.chars().all(is_plain) {
        program.clone().into_owned()
    } else {
        format!("\"{}\"", crate::startup::quoted_for_exec(&program))
    };
    let types: Vec<&str> = opener.kinds.iter().map(|kind| kind.mime).collect();
    format!(
        "[Desktop Entry]
Type=Application
Version=1.0
Name={name}
Comment={about}
Exec={exec} {argument} %U
TryExec={plain}
Icon={id}
Terminal=false
Categories=Network;FileTransfer;
MimeType={types};
",
        name = opener.name,
        about = opener.about,
        argument = opener.argument,
        plain = program.replace('\\', "\\\\"),
        id = opener.id,
        types = types.join(";"),
    )
}

/// The value of a key in the main group of a desktop file.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .skip_while(|line| line.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim() == key)
        .map(|(_, value)| value.trim())
}

/// The program at the start of an `Exec` line.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn program_of_exec(exec: &str) -> &str {
    match exec.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or_default(),
        None => exec.split(' ').next().unwrap_or_default(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const LINK: Kind = Kind {
        name: "magnet",
        title: "Magnet link",
        mime: "x-scheme-handler/magnet",
        content_type: "",
    };
    const FILE: Kind = Kind {
        name: ".torrent",
        title: "Torrent file",
        mime: "application/x-bittorrent",
        content_type: "org.bittorrent.torrent",
    };

    #[test]
    fn a_desktop_file_names_the_types_and_takes_links() {
        let opener = Opener {
            id: "io.example.program",
            name: "Program",
            about: "Opens things",
            program: PathBuf::from("/home/me/My Apps/Program.AppImage"),
            argument: "--open",
            kinds: &[LINK, FILE],
            icon: &[],
        };
        let text = desktop_file(&opener);
        assert_eq!(
            desktop_value(&text, "Exec"),
            Some("\"/home/me/My Apps/Program.AppImage\" --open %U")
        );
        assert_eq!(
            desktop_value(&text, "MimeType"),
            Some("x-scheme-handler/magnet;application/x-bittorrent;")
        );
        assert_eq!(
            program_of_exec(desktop_value(&text, "Exec").unwrap()),
            "/home/me/My Apps/Program.AppImage"
        );
        let plain = Opener {
            program: PathBuf::from("/home/me/Apps/Program_1.0.AppImage"),
            ..opener
        };
        assert_eq!(
            desktop_value(&desktop_file(&plain), "Exec"),
            Some("/home/me/Apps/Program_1.0.AppImage --open %U")
        );
    }

    #[test]
    fn only_the_main_group_of_a_desktop_file_counts() {
        let text = "# x\n[Desktop Entry]\nName = Torrents\nName[de]=T\nExec=torrents %U\n\
                    [Desktop Action new]\nTryExec=no\n";
        assert_eq!(desktop_value(text, "Name"), Some("Torrents"));
        assert_eq!(desktop_value(text, "TryExec"), None);
        assert_eq!(program_of_exec("torrents %U"), "torrents");
    }

    /// Everything with names of its own, so nothing that this computer opens with a program changes.
    #[cfg(windows)]
    #[test]
    fn a_program_takes_a_kind_and_gives_it_back() {
        use crate::windows::{hkcu_delete_subkey, hkcu_get_default_string, hkcu_get_string};

        const KINDS: &[Kind] = &[
            Kind {
                name: "downdeck-test-link",
                title: "Test link",
                ..LINK
            },
            Kind {
                name: ".downdecktest",
                title: "Test file",
                ..FILE
            },
        ];
        let opener = Opener {
            id: "io.example.downdecktest",
            name: "DowndeckOpenerTest",
            about: "A test",
            program: std::env::current_exe().unwrap(),
            argument: "--open",
            kinds: KINDS,
            icon: &[],
        };
        let [link, file] = KINDS else { unreachable!() };
        let _clean = Clean(&opener);
        drop(Clean(&opener));
        for kind in KINDS {
            assert_eq!(opener.present(kind).unwrap(), Present::Nobody);
        }
        assert!(opener.first_time().unwrap());
        assert!(!opener.first_time().unwrap());

        for kind in KINDS {
            opener.take(kind).unwrap();
            assert_eq!(opener.present(kind).unwrap(), Present::This, "{kind:?}");
        }
        let at = "Software\\Classes\\downdeck-test-link\\shell\\open\\command";
        let command = hkcu_get_default_string(at).unwrap().unwrap();
        assert!(command.ends_with("\" --open \"%1\""), "{command}");

        // The program was moved: the own entries follow it.
        let moved = Opener {
            program: opener
                .program
                .with_file_name("other")
                .join(opener.program.file_name().unwrap()),
            ..opener.clone()
        };
        moved.keep_current().unwrap();
        let command = hkcu_get_default_string(at).unwrap().unwrap();
        assert!(command.contains("\\other\\"), "{command}");
        opener.keep_current().unwrap();
        assert_eq!(opener.present(link).unwrap(), Present::This);

        opener.withdraw().unwrap();
        for key in [
            "Software\\DowndeckOpenerTest",
            "Software\\Classes\\DowndeckOpenerTest.downdecktest",
            "Software\\Classes\\DowndeckOpenerTest.downdeck-test-link",
            "Software\\Classes\\downdeck-test-link",
        ] {
            assert!(!hkcu_delete_subkey(key).unwrap(), "{key} is left");
        }
        for kind in KINDS {
            assert_eq!(opener.present(kind).unwrap(), Present::Nobody, "{kind:?}");
        }

        // Another program was there before.
        let notepad = "\"C:\\Windows\\System32\\notepad.exe\" \"%1\"";
        let of_link = "Software\\Classes\\downdeck-test-link";
        let of_file = "Software\\Classes\\.downdecktest";
        let set = |key: &str, name: &str, value: &str| {
            crate::windows::hkcu_set_string(key, name, value).unwrap();
        };
        set(at, "", notepad);
        set(of_link, "URL Protocol", "");
        set(of_file, "", "DowndeckTestOther");
        set(
            "Software\\Classes\\DowndeckTestOther\\shell\\open\\command",
            "",
            notepad,
        );
        crate::windows::associations_changed();
        let is_other = |kind| matches!(opener.present(kind).unwrap(), Present::Other(_));
        assert!(is_other(link) && is_other(file));
        opener.keep_current().unwrap();
        assert!(is_other(link) && is_other(file), "nothing is taken");
        for kind in KINDS {
            opener.take(kind).unwrap();
            assert_eq!(opener.present(kind).unwrap(), Present::This, "{kind:?}");
        }
        opener.withdraw().unwrap();
        assert!(is_other(link) && is_other(file), "the one from before");
        assert_eq!(hkcu_get_default_string(at).unwrap().unwrap(), notepad);
        assert_eq!(
            hkcu_get_string("Software\\RegisteredApplications", opener.name).unwrap(),
            None
        );
    }

    /// Nothing is left in the registry, also when a test fails.
    #[cfg(windows)]
    struct Clean<'a>(&'a Opener);

    #[cfg(windows)]
    impl Drop for Clean<'_> {
        fn drop(&mut self) {
            let _ = self.0.withdraw();
            for key in [
                "downdeck-test-link\\shell\\open\\command",
                "downdeck-test-link\\shell\\open",
                "downdeck-test-link\\shell",
                "downdeck-test-link",
                "DowndeckTestOther\\shell\\open\\command",
                "DowndeckTestOther\\shell\\open",
                "DowndeckTestOther\\shell",
                "DowndeckTestOther",
                ".downdecktest\\OpenWithProgids",
                ".downdecktest",
            ] {
                let _ = crate::windows::hkcu_delete_subkey(&format!("Software\\Classes\\{key}"));
            }
            crate::windows::associations_changed();
        }
    }
}
