# Tasks: Magnet Links Everywhere

## 1. Daemon

- [x] 1.1 Magnet link at `POST /v1/downloads`, also paused. Verify: `cargo test -p dm-daemon --test m73 torrents`.
- [x] 1.2 Another folder for a torrent. Verify: `cargo test -p dm-daemon --test m73 torrents`.
- [x] 1.3 Link lists of the watch folder. Verify: `cargo test -p dm-daemon --lib watch_folder`.

## 2. Browser

- [x] 2.1 Connector: magnet links from the menu and the link collection, `already_added`. Verify: `cargo test -p dm-native-host`.
- [x] 2.2 Extension: menu, link collection, reason in the popup, video without an address. Verify: `npx vitest run` in `apps/extension`.
- [x] 2.3 The real way from the browser through the connector to the daemon, with a torrent on this computer.

## 3. Application, web page and terminal

- [x] 3.1 Drop basket, clipboard watcher, start arguments, question where to save. Verify: `cargo test --lib` in `apps/desktop/src-tauri`, `npx vitest run` in `apps/desktop`.
- [x] 3.2 "Start torrent" for a downloaded torrent file.
- [x] 3.3 Web page with its share target, and the terminal view. Verify: `npx vitest run` in `apps/web`, `cargo test -p dm-cli`.

## 4. End

- [x] 4.1 Contract document and README.
- [ ] 4.2 Review by the Architect.
