# Proposal: No Silent Stop

> **Status:** DRAFT for the Architect. On 2026-12-28 the owner reported a download that stood still at 54 % without an error, asked for a search for everything similar, and reported a progress window that stayed open after a cancel. Baseline: `v0.4.0`.

## Why

A picture from a server with HTTP/3 stopped after about 318 KB and showed "Running" for ever. The write buffer counted pieces of the network and not bytes: each piece of about 1,200 bytes took 64 KiB of the 16 MiB, so 256 pieces used it up before it was written out for the first time. All versions from 0.1.0 to 0.4.0 have this fault, and it hits every download over HTTP/3 that is larger than that.

The search found more ways to stand still, to end without a reason, or to show something that is not true any more: in the network code, in the registry of running downloads, in the connection between the windows and the daemon, and in the windows.

## What Changes

- **The buffer counts bytes.**
- **Every wait has an end.** That holds for connections that give next to nothing, HTTP/3, addresses that do not answer, local requests, event streams, and the update inside the application.
- **A run stays known until it has ended**, so a second one cannot start on the same file, and a late end cannot undo a cancel.
- **After the VPN is back**, the downloads that the kill switch has paused go on.
- **The windows say "No data"** when nothing arrives, and show no old speed.
- **The progress window lets go** of a download that was cancelled or removed anywhere, and closes after the last one.

No route, no error code, no crate and no npm dependency is added. `POLICY_ROWS` stays at 72. The event stream has one new message, `Heartbeat`, which only a client gets that asks for it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `coalesced-storage-and-integrity`: what the write buffer counts.
- `secure-http-transport`: limits for waits.
- `daemon-ipc-and-cli`: end of a run, local requests, heartbeat.
- `doh-and-vpn-killswitch`: what happens after the VPN is back.
- `tauri-desktop-shell`: the progress window after a cancel.

## Impact

- **For the Architect:** `Downloads Go On After the VPN Is Back` changes what the user sees after a break of the VPN. Until now they had to resume each download.
- **ADRs affected but unchanged:** ADR-002 (network transport), ADR-003 (disk writes and hashing), ADR-004 (IPC).

## Non-Goals

- A download that the user has started again and again without progress on a broken server. The limits for new tries stay.
- Automatic new tries of native streams, torrents, Metalink, FTP and SFTP.
