//! The speeds of all running downloads, for the total in the windows and in the statistics.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use dm_protocol::v1::{DownloadEvent, DownloadProgressItem, ProgressBatch};
use tokio::sync::broadcast;

use super::now_epoch_ms;

/// Nothing was measured for so long: the download does not count any more.
const STALE: Duration = Duration::from_secs(5);
/// A download that receives data reports at least every two seconds.
const IDLE_AFTER: Duration = Duration::from_secs(3);

struct Last {
    item: DownloadProgressItem,
    at: Instant,
}

#[derive(Clone, Default)]
pub(super) struct Speeds(Arc<Mutex<HashMap<String, Last>>>);

impl Speeds {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Last>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes the progress of one download and tells the windows about it.
    pub(super) fn send(
        &self,
        events: &broadcast::Sender<DownloadEvent>,
        seq: &AtomicU64,
        item: DownloadProgressItem,
    ) {
        self.note(item.clone(), Instant::now());
        let _ = events.send(DownloadEvent::ProgressBatch(ProgressBatch {
            seq: seq.fetch_add(1, Ordering::Relaxed),
            ts_ms: now_epoch_ms(),
            global_bps: self.total(),
            items: vec![item],
        }));
    }

    fn note(&self, item: DownloadProgressItem, at: Instant) {
        self.lock().insert(item.id.clone(), Last { item, at });
    }

    pub(super) fn total(&self) -> u64 {
        self.lock()
            .values()
            .filter(|last| last.at.elapsed() <= STALE)
            .fold(0, |total, last| total.saturating_add(last.item.speed_bps))
    }

    pub(super) fn is_known(&self, id: &str) -> bool {
        self.lock().contains_key(id)
    }

    /// The last progress without its speed, when nothing has arrived since.
    pub(super) fn idle(&self, id: &str) -> Option<DownloadProgressItem> {
        let speeds = self.lock();
        let last = speeds.get(id).filter(|l| l.at.elapsed() >= IDLE_AFTER)?;
        let mut item = last.item.clone();
        item.speed_bps = 0;
        item.eta_secs = None;
        for segment in &mut item.segments {
            segment.bps = 0;
        }
        Some(item)
    }

    pub(super) fn forget(&self, id: &str) {
        self.lock().remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dm_protocol::v1::{ProtocolKind, SegmentProgress};

    fn item(id: &str, speed_bps: u64) -> DownloadProgressItem {
        DownloadProgressItem {
            id: id.to_owned(),
            downloaded_bytes: 70,
            total_bytes: Some(100),
            speed_bps,
            eta_secs: Some(1),
            active_workers: 1,
            protocol: ProtocolKind::Unknown,
            segments: vec![SegmentProgress {
                id: 0,
                start: 0,
                end: 100,
                cursor: 70,
                bps: speed_bps,
            }],
        }
    }

    #[test]
    fn the_total_has_every_download_once() {
        let speeds = Speeds::default();
        speeds.note(item("a", 100), Instant::now());
        assert_eq!(speeds.total(), 100);
        speeds.note(item("b", 50), Instant::now());
        assert_eq!(speeds.total(), 150);
        speeds.note(item("a", 10), Instant::now());
        assert_eq!(speeds.total(), 60);
        speeds.forget("b");
        assert_eq!(speeds.total(), 10);
    }

    #[test]
    fn a_download_without_data_says_so() {
        let speeds = Speeds::default();
        assert!(speeds.idle("a").is_none());
        speeds.note(item("a", 100), Instant::now());
        assert!(speeds.idle("a").is_none(), "it has just received something");
        let Some(before) = Instant::now().checked_sub(IDLE_AFTER) else {
            return;
        };
        speeds.note(item("a", 100), before);
        let idle = speeds.idle("a").expect("nothing for three seconds");
        assert_eq!((idle.downloaded_bytes, idle.speed_bps), (70, 0));
        assert_eq!((idle.eta_secs, idle.segments[0].bps), (None, 0));
    }
}
