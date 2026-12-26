# Tasks: Open Again After Closing

- [x] 1.1 macOS: a click on the running program shows the main window. Verify: `apps/desktop/e2e/open-again.sh` on macOS, in the CI job "Desktop Rust".
- [x] 1.2 Linux: closing ends the program when nothing shows the icon. Verify: `cargo test tray` in `apps/desktop/src-tauri`, `apps/desktop/e2e/open-again.sh` on Linux, in the same CI job.
- [ ] 1.3 The owner opens it again on the own Mac.
- [ ] 1.4 GNOME with Wayland by hand.
- [ ] 1.5 Review by the Architect.
