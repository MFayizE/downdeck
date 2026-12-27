# Proposal: Everyday Gaps

> **Status:** in work since 2026-12-27 at the request of the owner, for version 0.4.0. The Architect has not reviewed it yet. Baseline: `v0.3.0` (commit `5a13bf1`).

## Why

A comparison of the plans, the audit of 2026-12-24 and the code of 0.3.0 left five gaps that people meet in everyday use.

## What Changes

- **Magnet links and `.torrent` files at the system.** Downdeck can be the program that opens them. It takes them by itself only when no other program has them. Otherwise the settings name that program, with a button "Use Downdeck".
- **Videos that need a login.** The browser hands the cookies of that one site to `yt-dlp` for one download, after the user agreed for that site.
- **A click on a notification** opens the file, or shows Downdeck when the message is about several files or a failure.
- **Rename and move** a complete download from the list.
- **Uninstalling on Windows** removes the entries in the browsers, and with the tick for the data also the list and the settings.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `tauri-desktop-shell`, `media-sidecars-and-preview`, `native-host-registration`.

## Impact

- **Crates, npm packages, routes, permissions of the extension:** none new. `cookies` is an optional permission already.
- **For the Architect:** the cookies of a site reach `yt-dlp`, a program of others, in a file that only the user can read and that goes away with the run. They are never stored, logged or shown.

## Non-Goals

- Cookies for several sites at once or without a question.
- Downloaded files are never deleted by the uninstaller.
