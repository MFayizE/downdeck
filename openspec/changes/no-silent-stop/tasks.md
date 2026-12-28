# Tasks: No Silent Stop

## 1. Core

- [x] 1.1 The buffer counts bytes. Verify: `cargo test -p dm-storage`.
- [x] 1.2 Every request ends. Verify: `cargo test -p dm-net --test bad_servers`.
- [x] 1.3 Registry of runs, VPN, tail of a file, weak tags, "No data". Verify: `cargo test -p dm-daemon --test no_silent_stop`, `cargo test -p dm-daemon --lib running`.
- [x] 1.4 Local requests and heartbeat. Verify: `cargo test -p dm-ipc --lib`.

## 2. Windows

- [x] 2.1 "No data" in all windows and in the extension. Verify: `npx vitest run` in `apps/desktop`, `apps/web` and `apps/extension`.
- [x] 2.2 Progress window after a cancel. Verify: `a_cancelled_or_removed_download_does_not_stay_in_the_window`, `src/ProgressWindow.test.ts`.

## 3. Review

- [ ] 3.1 Review by the Architect.
