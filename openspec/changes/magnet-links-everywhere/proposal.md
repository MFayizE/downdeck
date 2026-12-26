# Proposal: Magnet Links Everywhere

> **Status:** in work since 2026-12-26 at the request of the owner. The Architect has not reviewed it yet. Baseline: `v0.2.0` (commit `3cc52f2`).

## Why

The owner found that "Download with Downdeck" in the browser does nothing with a magnet link. The extension and its connector know only `http` and `https`, and the only sign is a small mark on the icon. A check of all places that take a link showed the same gap in seven more: the link collection of the extension, the drop basket, the clipboard watcher, the links that the program is started with, the web page, the terminal view, and the link lists of the watch folder. Only the window "Add download" and `downdeck add` could do it.

## What Changes

- **One entry for every link.** `POST /v1/downloads` takes a magnet link and hands it to the torrent engine. Every place that sends its links there works without a way of its own.
- **Browser.** Both entries of the menu and the link collection take magnet links. No cookies and no other login data go with them. A copied video without an address of its own (`blob:`) opens the list of the videos that were found on the page.
- **A failure is said.** The popup of the extension tells in words why the last link from the menu was not added.
- **Where to save.** A torrent from the browser gets the same question as other downloads. A torrent that is not complete goes to the chosen folder at once, with what it has loaded.
- **Torrent files.** A complete download that is a `.torrent` file has the action "Start torrent".
- **Other places.** Drop basket, clipboard watcher, start arguments, web page, terminal view and watch folder take magnet links.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `daemon-ipc-and-cli`, `native-messaging-host`, `linkgrabber-and-smart-refresh`, `tauri-desktop-shell`.

## Impact

- **Routes, crates, permissions of the extension:** unchanged. The connector gets one more error code, `already_added`.
- **For the Architect:** a web page can offer a magnet link, and a click in the menu then opens connections to trackers and peers. That is the same as for a link that the user pastes. The connector still accepts it only from the menu and the link collection, never from the automatic capture.

## Non-Goals

- A click on a magnet link in the browser. The operating system decides which program gets it, and Downdeck does not register itself for it yet.
- Magnet links in the MCP server. An assistant gets only `http` and `https`, as decided before.
