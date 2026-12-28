//! What a transfer gets from the daemon: its speed limit, and somebody who wants to know how far
//! it is.

use std::sync::Arc;
use std::time::Duration;

use dm_core::error::NetError;
use dm_net::BandwidthPacer;
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;

/// How long a server may take for one answer.
pub(crate) const STEP_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a server may send nothing in the middle of a file.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// A server that sends less than this in [`FLOOR_TIME`] would keep a transfer for ever.
const FLOOR_BYTES: usize = 1024;
const FLOOR_TIME: Duration = Duration::from_secs(60);

/// Gets the bytes that are there and the size, when it is known.
pub type Progress = Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Hooks {
    pub pacer: Option<Arc<BandwidthPacer>>,
    pub progress: Option<Progress>,
}

impl std::fmt::Debug for Hooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hooks")
            .field("pacer", &self.pacer)
            .field("progress", &self.progress.is_some())
            .finish()
    }
}

impl Hooks {
    pub(crate) fn report(&self, done: u64, total: Option<u64>) {
        if let Some(progress) = &self.progress {
            progress(done, total);
        }
    }

    /// The next piece, at the allowed speed. Empty at the end of the file. `None` when `cancel`
    /// came first, also while the server is silent. A server that sends nothing, or next to
    /// nothing, is an error. The wait for the speed limit does not count for that: it can last
    /// hours.
    pub(crate) async fn read(
        &self,
        from: &mut (impl AsyncRead + Unpin),
        buf: &mut [u8],
        floor: &mut ProgressFloor,
        cancel: &CancellationToken,
    ) -> Option<Result<usize, NetError>> {
        let asked = Instant::now();
        let read = timeout(IDLE_TIMEOUT, from.read(buf));
        let bytes = match cancel.run_until_cancelled(read).await? {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(err)) => return Some(Err(NetError::Transport(err.to_string()))),
            Err(_) => return Some(Err(no_answer(IDLE_TIMEOUT))),
        };
        if bytes > 0
            && let Err(err) = floor.count(bytes, asked.elapsed())
        {
            return Some(Err(err));
        }
        if let Some(pacer) = &self.pacer {
            cancel.run_until_cancelled(pacer.take(bytes)).await?;
        }
        Some(Ok(bytes))
    }
}

/// Notices a server that sends a few bytes now and then, which no idle timeout ends.
#[derive(Default)]
pub(crate) struct ProgressFloor {
    bytes: usize,
    reading: Duration,
}

impl ProgressFloor {
    /// Counts a piece and the time its read took.
    fn count(&mut self, bytes: usize, took: Duration) -> Result<(), NetError> {
        self.bytes += bytes;
        self.reading += took;
        if self.bytes >= FLOOR_BYTES {
            *self = Self::default();
        } else if self.reading >= FLOOR_TIME {
            return Err(NetError::Timeout(format!(
                "only {} bytes came in {} s",
                self.bytes,
                self.reading.as_secs()
            )));
        }
        Ok(())
    }
}

/// Does one step of a connection. Ends with an error when `cancel` comes or `limit` is over.
pub(crate) async fn step<T, F, E: From<NetError> + From<F>>(
    cancel: &CancellationToken,
    limit: Duration,
    work: impl Future<Output = Result<T, F>>,
) -> Result<T, E> {
    match cancel.run_until_cancelled(timeout(limit, work)).await {
        None => Err(NetError::Cancelled.into()),
        Some(Err(_)) => Err(no_answer(limit).into()),
        Some(Ok(done)) => Ok(done?),
    }
}

fn no_answer(limit: Duration) -> NetError {
    NetError::Timeout(format!("nothing came for {} s", limit.as_secs()))
}

/// A connection can end like a file does. The size says which one it was.
pub(crate) fn check_end(done: u64, size: Option<u64>) -> Result<(), NetError> {
    match size {
        Some(size) if done < size => Err(NetError::Transport(format!(
            "the connection ended after {done} of {size} bytes"
        ))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt as _;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_read_keeps_to_the_limit_and_ends_when_it_is_cancelled() {
        let pacer = Arc::new(BandwidthPacer::default());
        pacer.set_limit(Some(1_000));
        let hooks = Hooks {
            pacer: Some(pacer),
            progress: None,
        };
        let cancel = CancellationToken::new();
        let started = tokio::time::Instant::now();
        let mut source: &[u8] = &[7; 5_000];
        let mut buf = [0; 1_000];
        let mut floor = ProgressFloor::default();
        while let Some(Ok(1..)) = hooks.read(&mut source, &mut buf, &mut floor, &cancel).await {}
        // The last piece is not waited for.
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(3_800), "{took:?}");

        let (mut silent, _other_end) = tokio::io::duplex(8);
        cancel.cancel();
        let read = hooks.read(&mut silent, &mut buf, &mut floor, &cancel);
        assert!(read.await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_server_is_an_error_but_a_hold_is_not() {
        let pacer = Arc::new(BandwidthPacer::default());
        pacer.set_limit(Some(0));
        let hooks = Hooks {
            pacer: Some(Arc::clone(&pacer)),
            progress: None,
        };
        let cancel = CancellationToken::new();
        let (mut client, mut server) = tokio::io::duplex(8);
        let mut buf = [0; 8];
        let mut floor = ProgressFloor::default();
        let _ = server.write_all(b"x").await;
        let started = Instant::now();
        let release = async {
            tokio::time::sleep(Duration::from_hours(3)).await;
            pacer.set_limit(None);
        };
        let read = hooks.read(&mut client, &mut buf, &mut floor, &cancel);
        let (read, ()) = tokio::join!(read, release);
        assert_eq!(read, Some(Ok(1)));
        assert!(started.elapsed() >= Duration::from_hours(3));

        let started = Instant::now();
        let read = hooks.read(&mut client, &mut buf, &mut floor, &cancel);
        let read = timeout(Duration::from_secs(600), read).await;
        assert!(
            matches!(read, Ok(Some(Err(NetError::Timeout(_))))),
            "{read:?}"
        );
        assert_eq!(started.elapsed(), IDLE_TIMEOUT);
    }

    /// Reads from a server that sends `piece` every `pause`, until it fails or an hour is over.
    async fn read_slowly(piece: usize, pause: Duration) -> Option<(NetError, Duration)> {
        let (mut client, mut server) = tokio::io::duplex(4_096);
        let sender = tokio::spawn(async move {
            while server.write_all(&vec![7; piece]).await.is_ok() {
                tokio::time::sleep(pause).await;
            }
        });
        let started = Instant::now();
        let mut buf = [0; 4_096];
        let mut floor = ProgressFloor::default();
        let cancel = CancellationToken::new();
        let hooks = Hooks::default();
        let mut failed = None;
        while failed.is_none() && started.elapsed() < Duration::from_secs(3_600) {
            let read = hooks.read(&mut client, &mut buf, &mut floor, &cancel);
            failed = read.await.and_then(Result::err);
        }
        sender.abort();
        failed.map(|error| (error, started.elapsed()))
    }

    #[tokio::test(start_paused = true)]
    async fn a_trickle_is_an_error_but_a_slow_connection_is_not() {
        let trickle = read_slowly(1, Duration::from_secs(14)).await;
        assert!(
            matches!(&trickle, Some((NetError::Timeout(_), took)) if took.as_secs() < 80),
            "{trickle:?}"
        );
        // Just above the floor.
        assert_eq!(read_slowly(512, Duration::from_secs(29)).await, None);
        assert_eq!(read_slowly(20, Duration::from_secs(1)).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_step_ends_when_its_time_is_over_or_it_is_cancelled() {
        let cancel = CancellationToken::new();
        let silent = || std::future::pending::<Result<(), NetError>>();
        let late: Result<(), NetError> = step(&cancel, STEP_TIMEOUT, silent()).await;
        assert!(matches!(late, Err(NetError::Timeout(_))), "{late:?}");
        cancel.cancel();
        let stopped: Result<(), NetError> = step(&cancel, STEP_TIMEOUT, silent()).await;
        assert_eq!(stopped, Err(NetError::Cancelled));
    }
}
