//! Downloads that once stood still, failed or stopped although they could go on. Real daemon, real
//! sockets, and a small server whose behaviour depends on the path.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dm_daemon::{DaemonConfig, DaemonRuntime};
use dm_ipc::IpcClient;
use dm_platform::{AppDirs, resolve_app_dirs};
use dm_protocol::v1::{
    CancelRequest, DownloadDetail, DownloadEvent, DownloadState, EnqueueRequest,
    NetworkSettingsDto, PriorityMode, ResumeRequest, SettingsPatch,
};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

const SIZE: usize = 3 * 1024 * 1024 + 77;

fn content() -> Vec<u8> {
    (0..SIZE)
        .map(|i| u8::try_from((i / 1000 + i) % 251).unwrap_or(0))
        .collect()
}

#[derive(Default)]
struct Site {
    /// `/stall/`: sends nothing more until this is set.
    go_on: AtomicBool,
    /// `/tail/`: requests for a part of the file.
    parts: AtomicUsize,
    refused: AtomicUsize,
}

async fn answer(mut tcp: TcpStream, site: Arc<Site>) -> std::io::Result<()> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(tcp.read_u8().await?);
    }
    let head = String::from_utf8_lossy(&head).to_lowercase();
    let mut first = head.split_whitespace();
    let is_head = first.next() == Some("head");
    let path = first.next().unwrap_or_default().to_owned();
    let tag = if path.contains("weak") {
        "etag: W/\"v1\"\r\nlast-modified: Mon, 01 Jan 2024 00:00:00 GMT"
    } else {
        "etag: \"v1\""
    };
    // A server must not take a weak tag for the same file, so it sends the whole one.
    let mismatch = head.lines().any(|l| l.starts_with("if-range: w/"));
    let range = head
        .lines()
        .find_map(|l| l.strip_prefix("range: bytes="))
        .and_then(|r| r.split_once('-'))
        .filter(|_| !mismatch)
        .map(|(a, b)| {
            let start: usize = a.trim().parse().unwrap_or(0);
            let end: usize = b.trim().parse().unwrap_or(SIZE - 1).min(SIZE - 1);
            (start, end)
        });
    let (start, end) = range.unwrap_or((0, SIZE - 1));
    let is_part = !is_head && end - start > 100_000;
    let earlier = if is_part && path.contains("tail") {
        site.parts.fetch_add(1, Ordering::SeqCst)
    } else {
        0
    };
    if earlier > 0 {
        site.refused.fetch_add(1, Ordering::SeqCst);
        return tcp
            .write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .await;
    }
    let status = range.map_or_else(
        || "200 OK".to_owned(),
        |_| format!("206 Partial Content\r\ncontent-range: bytes {start}-{end}/{SIZE}"),
    );
    let text = format!(
        "HTTP/1.1 {status}\r\naccept-ranges: bytes\r\ncontent-length: {}\r\ncontent-type: application/octet-stream\r\n{tag}\r\nconnection: close\r\n\r\n",
        end + 1 - start
    );
    tcp.write_all(text.as_bytes()).await?;
    if is_head {
        return Ok(());
    }
    let data = content();
    for (i, chunk) in data[start..=end].chunks(64 * 1024).enumerate() {
        if is_part && i == 12 {
            if path.contains("tail") {
                tokio::time::sleep(Duration::from_secs(6)).await;
            }
            while path.contains("stall") && !site.go_on.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        tcp.write_all(chunk).await?;
        if path.contains("slow") {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    }
    tcp.shutdown().await
}

struct Fixture {
    addr: SocketAddr,
    site: Arc<Site>,
    client: IpcClient,
    runtime: DaemonRuntime,
    _dest: TempDir,
    _root: TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let site = Arc::new(Site::default());
        let shared = Arc::clone(&site);
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(answer(tcp, Arc::clone(&shared)));
            }
        });
        let root = TempDir::new().expect("root");
        let dest = TempDir::new().expect("dest");
        let dirs: AppDirs = resolve_app_dirs(Some(root.path()), None).expect("dirs");
        let mut config = DaemonConfig::from_app_dirs(dirs.clone());
        config.default_dest_dir = dest.path().to_path_buf();
        let runtime = DaemonRuntime::start(config).await.expect("start");
        let client = IpcClient::from_app_dirs(&dirs).expect("client");
        let deadline = Instant::now() + Duration::from_secs(5);
        while client.health().await.is_err() {
            assert!(Instant::now() < deadline, "the daemon does not answer");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        Self {
            addr,
            site,
            client,
            runtime,
            _dest: dest,
            _root: root,
        }
    }

    async fn add(&self, path: &str, max_conns: u8) -> String {
        let request = EnqueueRequest {
            url: format!("http://{}{path}", self.addr),
            referrer_url: None,
            source_title: None,
            headers: BTreeMap::new(),
            dest_dir: None,
            filename: None,
            priority_mode: PriorityMode::NormalSegmented,
            expected_checksum: None,
            proxy: None,
            max_conns: Some(max_conns),
            max_bps: None,
            allow_private_network: true,
            start_paused: false,
            tags: Vec::new(),
            notes: None,
            allowed_hosts: None,
            idempotency_key: None,
            scheme: dm_protocol::v1::SchemeOptions::default(),
        };
        self.client.enqueue(&request).await.expect("enqueue").id
    }

    async fn get(&self, id: &str) -> DownloadDetail {
        self.client.get_download(id).await.expect("get")
    }

    async fn until(&self, id: &str, what: &str, done: impl Fn(&DownloadDetail) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let now = self.get(id).await;
            if done(&now) {
                return;
            }
            let state = now.summary.state;
            assert!(
                !matches!(
                    state,
                    DownloadState::Failed | DownloadState::AwaitingRefresh
                ) && Instant::now() < deadline,
                "{what}: {:?} {:?}",
                now.summary,
                now.error_message
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    async fn complete(&self, id: &str) {
        self.until(id, "complete", |d| {
            d.summary.state == DownloadState::Completed
        })
        .await;
        let path = self.get(id).await.summary.final_path.expect("final path");
        assert!(
            std::fs::read(path).expect("file") == content(),
            "the file has other bytes"
        );
    }

    async fn vpn(&self, there: bool) {
        self.client
            .update_network_settings(&NetworkSettingsDto {
                bind_interface: (!there).then(|| "downdeck-no-such-vpn0".to_owned()),
                vpn_kill_switch: !there,
                ..NetworkSettingsDto::default()
            })
            .await
            .expect("network settings");
    }

    async fn stop(self) {
        self.runtime.shutdown.cancel();
        self.runtime.wait_and_shutdown().await.expect("stop");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_second_connection_does_not_stop_the_first_one() {
    let fx = Fixture::new().await;
    let id = fx.add("/tail/file.bin", 1).await;
    fx.complete(&id).await;
    assert!(
        fx.site.refused.load(Ordering::SeqCst) > 0,
        "the slow end never had a second connection, so this proves nothing"
    );
    fx.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_weak_tag_does_not_stop_a_download_in_parts() {
    let fx = Fixture::new().await;
    let id = fx.add("/weak/slow/file.bin", 2).await;
    fx.until(&id, "some bytes", |d| {
        d.summary.downloaded_bytes > 1_200_000
    })
    .await;
    fx.client.pause(&id).await.expect("pause");
    assert_eq!(fx.get(&id).await.summary.state, DownloadState::Paused);
    fx.client
        .resume(&id, ResumeRequest::default())
        .await
        .expect("resume");
    fx.complete(&id).await;
    fx.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_windows_hear_that_nothing_arrives() {
    let fx = Fixture::new().await;
    let mut events = fx.client.subscribe_events(None).await.expect("events");
    let id = fx.add("/stall/file.bin", 1).await;
    let quiet = tokio::time::timeout(Duration::from_secs(20), async {
        let mut before = None;
        while let Some(event) = events.next_event().await.expect("event") {
            let DownloadEvent::ProgressBatch(batch) = event else {
                continue;
            };
            for item in batch.items.iter().filter(|item| item.id == id) {
                if item.speed_bps == 0 && before == Some(item.downloaded_bytes) {
                    return item.downloaded_bytes;
                }
                before = Some(item.downloaded_bytes);
            }
        }
        panic!("the events ended");
    })
    .await
    .expect("nobody said that the download stands still");
    assert!(quiet < SIZE as u64);
    fx.site.go_on.store(true, Ordering::SeqCst);
    fx.complete(&id).await;
    fx.stop().await;
}

/// The small window with the progress closes with this message.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_windows_hear_of_a_cancelled_download_and_of_nothing_after_it() {
    let fx = Fixture::new().await;
    for path in ["/slow/file.bin", "/stall/file.bin"] {
        let mut events = fx.client.subscribe_events(None).await.expect("events");
        let id = fx.add(path, 2).await;
        fx.until(&id, "some bytes", |d| d.summary.downloaded_bytes > 0)
            .await;
        let request = CancelRequest {
            delete_partial: true,
        };
        fx.client.cancel(&id, request).await.expect("cancel");
        let mut states = Vec::new();
        while let Ok(event) =
            tokio::time::timeout(Duration::from_secs(4), events.next_event()).await
        {
            if let Some(DownloadEvent::StateChanged {
                id: of, from, to, ..
            }) = event.expect("event")
                && of == id
            {
                states.push((from, to));
            }
            if states.len() > 20 {
                break;
            }
        }
        let (from, to) = states.last().expect("no message at all");
        assert_eq!(*to, DownloadState::Cancelled, "{path}: {states:?}");
        assert_ne!(*from, DownloadState::Cancelled, "{path}: {states:?}");
    }
    fx.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn downloads_go_on_by_themselves_when_the_vpn_is_back() {
    let fx = Fixture::new().await;
    fx.client
        .update_settings(&SettingsPatch {
            max_concurrent_downloads: Some(1),
            ..SettingsPatch::default()
        })
        .await
        .expect("settings");
    let runs = fx.add("/slow/one.bin", 1).await;
    let waits = fx.add("/slow/two.bin", 1).await;
    fx.until(&runs, "some bytes", |d| d.summary.downloaded_bytes > 0)
        .await;
    assert_eq!(fx.get(&waits).await.summary.state, DownloadState::Queued);

    fx.vpn(false).await;
    fx.until(&runs, "paused", |d| {
        d.summary.state == DownloadState::Paused && d.error_message.is_some()
    })
    .await;
    // Longer than the watcher needs for its next look.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(fx.get(&runs).await.summary.state, DownloadState::Paused);
    assert_eq!(
        fx.get(&waits).await.summary.state,
        DownloadState::Queued,
        "a waiting download must not be tried without the VPN"
    );

    fx.vpn(true).await;
    fx.complete(&runs).await;
    fx.complete(&waits).await;
    fx.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pause_by_the_user_outlives_the_vpn() {
    let fx = Fixture::new().await;
    let id = fx.add("/slow/one.bin", 1).await;
    fx.until(&id, "some bytes", |d| d.summary.downloaded_bytes > 0)
        .await;
    fx.vpn(false).await;
    fx.until(&id, "paused", |d| d.summary.state == DownloadState::Paused)
        .await;
    fx.client.pause(&id).await.expect("pause");
    fx.vpn(true).await;
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(fx.get(&id).await.summary.state, DownloadState::Paused);
    fx.stop().await;
}
