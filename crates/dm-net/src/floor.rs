//! Ends a transfer that hardly moves. A time limit for each read alone does not do it: one byte
//! every few seconds starts that limit again and again, and the download "runs" for ever.

use std::time::Duration;

use dm_core::error::NetError;
use tokio::time::Instant;

/// A connection that is merely slow brings many times this.
const LEAST_BYTES: usize = 1024;
const WITHIN: Duration = Duration::from_secs(60);

/// Counts the time spent on reading only. Waiting for the speed limit or the disk is not the
/// fault of the server.
#[derive(Debug, Default)]
pub(crate) struct ProgressFloor {
    reading: Duration,
    bytes: usize,
}

impl ProgressFloor {
    /// After each read that began at `since` and brought `bytes`.
    pub(crate) fn passed(&mut self, since: Instant, bytes: usize) -> Result<(), NetError> {
        self.reading += since.elapsed();
        self.bytes += bytes;
        if self.bytes >= LEAST_BYTES {
            *self = Self::default();
        } else if self.reading >= WITHIN {
            return Err(NetError::Timeout(format!(
                "the server sent only {} bytes in {} s",
                self.bytes,
                self.reading.as_secs()
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many reads of `bytes`, each after `pause`, pass; at most 1,000.
    async fn reads(bytes: usize, pause: Duration, between: Duration) -> usize {
        let mut floor = ProgressFloor::default();
        for read in 0..1_000 {
            let since = Instant::now();
            tokio::time::sleep(pause).await;
            if floor.passed(since, bytes).is_err() {
                return read;
            }
            tokio::time::sleep(between).await;
        }
        1_000
    }

    #[tokio::test(start_paused = true)]
    async fn a_trickle_ends_and_a_slow_connection_does_not() {
        let s = Duration::from_secs;
        assert_eq!(reads(1, s(14), s(0)).await, 4);
        assert_eq!(reads(0, s(14), s(0)).await, 4);
        assert_eq!(reads(300, s(14), s(0)).await, 1_000);
        // A low speed limit: the server is quick, we wait.
        assert_eq!(reads(100, Duration::from_millis(1), s(600)).await, 1_000);
    }
}
