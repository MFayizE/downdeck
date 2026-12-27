//! Magnet links and sharing, with peers and a tracker on this computer.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dm_net::proxy::encode_base64;
use dm_protocol::v1::{
    ChecksumAlgo, ChecksumSpec, DownloadState, EnqueueRequest, RelinkRequest, ResumeRequest,
    SettingsPatch, TorrentActivity, TorrentEnqueueRequest, TorrentStatus,
};
use tokio::sync::watch;

use crate::support::Bed;
use crate::swarm::{BLOCK, KIB, Peer, Takes, Torrent, nobody, tracker, until};

const LONG: Duration = Duration::from_secs(60);
const SIZE: usize = 5 * 32 * KIB + 1000;

fn small() -> Arc<Torrent> {
    Torrent::new(&[SIZE], 32 * KIB, false)
}

fn request(bed: &Bed, torrent: String, seed_ratio: f64) -> TorrentEnqueueRequest {
    TorrentEnqueueRequest {
        magnet_or_torrent_b64: torrent,
        dest_dir: Some(bed.files().to_string_lossy().into_owned()),
        selected_files: None,
        seed_ratio,
        allow_lan_peers: true,
        allow_private_network: true,
    }
}

fn file_of(torrent: &Torrent, tracker: &str) -> String {
    let head = format!("d8:announce{}:{tracker}4:info", tracker.len());
    encode_base64(&[head.as_bytes(), &torrent.info, b"e"].concat())
}

fn link_of(torrent: &Torrent, tracker: &str) -> String {
    format!("{}&dn=A%20name&tr={tracker}", torrent.magnet())
}

fn ratio(seed_ratio: f64) -> ResumeRequest {
    ResumeRequest {
        seed_ratio: Some(seed_ratio),
        ..ResumeRequest::default()
    }
}

fn resume_dir(bed: &Bed) -> PathBuf {
    let dirs = dm_platform::resolve_app_dirs(Some(&bed.root.path().join("portable")), None);
    dirs.expect("folders").root_dir.join("resume")
}

async fn status(bed: &Bed, id: &str) -> TorrentStatus {
    bed.detail(id).await.summary.torrent.expect("a torrent")
}

async fn until_activity(bed: &Bed, id: &str, wanted: TorrentActivity) {
    let start = std::time::Instant::now();
    while status(bed, id).await.activity != wanted {
        assert!(start.elapsed() < LONG, "never {wanted:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_magnet_link_survives_a_pause_and_a_restart_and_is_loaded() {
    let mut bed = Bed::new().await;
    let torrent = small();
    let peer = Peer::new(&torrent).start().await;
    // Nobody has the details at first.
    let (away, here) = (nobody().await, peer.addr);
    let tracker = tracker(vec![vec![away], vec![away], vec![here]]).await;
    let link = link_of(&torrent, &tracker.url);
    let id = bed.client.enqueue_torrent(&request(&bed, link, 0.0)).await;
    let id = id.expect("magnet").id;
    let row = bed.detail(&id).await.summary;
    assert_eq!((row.filename.as_str(), row.total_bytes), ("A name", None));

    bed.client.pause(&id).await.expect("pause");
    bed.until(&id, DownloadState::Paused, LONG).await;
    assert_eq!(status(&bed, &id).await.activity, TorrentActivity::Idle);
    bed.restart().await;
    bed.client
        .resume(&id, ResumeRequest::default())
        .await
        .expect("resume");
    bed.until(&id, DownloadState::Completed, LONG).await;

    let row = bed.detail(&id).await.summary;
    assert_eq!(
        (row.filename.as_str(), row.total_bytes, row.downloaded_bytes),
        ("data", Some(SIZE as u64), SIZE as u64)
    );
    let loaded = std::fs::read(bed.files().join("data")).expect("file");
    assert!(loaded == torrent.data);
    let kept = |kind: &str| resume_dir(&bed).join(format!("{id}.{kind}"));
    assert!(kept("torrent").is_file());
    assert!(!kept("magnet").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_row_says_that_the_details_are_fetched() {
    let bed = Bed::new().await;
    let torrent = small();
    let mut peer = Peer::new(&torrent);
    // Connected, but without the details.
    peer.says = vec![0, 0, 0, 0];
    let peer = peer.start().await;
    let tracker = tracker(vec![vec![peer.addr]]).await;
    let link = link_of(&torrent, &tracker.url);
    let id = bed.client.enqueue_torrent(&request(&bed, link, 0.0)).await;
    let id = id.expect("magnet").id;
    until_activity(&bed, &id, TorrentActivity::FetchingDetails).await;
    let twice = request(&bed, link_of(&torrent, &tracker.url), 0.0);
    let twice = bed.client.enqueue_torrent(&twice).await.unwrap_err();
    assert!(twice.to_string().contains("in the list already"), "{twice}");
    bed.client.delete_download(&id, true).await.expect("delete");
    let left = std::fs::read_dir(bed.files()).expect("folder").count();
    assert_eq!(left, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sharing_goes_on_after_a_restart_until_the_ratio_is_reached() {
    let mut bed = Bed::new().await;
    let torrent = small();
    let giver = Peer::new(&torrent).start().await;
    let taker = Peer::taker(&torrent, Takes::Politely).start().await;
    let (tell, names) = watch::channel(vec![giver.addr]);
    let tracker = changing_tracker(names).await;
    let file = file_of(&torrent, &tracker);
    let id = bed.client.enqueue_torrent(&request(&bed, file, 1.0)).await;
    let id = id.expect("torrent").id;
    bed.until(&id, DownloadState::Completed, LONG).await;
    until_activity(&bed, &id, TorrentActivity::Sharing).await;
    let before = status(&bed, &id).await;
    assert_eq!(
        (before.uploaded_bytes, before.share_goal_bytes),
        (0, SIZE as u64)
    );
    // It has no place in the line.
    assert_eq!(bed.client.stats().await.expect("stats").active, 0);

    bed.restart().await;
    assert_eq!(status(&bed, &id).await.activity, TorrentActivity::Sharing);
    tell.send_replace(vec![taker.addr]);
    until_activity(&bed, &id, TorrentActivity::Idle).await;
    assert_eq!(status(&bed, &id).await.uploaded_bytes, SIZE as u64);
    assert_eq!(
        bed.detail(&id).await.summary.state,
        DownloadState::Completed
    );
    taker.seen.assert_right(&torrent);

    // As much as that was shared already, but more is possible.
    let same = bed.client.resume(&id, ratio(1.0)).await.unwrap_err();
    assert!(same.to_string().contains("that much"), "{same}");
    bed.client.resume(&id, ratio(3.0)).await.expect("more");
    assert_eq!(status(&bed, &id).await.activity, TorrentActivity::Sharing);
    bed.restart().await;
    let after = status(&bed, &id).await;
    assert_eq!(after.activity, TorrentActivity::Sharing);
    assert!(after.uploaded_bytes >= SIZE as u64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sharing_stops_when_the_user_says_so_and_the_files_can_go() {
    let bed = Bed::new().await;
    let torrent = small();
    let giver = Peer::new(&torrent).start().await;
    let tracker = tracker(vec![vec![giver.addr]]).await;
    let file = file_of(&torrent, &tracker.url);
    let id = bed.client.enqueue_torrent(&request(&bed, file, 0.0)).await;
    let id = id.expect("torrent").id;
    bed.until(&id, DownloadState::Completed, LONG).await;
    // Nothing is shared unless the user asks for it.
    let quiet = status(&bed, &id).await;
    assert_eq!(
        (quiet.activity, quiet.share_goal_bytes),
        (TorrentActivity::Idle, 0)
    );

    bed.client.resume(&id, ratio(2.0)).await.expect("share");
    assert_eq!(status(&bed, &id).await.activity, TorrentActivity::Sharing);
    bed.client.pause(&id).await.expect("stop");
    assert_eq!(status(&bed, &id).await.activity, TorrentActivity::Idle);
    assert_eq!(
        bed.detail(&id).await.summary.state,
        DownloadState::Completed
    );

    bed.client.resume(&id, ratio(2.0)).await.expect("share");
    bed.client.delete_download(&id, true).await.expect("delete");
    assert!(!bed.files().join("data").exists());
    let wrong = request(&bed, link_of(&torrent, &tracker.url), -1.0);
    assert!(bed.client.enqueue_torrent(&wrong).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_torrent_can_be_loaded_again_when_its_files_are_gone() {
    let bed = Bed::new().await;
    let torrent = small();
    let peer = Peer::new(&torrent).start().await;
    let tracker = tracker(vec![vec![peer.addr]]).await;
    let link = link_of(&torrent, &tracker.url);
    let id = bed.client.enqueue_torrent(&request(&bed, link, 0.0)).await;
    let id = id.expect("magnet").id;
    bed.until(&id, DownloadState::Completed, LONG).await;

    let again = ResumeRequest {
        restart_from_zero: true,
        ..ResumeRequest::default()
    };
    let refused = bed.client.resume(&id, again.clone()).await.unwrap_err();
    assert!(refused.to_string().contains("already"), "{refused}");
    std::fs::remove_file(bed.files().join("data")).expect("remove");
    bed.client.resume(&id, again).await.expect("again");
    let path = bed.files().join("data");
    until("the file is there again", || path.is_file()).await;
    assert!(std::fs::read(path).expect("file") == torrent.data);
}

/// What the browser, the web page and the terminal send for every link.
fn common(bed: &Bed, link: &str) -> EnqueueRequest {
    serde_json::from_value(serde_json::json!({
        "url": link,
        "dest_dir": bed.files().to_string_lossy(),
        "tags": ["browser:chrome"],
        "allow_private_network": true,
    }))
    .expect("request")
}

fn to_folder(folder: &std::path::Path) -> RelinkRequest {
    RelinkRequest {
        new_path: folder.join("Any name").to_string_lossy().into_owned(),
        verify_blake3: false,
        move_file: true,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_magnet_link_is_taken_like_any_other_link() {
    let bed = Bed::new().await;
    let torrent = small();
    let tracker = tracker(vec![Vec::new()]).await;
    let link = link_of(&torrent, &tracker.url).replace("magnet:", "MAGNET:");

    // What a torrent cannot keep is refused and not left out in silence.
    let mut wrong = common(&bed, &link);
    wrong.expected_checksum = Some(ChecksumSpec {
        algo: ChecksumAlgo::Sha256,
        hex: "0".repeat(64),
    });
    let refused = bed.client.enqueue(&wrong).await.unwrap_err();
    assert!(refused.to_string().contains("magnet link"), "{refused}");
    let mut wrong = common(&bed, &link);
    wrong.allowed_hosts = Some(vec!["example.com".into()]);
    assert!(bed.client.enqueue(&wrong).await.is_err());
    let no_hash = common(&bed, "magnet:?dn=Nothing");
    assert!(bed.client.enqueue(&no_hash).await.is_err());

    let mut later = common(&bed, &link);
    later.start_paused = true;
    let id = bed.client.enqueue(&later).await.expect("magnet").id;
    let row = bed.detail(&id).await;
    assert_eq!(
        (row.summary.state, row.summary.filename.as_str()),
        (DownloadState::Paused, "A name")
    );
    assert_eq!(row.tags, ["torrent", "browser:chrome"]);
    let twice = bed.client.enqueue(&common(&bed, &link)).await;
    let twice = twice.unwrap_err().to_string();
    assert!(twice.contains("in the list already"), "{twice}");
    assert!(tracker.asked.lock().expect("lock").is_empty());
    bed.client.delete_download(&id, true).await.expect("delete");

    // Without a folder it goes to the one that the user chose last.
    let chosen = bed.root.path().join("chosen");
    std::fs::create_dir(&chosen).expect("folder");
    bed.set(SettingsPatch {
        default_dest_dir: Some(chosen.to_string_lossy().into_owned()),
        ..SettingsPatch::default()
    })
    .await;
    let mut now = common(&bed, &link);
    now.dest_dir = None;
    let id = bed.client.enqueue(&now).await.expect("magnet").id;
    let row = bed.detail(&id).await.summary;
    assert_eq!(std::path::Path::new(&row.dest_dir), chosen);
    until_activity(&bed, &id, TorrentActivity::LookingForPeers).await;
    until("the tracker was asked", || {
        !tracker.asked.lock().expect("lock").is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_folder_is_used_before_the_details_are_known() {
    let bed = Bed::new().await;
    let torrent = small();
    let mut silent = Peer::new(&torrent);
    silent.says = vec![0, 0, 0, 0];
    let silent = silent.start().await;
    let giver = Peer::new(&torrent).start().await;
    let (tell, names) = watch::channel(vec![silent.addr]);
    let link = link_of(&torrent, &changing_tracker(names).await);
    let id = bed.client.enqueue_torrent(&request(&bed, link, 0.0)).await;
    let id = id.expect("magnet").id;
    until_activity(&bed, &id, TorrentActivity::FetchingDetails).await;

    let other = bed.root.path().join("other");
    std::fs::create_dir(&other).expect("folder");
    let moved = bed.client.relink(&id, &to_folder(&other)).await;
    moved.expect("another folder");
    let row = bed.detail(&id).await.summary;
    assert_eq!(std::path::Path::new(&row.dest_dir), other);
    tell.send_replace(vec![giver.addr]);
    bed.until(&id, DownloadState::Completed, LONG).await;
    assert!(std::fs::read(other.join("data")).expect("file") == torrent.data);
    let left = std::fs::read_dir(bed.files()).expect("folder").count();
    assert_eq!(left, 0);

    // Complete, it is a file like any other.
    let back = bed.files().join("Another name");
    let request = RelinkRequest {
        new_path: back.to_string_lossy().into_owned(),
        ..to_folder(&other)
    };
    bed.client.relink(&id, &request).await.expect("move");
    assert!(back.is_file());
    assert!(!other.join("data").exists());
    // Only another name, in the folder where it is.
    let request = RelinkRequest {
        new_path: bed.files().join("film.bin").to_string_lossy().into_owned(),
        ..to_folder(&other)
    };
    bed.client.relink(&id, &request).await.expect("rename");
    assert!(bed.files().join("film.bin").is_file() && !back.exists());
    assert_eq!(bed.detail(&id).await.summary.filename, "film.bin");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_loading_torrent_goes_on_in_another_folder_with_what_it_has() {
    let bed = Bed::new().await;
    let sizes = [3 * 32 * KIB + 500, 2 * 32 * KIB - 500];
    let torrent = Torrent::new(&sizes, 32 * KIB, false);
    let mut some = Peer::new(&torrent);
    some.have = vec![true, false, true, true, false];
    let some = some.start().await;
    let all = Peer::new(&torrent).start().await;
    let (tell, names) = watch::channel(vec![some.addr]);
    let file = file_of(&torrent, &changing_tracker(names).await);
    let id = bed.client.enqueue_torrent(&request(&bed, file, 0.0)).await;
    let id = id.expect("torrent").id;
    let start = std::time::Instant::now();
    while bed.detail(&id).await.summary.downloaded_bytes < 3 * 32 * KIB as u64 {
        assert!(start.elapsed() < LONG, "the first part never came");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // A folder that has one of the files already is refused, and the torrent goes on.
    let taken = bed.root.path().join("taken");
    std::fs::create_dir_all(taken.join("data")).expect("folder");
    std::fs::write(taken.join("data").join("f1"), b"mine").expect("file");
    assert!(bed.client.relink(&id, &to_folder(&taken)).await.is_err());
    let row = bed.detail(&id).await.summary;
    assert_eq!(std::path::Path::new(&row.dest_dir), bed.files());

    let other = bed.root.path().join("other");
    std::fs::create_dir(&other).expect("folder");
    let moved = bed.client.relink(&id, &to_folder(&other)).await;
    moved.expect("another folder");
    let left = std::fs::read_dir(bed.files()).expect("folder").count();
    assert_eq!(left, 0, "the old folder is empty");
    tell.send_replace(vec![all.addr]);
    bed.until(&id, DownloadState::Completed, LONG).await;
    let (first, second) = torrent.data.split_at(sizes[0]);
    let read = |name: &str| std::fs::read(other.join("data").join(name)).expect("file");
    assert!(read("f0") == first);
    assert!(read("f1") == second);
    // Only the two missing pieces were loaded after that.
    assert_eq!(all.seen.gave(), 2 * 32 * KIB / BLOCK);

    // Its files stay together.
    let refused = bed.client.relink(&id, &to_folder(&bed.files())).await;
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("stay together"), "{refused}");
    assert!(other.join("data").join("f0").is_file());
}

/// Names the peers of now.
async fn changing_tracker(names: watch::Receiver<Vec<std::net::SocketAddr>>) -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/announce", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut question = Vec::new();
            while !question.ends_with(b"\r\n\r\n") {
                let Ok(byte) = stream.read_u8().await else {
                    break;
                };
                question.push(byte);
            }
            let peers = crate::swarm::compact(&names.borrow().clone());
            let mut body = format!("d8:intervali1e5:peers{}:", peers.len()).into_bytes();
            body.extend(peers);
            body.push(b'e');
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = stream.write_all(&[head.as_bytes(), &body].concat()).await;
        }
    });
    url
}
