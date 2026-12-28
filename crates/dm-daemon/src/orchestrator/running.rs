//! The registry of running downloads. A run stays in it until its task has really ended, so that
//! no second run can start on the same file, however long a slow disk holds the first one.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use dm_core::traits::MetadataStore as _;
use dm_protocol::ErrorCode;
use dm_protocol::v1::{DownloadEvent, DownloadProgressItem, DownloadState, ProtocolKind};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use super::DownloadManager;

/// How often a run is looked at that receives nothing.
const IDLE_LOOK: Duration = Duration::from_secs(1);
/// Waits between the tries to write the last state of a run.
const WRITE_AGAIN: [u64; 5] = [100, 400, 1_000, 3_000, 5_000];

const WAITS_FOR_VPN: &str =
    "The VPN connection is not there. The download goes on by itself when it is back.";

/// Why somebody outside of a run ends it for good.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ending {
    /// The row becomes `Paused`.
    Pause,
    /// Cancelled or deleted. Whoever asked for it writes the row.
    Stop,
}

pub(super) struct RunningTaskEntry {
    pub(super) cancel: CancellationToken,
    pub(super) pause_requested: Arc<AtomicBool>,
    /// The user has chosen a place for the file. Only [`DownloadManager::follow_place`] listens.
    pub(super) place_chosen: Arc<tokio::sync::Notify>,
    /// Cancelled when the task has ended and the entry is gone.
    pub(super) ended: CancellationToken,
    pub(super) ending: Option<Ending>,
    /// It did not end in time. Its place is given to another download.
    given_up: bool,
}

impl RunningTaskEntry {
    pub(super) fn new(cancel: CancellationToken, pause_requested: Arc<AtomicBool>) -> Self {
        Self {
            cancel,
            pause_requested,
            place_chosen: Arc::default(),
            ended: CancellationToken::new(),
            ending: None,
            given_up: false,
        }
    }

    pub(super) fn takes_a_place(&self) -> bool {
        !self.given_up
    }

    fn end(&mut self, ending: Ending) {
        self.ending = Some(ending);
        self.pause_requested
            .store(ending == Ending::Pause, Ordering::SeqCst);
        self.cancel.cancel();
    }
}

/// Downloads that the VPN kill switch has paused. They go on when the interface is back.
#[derive(Default)]
pub(super) struct VpnHold(Mutex<(bool, BTreeSet<String>)>);

impl VpnHold {
    fn lock(&self) -> std::sync::MutexGuard<'_, (bool, BTreeSet<String>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn is_down(&self) -> bool {
        self.lock().0
    }

    /// The user decides about `id` from now on.
    pub(super) fn release(&self, id: &str) {
        self.lock().1.remove(id);
    }

    pub(super) fn release_all(&self) {
        self.lock().1.clear();
    }

    pub(super) fn waiting(&self) -> Vec<String> {
        self.lock().1.iter().cloned().collect()
    }

    fn has(&self, id: &str) -> bool {
        self.lock().1.contains(id)
    }
}

const fn is_over(state: DownloadState) -> bool {
    matches!(
        state,
        DownloadState::Completed | DownloadState::Cancelled | DownloadState::Failed
    )
}

impl DownloadManager {
    /// A run is there that nobody has stopped.
    pub(super) fn is_active(&self, id: &str) -> bool {
        self.running
            .lock()
            .is_ok_and(|m| m.get(id).is_some_and(|run| !run.cancel.is_cancelled()))
    }

    /// Tells the run of `id` to end. `None` when there is no run.
    pub(super) fn end_run(&self, id: &str, ending: Ending) -> Option<CancellationToken> {
        let mut running = self.running.lock().ok()?;
        let entry = running.get_mut(id)?;
        entry.end(ending);
        Some(entry.ended.clone())
    }

    /// Tells the runs to end that `ends` names, except for those that somebody has stopped already.
    pub(super) fn end_runs(
        &self,
        ending: Ending,
        ends: impl Fn(&str) -> bool,
    ) -> Vec<(String, CancellationToken)> {
        let Ok(mut running) = self.running.lock() else {
            return Vec::new();
        };
        running
            .iter_mut()
            .filter(|(id, entry)| entry.ending.is_none() && ends(id))
            .map(|(id, entry)| {
                entry.end(ending);
                (id.clone(), entry.ended.clone())
            })
            .collect()
    }

    /// Waits for the end of a run. `false` when it is still busy at `deadline`, for example with a
    /// drive that does not answer. Such a run does not take a place any more, but it stays known.
    pub(super) async fn has_ended(
        self: &Arc<Self>,
        id: &str,
        ended: &CancellationToken,
        deadline: Instant,
    ) -> bool {
        if tokio::time::timeout_at(deadline, ended.cancelled())
            .await
            .is_ok()
        {
            return true;
        }
        {
            let Ok(mut running) = self.running.lock() else {
                return false;
            };
            // Under the lock: the run leaves and ends in one step.
            if ended.is_cancelled() {
                return true;
            }
            if let Some(entry) = running.get_mut(id) {
                entry.given_up = true;
            }
        }
        warn!(download_id = %id, "a stopped download is still busy with its file");
        self.drain_queue();
        false
    }

    /// The row says `Paused`, unless the download is over.
    pub(super) async fn park(&self, id: &str) -> Result<(), dm_core::error::DbError> {
        let state = self.store.get_download(id).await?.summary.state;
        if state == DownloadState::Paused || is_over(state) {
            return Ok(());
        }
        self.store
            .update_state(id, DownloadState::Paused, false, None, None)
            .await?;
        self.emit_state_change(id, state, DownloadState::Paused);
        Ok(())
    }

    /// The last step of a running download. One that the shutdown has stopped before
    /// [`Self::drain_for_shutdown`] could look is remembered for it.
    pub(super) fn leave_registry(&self, id: &str, ended: &CancellationToken) {
        let Ok(mut running) = self.running.lock() else {
            ended.cancel();
            return;
        };
        let left = running.remove(id);
        ended.cancel();
        // Its queue can have ended the run a second time while it was ending. A mark that stays
        // would hide the next run from its queue.
        self.queues.release(id);
        if left.is_some_and(|entry| entry.ending.is_none())
            && self.shutdown_token.is_cancelled()
            && let Ok(mut stopped) = self.stopped_early.lock()
        {
            stopped.push(id.to_owned());
        }
    }

    /// After a run, before it leaves the registry: its row must not say that it still runs, and a
    /// late end must not undo what the user has done in the meantime.
    pub(super) async fn settle_run(self: &Arc<Self>, id: &str) {
        for wait in WRITE_AGAIN {
            if self.try_settle(id).await.is_ok() || self.shutdown_token.is_cancelled() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
        warn!(download_id = %id, "could not store how a download ended");
    }

    /// The file is complete. A full drive can refuse the row for a moment.
    pub(super) async fn store_completed(
        &self,
        id: &str,
        final_path: &str,
        total_bytes: u64,
        blake3_hex: &str,
    ) -> Result<(), dm_core::error::DbError> {
        for wait in WRITE_AGAIN {
            let stored = self
                .store
                .mark_completed(id, final_path, total_bytes, blake3_hex)
                .await;
            if !matches!(&stored, Err(error) if error.is_retryable()) {
                return stored;
            }
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
        self.store
            .mark_completed(id, final_path, total_bytes, blake3_hex)
            .await
    }

    async fn try_settle(self: &Arc<Self>, id: &str) -> Result<(), dm_core::error::DbError> {
        let state = match self.store.get_download(id).await {
            Ok(detail) => detail.summary.state,
            // Deleted.
            Err(dm_core::error::DbError::NotFound(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        let (ending, given_up) = self
            .running
            .lock()
            .ok()
            .and_then(|m| m.get(id).map(|entry| (entry.ending, entry.given_up)))
            .unwrap_or_default();
        // A new start stands in the line already.
        if self.is_queued(id) {
            if state != DownloadState::Queued && state != DownloadState::Completed {
                self.store
                    .update_state(id, DownloadState::Queued, false, None, None)
                    .await?;
                self.emit_state_change(id, state, DownloadState::Queued);
            }
            return Ok(());
        }
        if ending == Some(Ending::Stop) {
            if given_up && !matches!(state, DownloadState::Cancelled | DownloadState::Completed) {
                self.store
                    .update_state(id, DownloadState::Cancelled, false, None, None)
                    .await?;
                self.emit_state_change(id, state, DownloadState::Cancelled);
            }
            return Ok(());
        }
        let unfinished = matches!(
            state,
            DownloadState::Queued
                | DownloadState::Probing
                | DownloadState::Running
                | DownloadState::Verifying
        );
        if self.vpn.has(id) && (unfinished || state == DownloadState::Paused) {
            self.store
                .update_state(
                    id,
                    DownloadState::Paused,
                    false,
                    Some(ErrorCode::VpnKillSwitchTriggered),
                    Some(WAITS_FOR_VPN.to_owned()),
                )
                .await?;
            self.emit_state_change(id, state, DownloadState::Paused);
            return Ok(());
        }
        // A `Finalizing` row has its complete file; the next start of the program finishes it.
        if !unfinished {
            return Ok(());
        }
        if ending == Some(Ending::Pause) || self.shutdown_token.is_cancelled() {
            return self.park(id).await;
        }
        let message = "The download stopped without a reason. Start it again to go on.";
        self.store
            .update_state(
                id,
                DownloadState::Failed,
                false,
                Some(ErrorCode::InternalError),
                Some(message.to_owned()),
            )
            .await?;
        warn!(download_id = %id, ?state, "a run ended without a result");
        self.emit_state_change(id, state, DownloadState::Failed);
        self.emit(DownloadEvent::DownloadFailed {
            id: id.to_owned(),
            code: ErrorCode::InternalError,
            message: message.to_owned(),
            retryable: true,
        });
        Ok(())
    }

    /// Deletes a partial file again after the end of a run that was still busy with it.
    pub(super) fn remove_after(&self, ended: Option<CancellationToken>, files: Vec<PathBuf>) {
        let Some(ended) = ended.filter(|_| !files.is_empty()) else {
            return;
        };
        tokio::spawn(async move {
            ended.cancelled().await;
            let _ = tokio::task::spawn_blocking(move || {
                for file in files {
                    let _ = std::fs::remove_file(file);
                }
            })
            .await;
        });
    }

    // ----- a run without data ---------------------------------------------------------------

    /// Tells the windows that nothing arrives. Never returns.
    pub(super) async fn tell_when_idle(&self, id: &str) {
        let mut look = tokio::time::interval(IDLE_LOOK);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (mut quiet_ticks, mut position) = (0u8, 0);
        loop {
            look.tick().await;
            if let Some(item) = self.speeds.idle(id) {
                self.send_progress(item);
                continue;
            }
            if self.speeds.is_known(id) {
                continue;
            }
            // No progress was sent since the start. The first one can take two seconds.
            let here = self.meter(id).position();
            if here != position {
                (quiet_ticks, position) = (0, here);
            }
            quiet_ticks = quiet_ticks.saturating_add(1);
            if quiet_ticks < 5 {
                continue;
            }
            let Ok(detail) = self.store.get_download(id).await else {
                continue;
            };
            if detail.summary.state == DownloadState::Running && !self.speeds.is_known(id) {
                self.send_progress(DownloadProgressItem {
                    id: id.to_owned(),
                    downloaded_bytes: detail.summary.downloaded_bytes,
                    total_bytes: detail.summary.total_bytes,
                    speed_bps: 0,
                    eta_secs: None,
                    active_workers: 0,
                    protocol: ProtocolKind::Unknown,
                    segments: Vec::new(),
                });
            }
        }
    }

    fn send_progress(&self, item: DownloadProgressItem) {
        self.speeds.send(&self.events_tx, &self.progress_seq, item);
    }

    // ----- VPN kill switch ------------------------------------------------------------------

    /// Pauses every active download when the VPN kill switch trips. Nothing starts from the line
    /// until [`Self::vpn_is_back`].
    pub fn pause_active_for_kill_switch(&self, reason: &str) {
        self.interrupt_sharing();
        let mut stopped = Vec::new();
        if let Ok(running) = self.running.lock() {
            let mut hold = self.vpn.lock();
            hold.0 = true;
            for (id, entry) in running.iter().filter(|(_, e)| e.ending.is_none()) {
                hold.1.insert(id.clone());
                entry.pause_requested.store(true, Ordering::SeqCst);
                entry.cancel.cancel();
                stopped.push(id.clone());
            }
        }
        for id in stopped {
            let _ = self.events_tx.send(DownloadEvent::DownloadFailed {
                id,
                code: ErrorCode::VpnKillSwitchTriggered,
                message: reason.to_owned(),
                retryable: true,
            });
        }
    }

    pub fn vpn_is_down(&self) -> bool {
        self.vpn.is_down()
    }

    /// A dial was refused because the interface is gone. `false` when the interface is there, so
    /// that waiting for it would not help.
    pub(super) async fn hold_for_vpn(&self, id: &str, from: DownloadState) -> bool {
        if !self.kill_switch_is_tripped().await {
            return false;
        }
        {
            let mut hold = self.vpn.lock();
            hold.0 = true;
            hold.1.insert(id.to_owned());
        }
        let paused = self
            .store
            .update_state(
                id,
                DownloadState::Paused,
                false,
                Some(ErrorCode::VpnKillSwitchTriggered),
                Some(WAITS_FOR_VPN.to_owned()),
            )
            .await;
        if paused.is_ok() {
            self.emit_state_change(id, from, DownloadState::Paused);
        }
        true
    }

    /// The interface is there, or the kill switch is off. What it has paused goes on.
    pub async fn vpn_is_back(self: &Arc<Self>) {
        let waiting = {
            let mut hold = self.vpn.lock();
            if !hold.0 {
                return;
            }
            hold.0 = false;
            std::mem::take(&mut hold.1)
        };
        info!(
            downloads = waiting.len(),
            "the VPN interface is back: downloads go on"
        );
        for id in waiting {
            // First: a run that ends in between has written its last state.
            let ends = self.running.lock().is_ok_and(|m| {
                m.get(&id)
                    .is_some_and(|e| e.ending.is_none() && e.cancel.is_cancelled())
            });
            let state = self.store.get_download(&id).await.map(|d| d.summary.state);
            if matches!(state, Ok(DownloadState::Paused)) || ends {
                if let Ok(state @ DownloadState::Paused) = state
                    && self
                        .store
                        .update_state(&id, DownloadState::Queued, false, None, None)
                        .await
                        .is_ok()
                {
                    self.emit_state_change(&id, state, DownloadState::Queued);
                }
                self.spawn_download_runner(id, false);
            }
        }
        self.drain_queue();
    }
}

/// Runs of `running` that take a place.
pub(super) fn places_taken(running: &HashMap<String, RunningTaskEntry>) -> usize {
    running.values().filter(|e| e.takes_a_place()).count()
}

#[cfg(test)]
mod tests {
    use dm_db::NewDownloadRecord;
    use dm_ipc::DaemonService as _;
    use dm_protocol::v1::{CancelRequest, ResumeRequest};

    use super::super::{DaemonServiceAdapter, remote_refresh_tests::manager};
    use super::*;

    /// A row that says `Running`, and a run in the registry that ends only when the test says so.
    async fn busy_run(
        mgr: &Arc<DownloadManager>,
        folder: &std::path::Path,
    ) -> (String, CancellationToken) {
        let id = "0190a0a0-0000-7000-8000-000000000001".to_owned();
        mgr.store
            .insert_download(NewDownloadRecord {
                id: Some(id.clone()),
                state: DownloadState::Running,
                scheme: "http".to_owned(),
                original_url: "http://127.0.0.1:9/file.bin".to_owned(),
                referrer_url: None,
                source_title: None,
                filename: "file.bin".to_owned(),
                dest_dir: folder.to_string_lossy().into_owned(),
                final_path: None,
                temp_path: None,
                total_bytes: Some(10),
                priority_mode: dm_protocol::v1::PriorityMode::NormalSegmented,
                expected_checksum: None,
                category: "Other".to_owned(),
                tags: Vec::new(),
                notes: String::new(),
            })
            .await
            .expect("row");
        let entry = RunningTaskEntry::new(CancellationToken::new(), Arc::default());
        let ended = entry.ended.clone();
        mgr.running
            .lock()
            .expect("registry")
            .insert(id.clone(), entry);
        (id, ended)
    }

    async fn state(mgr: &DownloadManager, id: &str) -> DownloadState {
        mgr.store.get_download(id).await.expect("row").summary.state
    }

    /// What the task of a run does at its end.
    async fn end(mgr: &Arc<DownloadManager>, id: &str, ended: &CancellationToken) {
        mgr.settle_run(id).await;
        mgr.leave_registry(id, ended);
        mgr.drain_queue();
    }

    #[tokio::test]
    async fn no_second_run_starts_while_the_first_one_still_holds_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mgr = manager(dir.path()).await;
        let service = DaemonServiceAdapter(Arc::clone(&mgr));
        let (id, ended) = busy_run(&mgr, dir.path()).await;

        service.pause(id.clone()).await.expect("pause");
        assert_eq!(state(&mgr, &id).await, DownloadState::Paused);
        assert!(!mgr.is_active(&id));
        {
            let running = mgr.running.lock().expect("registry");
            assert!(running.contains_key(&id), "the old run is still known");
            assert_eq!(places_taken(&running), 0, "others may start");
        }

        service
            .resume(id.clone(), ResumeRequest::default())
            .await
            .expect("resume");
        assert!(mgr.is_queued(&id), "it waits for the end of the old run");
        assert!(!mgr.is_active(&id), "no second run");
        assert_eq!(state(&mgr, &id).await, DownloadState::Queued);

        // The old run writes its own last state, late.
        mgr.store
            .update_state(&id, DownloadState::Paused, false, None, None)
            .await
            .expect("late pause");
        end(&mgr, &id, &ended).await;
        assert!(!mgr.is_queued(&id));
        assert_ne!(state(&mgr, &id).await, DownloadState::Paused);
        mgr.shutdown_token.cancel();
    }

    #[tokio::test]
    async fn a_late_end_does_not_undo_a_cancel() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mgr = manager(dir.path()).await;
        let service = DaemonServiceAdapter(Arc::clone(&mgr));
        let (id, ended) = busy_run(&mgr, dir.path()).await;
        let request = CancelRequest {
            delete_partial: false,
        };
        service.cancel(id.clone(), request).await.expect("cancel");
        assert_eq!(state(&mgr, &id).await, DownloadState::Cancelled);
        mgr.store
            .update_state(&id, DownloadState::Paused, false, None, None)
            .await
            .expect("late pause");
        end(&mgr, &id, &ended).await;
        assert_eq!(state(&mgr, &id).await, DownloadState::Cancelled);
    }

    #[tokio::test]
    async fn a_run_without_a_result_does_not_say_that_it_still_runs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mgr = manager(dir.path()).await;
        let (id, ended) = busy_run(&mgr, dir.path()).await;
        end(&mgr, &id, &ended).await;
        let detail = mgr.store.get_download(&id).await.expect("row");
        assert_eq!(detail.summary.state, DownloadState::Failed);
        assert!(detail.error_message.is_some());
    }
}
