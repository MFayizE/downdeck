//! Magnet links and `.torrent` files of the system: which program opens them, and how Downdeck becomes
//! that program. It takes over by itself only what no program opens.

use dm_platform::PlatformError;
use dm_platform::openers::{Kind, Opener, Present};
use dm_platform::startup::this_program;
use serde::{Deserialize, Serialize};

use crate::opened::OPEN_FLAG;

const KINDS: &[Kind] = &[
    Kind {
        name: "magnet",
        title: "Magnet link",
        mime: "x-scheme-handler/magnet",
        content_type: "",
    },
    Kind {
        name: ".torrent",
        title: "Torrent file",
        mime: "application/x-bittorrent",
        content_type: "org.bittorrent.torrent",
    },
];

/// The page of the Windows settings where the user chooses the programs.
#[cfg(windows)]
const SYSTEM_PAGE: &str = "ms-settings:defaultapps?registeredAppUser=Downdeck";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    Magnet,
    Torrent,
}

impl LinkKind {
    fn of_system(self) -> &'static Kind {
        match self {
            Self::Magnet => &KINDS[0],
            Self::Torrent => &KINDS[1],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "opener", content = "name")]
pub enum OpenerView {
    Downdeck,
    Other(String),
    Nobody,
}

/// Which program opens each kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkProgramsView {
    pub magnet: OpenerView,
    pub torrent: OpenerView,
}

fn opener() -> Result<Opener, PlatformError> {
    Ok(Opener {
        id: crate::startup::ID,
        name: crate::startup::NAME,
        about: "Download manager for files, videos and torrents",
        program: this_program()?,
        argument: OPEN_FLAG,
        kinds: KINDS,
        icon: include_bytes!("../icons/128x128.png"),
    })
}

/// `None` for the portable version, which leaves nothing on the computer, and where the system does not
/// tell.
#[must_use]
pub fn view(portable: bool) -> Option<LinkProgramsView> {
    if portable {
        return None;
    }
    let opener = opener().ok()?;
    let of = |kind: LinkKind| {
        opener.present(kind.of_system()).ok().map(|now| match now {
            Present::This => OpenerView::Downdeck,
            Present::Other(name) => OpenerView::Other(crate::commands::display_text(&name)),
            Present::Nobody => OpenerView::Nobody,
        })
    };
    Some(LinkProgramsView {
        magnet: of(LinkKind::Magnet)?,
        torrent: of(LinkKind::Torrent)?,
    })
}

/// What is left to do for the user after [`take`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    Nothing,
    /// The system lets only the user decide, on this page.
    Choose(&'static str),
}

/// Lets Downdeck open this kind from now on.
///
/// # Errors
/// A text for the user when the system did not take the change.
pub fn take(portable: bool, kind: LinkKind) -> Result<Left, String> {
    if portable {
        return Err("The portable version leaves nothing on this computer.".to_owned());
    }
    let kind = kind.of_system();
    let done = opener().and_then(|opener| {
        opener.take(kind)?;
        opener.present(kind)
    });
    match done {
        Ok(Present::This) => Ok(Left::Nothing),
        #[cfg(windows)]
        Ok(_) => Ok(Left::Choose(SYSTEM_PAGE)),
        #[cfg(not(windows))]
        Ok(_) => Err("The system did not take the change.".to_owned()),
        Err(PlatformError::Unsupported(why) | PlatformError::InvalidInput(why)) => {
            Err(format!("The program could not be changed: {why}."))
        }
        Err(_) => Err("The system did not take the change.".to_owned()),
    }
}

/// At each start of the installed version: the own entries follow the program, and at the very first
/// start Downdeck takes what nobody opens.
pub fn keep_current() {
    if cfg!(debug_assertions) {
        return;
    }
    let Ok(opener) = opener() else {
        return;
    };
    let _ = opener.keep_current();
    // On macOS and Linux the package has done it.
    #[cfg(windows)]
    if opener.first_time().unwrap_or(false) {
        for kind in KINDS {
            if matches!(opener.present(kind), Ok(Present::Nobody)) {
                let _ = opener.take(kind);
            }
        }
    }
}

/// Before the program is uninstalled.
pub fn withdraw() {
    if let Ok(opener) = opener() {
        let _ = opener.withdraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portable_version_never_touches_the_computer() {
        assert_eq!(view(true), None);
        assert!(take(true, LinkKind::Magnet).is_err());
    }

    #[test]
    fn the_web_view_gets_the_program_and_its_name() {
        let view = LinkProgramsView {
            magnet: OpenerView::Other("Torrents".to_owned()),
            torrent: OpenerView::Downdeck,
        };
        assert_eq!(
            serde_json::to_value(view).unwrap(),
            serde_json::json!({
                "magnet": { "opener": "other", "name": "Torrents" },
                "torrent": { "opener": "downdeck" },
            })
        );
    }

    /// The packages of macOS and Linux name the same types.
    #[test]
    fn the_packages_know_the_same_kinds() {
        let linux: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.linux.conf.json")).unwrap();
        assert_eq!(
            linux["plugins"]["deep-link"]["desktop"]["schemes"][0],
            KINDS[0].name
        );
        let file = &linux["bundle"]["fileAssociations"][0];
        assert_eq!(file["mimeType"], KINDS[1].mime);
        let mac = include_str!("../Info.plist");
        assert!(mac.contains(&format!("<string>{}</string>", KINDS[0].name)));
        assert_eq!(
            mac.matches(&format!("<string>{}</string>", KINDS[1].content_type))
                .count(),
            2
        );
    }
}
