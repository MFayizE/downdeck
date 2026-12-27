//! Links and `.torrent` files that another program hands over: the browser, the file manager, or a
//! second start of Downdeck. The user sees each of them in the window "Add download" first.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::validate::validate_offered_link;

/// All that comes after it is a link or a file. A link from a web page could end its quotes too early,
/// and what follows must not become an option of this program.
pub const OPEN_FLAG: &str = "--open";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Link(String),
    Torrent(PathBuf),
}

/// The arguments that are options of this program, with the program itself.
#[must_use]
pub fn options<S: AsRef<str>>(args: &[S]) -> &[S] {
    let end = args.iter().position(|arg| arg.as_ref() == OPEN_FLAG);
    args.get(..end.unwrap_or(args.len())).unwrap_or_default()
}

/// Links and files in the arguments of a start in `folder`. All else is dropped.
#[must_use]
pub fn from_args<S: AsRef<str>>(args: &[S], folder: &Path) -> Vec<Opened> {
    args.iter()
        .skip(1)
        .filter_map(|arg| from_text(arg.as_ref(), folder))
        .collect()
}

/// An `http`, `https` or magnet link of at most 8 KiB, or a `.torrent` file that exists.
#[must_use]
pub fn from_text(text: &str, folder: &Path) -> Option<Opened> {
    if let Ok(link) = validate_offered_link(text) {
        return Some(Opened::Link(link));
    }
    let file = match url::Url::parse(text) {
        Ok(url) if url.scheme() == "file" => url.to_file_path().ok()?,
        _ => folder.join(text),
    };
    let is_torrent = file
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("torrent"));
    (is_torrent && file.is_file()).then_some(Opened::Torrent(file))
}

#[derive(Default)]
struct Lists {
    links: Vec<String>,
    /// All since the start: the web view knows them by their place.
    torrents: Vec<PathBuf>,
    /// From here on, the web view has not seen them.
    unseen: usize,
}

/// What was handed over and waits for the window.
#[derive(Default)]
pub struct OpenedList(Mutex<Lists>);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedTorrent {
    pub place: usize,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedView {
    pub links: Vec<String>,
    pub torrents: Vec<OpenedTorrent>,
}

impl OpenedList {
    pub fn add(&self, opened: impl IntoIterator<Item = Opened>) {
        if let Ok(mut lists) = self.0.lock() {
            for one in opened {
                match one {
                    Opened::Link(link) => lists.links.push(link),
                    Opened::Torrent(file) => lists.torrents.push(file),
                }
            }
        }
    }

    /// Everything that has come since the last call.
    pub fn take(&self) -> OpenedView {
        let Ok(mut lists) = self.0.lock() else {
            return OpenedView::default();
        };
        let unseen = lists.unseen;
        lists.unseen = lists.torrents.len();
        let torrents = lists.torrents.iter().enumerate().skip(unseen);
        OpenedView {
            torrents: torrents
                .map(|(place, file)| OpenedTorrent {
                    place,
                    name: crate::commands::display_text(
                        &file.file_name().unwrap_or_default().to_string_lossy(),
                    ),
                })
                .collect(),
            links: std::mem::take(&mut lists.links),
        }
    }

    pub fn torrent(&self, place: usize) -> Option<PathBuf> {
        self.0.lock().ok()?.torrents.get(place).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn only_links_and_torrent_files_are_taken() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("My film.TORRENT");
        std::fs::write(&file, "d4:infode").unwrap();
        std::fs::write(folder.path().join("notes.txt"), "x").unwrap();
        std::fs::create_dir(folder.path().join("folder.torrent")).unwrap();
        let huge = format!("https://example.com/{}", "a".repeat(9000));
        let as_link = url::Url::from_file_path(&file).unwrap().to_string();
        let args = [
            "downdeck-desktop",
            "--portable",
            "https://example.com/a.iso",
            "-h",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "not a url",
            MAGNET,
            "--url=https://example.com/c",
            "notes.txt",
            "folder.torrent",
            "gone.torrent",
            "My film.TORRENT",
            &file.to_string_lossy(),
            &as_link,
            &huge,
        ];
        assert_eq!(
            from_args(&args, folder.path()),
            [
                Opened::Link("https://example.com/a.iso".to_owned()),
                Opened::Link(MAGNET.to_owned()),
                Opened::Torrent(file.clone()),
                Opened::Torrent(file.clone()),
                Opened::Torrent(file),
            ]
        );
        assert_eq!(from_args::<&str>(&[], folder.path()), []);
    }

    #[test]
    fn nothing_after_the_flag_is_an_option() {
        let args = ["exe", "--background", "--open", MAGNET, "--bench-ui", "x"];
        assert_eq!(options(&args), ["exe", "--background"]);
        assert_eq!(options(&["exe", "--background"]).len(), 2);
        assert_eq!(options::<&str>(&[]), [""; 0]);
    }

    #[test]
    fn each_one_is_shown_once_and_a_file_keeps_its_place() {
        let list = OpenedList::default();
        let torrent = |name: &str| Opened::Torrent(PathBuf::from(name));
        list.add([torrent("a.torrent"), Opened::Link(MAGNET.to_owned())]);
        let first = list.take();
        assert_eq!(first.links, [MAGNET]);
        assert_eq!(
            (first.torrents[0].place, &*first.torrents[0].name),
            (0, "a.torrent")
        );
        assert_eq!(list.take(), OpenedView::default());
        list.add([torrent("b.torrent")]);
        assert_eq!(list.take().torrents[0].place, 1);
        assert_eq!(list.torrent(0), Some(PathBuf::from("a.torrent")));
        assert_eq!(list.torrent(2), None);
    }
}
