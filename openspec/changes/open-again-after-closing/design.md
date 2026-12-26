# Design: Open Again After Closing

- **macOS** sends `RunEvent::Reopen`. The answer is the same function that the icon, the hotkey and a second start use, so the window comes back at its place. The flag for visible windows is not asked, because it also counts the small windows for a download.
- **Linux** has no direct answer to "does somebody see the icon". The name `org.kde.StatusNotifierWatcher` on the session bus belongs to the desktop part that shows it. `gdbus` asks for it, because it comes with GLib, which the window needs anyway. That costs no new crate.
    - Only a clear "no" counts. Without `gdbus` or without an answer, everything stays as before.
    - Only a Wayland session is asked. A desktop with X11 can show the icon in the older way, without that name.
    - The question comes at the moment of closing, not at the start, because the desktop part can start later than Downdeck.
- **Check:** `apps/desktop/e2e/open-again.sh` counts the lines of `DOWNDECK_TRACE_TIMINGS`, one for each main window that is made, and asks the system which windows are on the screen.
