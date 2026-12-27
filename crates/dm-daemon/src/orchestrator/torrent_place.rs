//! Magnet links at the common entry, and another folder for a torrent.
//!
//! A torrent keeps the names of its files, so only the folder of a new place counts. While it is
//! not complete, nothing depends on a one-time link: the run is stopped, the partial files get
//! their new place, and the run goes on. Each start checks the pieces against their hashes, so a
//! file that could not be moved is loaded again.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dm_core::sanitize::SafeDestPath;
use dm_core::traits::MetadataStore as _;
use dm_ipc::ApiError;
use dm_protocol::ErrorCode;
use dm_protocol::v1::{DownloadState, DownloadSummary, EnqueueRequest, EnqueueResponse};
use dm_protocols::torrent::{TorrentMetadata, build_layout, parse_torrent_bytes};
use tracing::info;

use super::{DownloadManager, db_to_api_error, watching};
use crate::protocols_api::{
    NewTorrent, TORRENT_ORIGIN, TorrentChoice, inner_folders, refuse_existing,
};
use crate::resume::{self, ResumeDescriptor};

/// A run that still writes then has a slow disk.
const STOP_LIMIT: Duration = Duration::from_secs(10);

pub(super) fn is_magnet(link: &str) -> bool {
    link.get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("magnet:"))
}

fn is_torrent(row: &DownloadSummary) -> bool {
    row.original_url.starts_with(TORRENT_ORIGIN)
}

fn conflict(message: impl Into<String>) -> ApiError {
    ApiError::conflict(ErrorCode::Conflict, message.into())
}

impl DownloadManager {
    /// Adds the torrent behind the magnet link of a common request. The folder is checked already.
    pub(super) async fn add_magnet(
        self: &Arc<Self>,
        link: &str,
        req: &EnqueueRequest,
    ) -> Result<EnqueueResponse, ApiError> {
        // Left out without a word, these would promise something that does not happen.
        if req.proxy.is_some() || req.expected_checksum.is_some() || req.allowed_hosts.is_some() {
            return Err(ApiError::bad_request(
                ErrorCode::InvalidUrl,
                "a magnet link cannot have its own proxy, a checksum or a list of allowed hosts",
            ));
        }
        let folder = self.folder_or_default(req.dest_dir.clone());
        let choice = TorrentChoice {
            dest_dir: PathBuf::from(folder),
            allow_private_network: req.allow_private_network,
            tags: req.tags.clone(),
            paused: req.start_paused,
            ..TorrentChoice::default()
        };
        let torrent = NewTorrent::from_payload(link.as_bytes().to_vec(), true)?;
        let new = self
            .protocols
            .add_torrent(&self.store, torrent, choice, |folder| {
                self.is_watched(folder)
            })
            .await?;
        self.set_own_limit(&new.id, req.max_bps).await?;
        if !req.start_paused {
            self.spawn_download_runner(new.id.clone(), false);
        }
        Ok(new)
    }

    /// The folder of a request, or else the one of the settings as they are now.
    pub(super) fn folder_or_default(&self, folder: Option<String>) -> String {
        folder
            .filter(|dir| !dir.trim().is_empty())
            .unwrap_or_else(|| self.current_settings().default_dest_dir)
    }

    /// Takes a torrent to `folder`. Returns `false` for everything else, and for the only file of
    /// a complete torrent: that one is moved like any other file.
    pub(super) async fn place_torrent(
        self: &Arc<Self>,
        row: &DownloadSummary,
        wanted: &SafeDestPath,
    ) -> Result<bool, ApiError> {
        if !is_torrent(row) {
            return Ok(false);
        }
        let folder = wanted.dest_dir();
        // A name can be chosen only for a complete file.
        let is_new_name =
            row.state == DownloadState::Completed && wanted.filename() != row.filename;
        if folder == Path::new(&row.dest_dir) && !is_new_name {
            return Ok(true);
        }
        match row.state {
            DownloadState::Completed => return self.keep_together(row).await,
            DownloadState::Cancelled => return Err(conflict("this download has no file")),
            _ => {}
        }
        if let Some(total) = row.total_bytes {
            self.has_room(&row.dest_dir, folder, total).await?;
        }
        let (desc, meta) = self.known_torrent(&row.id).await?;
        if let Some(meta) = &meta {
            let mut inner = inner_folders(meta).into_iter();
            if inner.any(|inner| self.is_watched(&folder.join(inner))) {
                return Err(conflict(watching::WATCHED));
            }
            refuse_existing(meta, folder, desc.selected_files.as_deref())
                .map_err(|refused| conflict(refused.message))?;
        }

        let run = self.running.lock().ok().and_then(|mut m| m.remove(&row.id));
        let ran = run.is_some();
        if let Some(run) = run {
            run.pause_requested.store(true, Ordering::SeqCst);
            run.cancel.cancel();
            if tokio::time::timeout(STOP_LIMIT, run.handle).await.is_err() {
                return Err(conflict(
                    "the torrent still writes to its files, so it was paused and not moved",
                ));
            }
            // The run that just ended may have put it in the line after a network failure.
            self.remove_from_queue(&row.id);
        }
        let now = self.store.get_download(&row.id).await;
        let now = now.map_err(db_to_api_error)?.summary;
        if now.state == DownloadState::Completed {
            return self.keep_together(&now).await;
        }
        let changed = self.change_torrent_folder(&row.id, folder).await;
        if ran {
            // Also after an error: it goes on where it was.
            self.show_waiting(&row.id, now.state).await;
            self.spawn_download_runner(row.id.clone(), false);
        }
        changed.map(|()| true)
    }

    /// The files of a complete torrent belong together: people share them, and one refers to
    /// another.
    async fn keep_together(&self, row: &DownloadSummary) -> Result<bool, ApiError> {
        let alone = row.final_path.as_deref().is_some_and(|path| {
            // A folder of its own holds more than this file, even if only one was chosen.
            Path::new(path).parent() == Some(Path::new(&row.dest_dir))
        });
        if alone && self.other_files(&row.id).await.is_empty() {
            return Ok(false);
        }
        Err(conflict(
            "all files of this torrent are here already, and they stay together in their folder",
        ))
    }

    /// The details are `None` as long as only the magnet link is known.
    async fn known_torrent(
        &self,
        id: &str,
    ) -> Result<(ResumeDescriptor, Option<TorrentMetadata>), ApiError> {
        let (desc, payload) = resume::load(&self.store, self.protocols.resume_dir(), id)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let details = payload.filter(|_| !desc.is_magnet);
        let meta = details.map(|bytes| parse_torrent_bytes(&bytes)).transpose();
        let meta = meta.map_err(|e| ApiError::internal(e.to_string()))?;
        Ok((desc, meta))
    }

    async fn change_torrent_folder(&self, id: &str, folder: &Path) -> Result<(), ApiError> {
        // Read again: the run may have found the details meanwhile.
        let (mut desc, meta) = self.known_torrent(id).await?;
        let payload = resume::load(&self.store, self.protocols.resume_dir(), id)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .1;
        let from = PathBuf::from(&desc.dest_dir);
        let selected = desc.selected_files.clone();
        desc.dest_dir = folder.to_string_lossy().into_owned();
        // First the folder and then the files: without a file, the torrent only loads more.
        self.protocols
            .persist_resume(&self.store, id, desc.clone(), payload.as_deref())
            .await?;
        self.store
            .record_folder(id, &desc.dest_dir)
            .await
            .map_err(db_to_api_error)?;
        if let Some(meta) = meta {
            let to = folder.to_path_buf();
            let moved = tokio::task::spawn_blocking(move || {
                move_partials(&meta, &from, &to, selected.as_deref())
            });
            let all = moved.await.unwrap_or(false);
            info!(download_id = %id, all, "the torrent goes on in another folder");
        }
        Ok(())
    }
}

/// Takes the partial files of a stopped torrent along. What cannot move, for example to another
/// drive, is deleted. `true`: nothing has to be loaded again.
fn move_partials(
    meta: &TorrentMetadata,
    from: &Path,
    to: &Path,
    selected: Option<&[usize]>,
) -> bool {
    let (Ok(old), Ok(new)) = (
        build_layout(meta, from, selected),
        build_layout(meta, to, selected),
    ) else {
        return false;
    };
    let files = old.files.iter().zip(&new.files);
    let mut pairs: Vec<(&Path, &Path)> = files
        .filter(|(old, _)| old.selected)
        .map(|(old, new)| (old.partial_path.as_path(), new.partial_path.as_path()))
        .collect();
    pairs.push((&old.pad_path, &new.pad_path));
    let mut all = true;
    for (old, new) in pairs {
        if !old.exists() {
            continue;
        }
        let parent = new.parent().map_or(Ok(()), std::fs::create_dir_all);
        if parent.is_err() || dm_platform::rename_noreplace(old, new).is_err() {
            all = false;
            let _ = std::fs::remove_file(old);
        }
    }
    // The deepest first. A folder with something else in it stays.
    for inner in inner_folders(meta).iter().rev() {
        for folder in inner
            .ancestors()
            .filter(|part| !part.as_os_str().is_empty())
        {
            let _ = std::fs::remove_dir(from.join(folder));
        }
    }
    all
}
