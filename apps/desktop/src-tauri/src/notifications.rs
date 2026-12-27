//! Coalescer of the OS notifications, for silent mode and for the time in which the main window is
//! closed or another program is in front (docs/design/MASTER.md §5.5).
//!
//! Coalesces bursts of `Completed`, `DownloadFailed`, and `SmartRefreshRequired` events to at most
//! **1 notification per 2 seconds** (rolling up bursts into e.g. `"12 downloads completed"`).
//! None of them raises, restores or focuses a window. Only a click on one does: it opens the finished
//! file, or the main window for everything else.

use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager as _, Runtime};
use tauri_plugin_notification::NotificationExt as _;
use tauri_plugin_opener::OpenerExt as _;

use crate::commands::{openable_path, with_client};
use crate::state::AppState;

/// Minimum interval between emitted OS notifications (`2 s`).
pub const COALESCE_WINDOW: Duration = Duration::from_secs(2);

/// Under this key a notification carries the id of the download that a click opens.
const FINISHED: &str = "finished";

/// Events that are worth a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyKind {
    Completed { id: String, filename: String },
    Failed { filename: String, reason: String },
    RefreshRequired { filename: String },
    PasswordRequired { filename: String },
}

/// Ready-to-display coalesced OS notification payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationMessage {
    pub title: String,
    pub body: String,
    /// The one finished download that a click opens.
    pub finished: Option<String>,
}

impl NotificationMessage {
    #[must_use]
    pub fn new(title: &str, body: String) -> Self {
        Self {
            title: title.to_owned(),
            body,
            finished: None,
        }
    }
}

/// The sentence for the user, without the technical part after "Details:".
#[must_use]
pub fn short_reason(message: &str) -> &str {
    message.split(" Details: ").next().unwrap_or(message)
}

/// Stateful rate-limiter guaranteeing `<= 1` OS notification per [`COALESCE_WINDOW`].
#[derive(Debug, Default)]
pub struct NotificationCoalescer {
    last_sent: Option<Instant>,
    completed_count: u32,
    failed_count: u32,
    refresh_count: u32,
    password_count: u32,
    last_completed_id: Option<String>,
    last_completed_name: Option<String>,
    last_failed_name: Option<String>,
    last_refresh_name: Option<String>,
    last_password_name: Option<String>,
}

impl NotificationCoalescer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a notification-eligible event and immediately returns a message if the coalescing
    /// window has elapsed since the last emission (or if none has ever been emitted).
    pub fn record(&mut self, kind: NotifyKind, now: Instant) -> Option<NotificationMessage> {
        match kind {
            NotifyKind::Completed { id, filename } => {
                self.completed_count = self.completed_count.saturating_add(1);
                self.last_completed_id = Some(id);
                self.last_completed_name = Some(filename);
            }
            NotifyKind::Failed { filename, reason } => {
                self.failed_count = self.failed_count.saturating_add(1);
                self.last_failed_name = Some(if reason.is_empty() {
                    filename
                } else {
                    format!("{filename}\n{reason}")
                });
            }
            NotifyKind::RefreshRequired { filename } => {
                self.refresh_count = self.refresh_count.saturating_add(1);
                self.last_refresh_name = Some(filename);
            }
            NotifyKind::PasswordRequired { filename } => {
                self.password_count = self.password_count.saturating_add(1);
                self.last_password_name = Some(filename);
            }
        }
        self.flush_if_due(now)
    }

    /// Emits a rollup notification if pending events exist and `COALESCE_WINDOW` has elapsed.
    pub fn flush_if_due(&mut self, now: Instant) -> Option<NotificationMessage> {
        let total = self.pending_total();
        if total == 0 {
            return None;
        }
        if let Some(last) = self.last_sent
            && now.saturating_duration_since(last) < COALESCE_WINDOW
        {
            return None;
        }
        self.last_sent = Some(now);
        Some(self.drain_message())
    }

    #[must_use]
    pub const fn pending_total(&self) -> u32 {
        self.completed_count
            .saturating_add(self.failed_count)
            .saturating_add(self.refresh_count)
            .saturating_add(self.password_count)
    }

    fn drain_message(&mut self) -> NotificationMessage {
        let c = std::mem::take(&mut self.completed_count);
        let f = std::mem::take(&mut self.failed_count);
        let r = std::mem::take(&mut self.refresh_count);
        let p = std::mem::take(&mut self.password_count);
        let c_id = self.last_completed_id.take();
        let c_name = self.last_completed_name.take();
        let f_name = self.last_failed_name.take();
        let r_name = self.last_refresh_name.take();
        let p_name = self.last_password_name.take();

        if c > 0 && f == 0 && r == 0 && p == 0 {
            if c == 1 {
                return NotificationMessage {
                    finished: c_id,
                    ..NotificationMessage::new(
                        "Download completed",
                        c_name.unwrap_or_else(|| "1 download finished".to_owned()),
                    )
                };
            }
            return NotificationMessage::new(
                "Downloads completed",
                format!("{c} downloads completed"),
            );
        }
        if f > 0 && c == 0 && r == 0 && p == 0 {
            if f == 1 {
                return NotificationMessage::new(
                    "Download failed",
                    f_name.unwrap_or_else(|| "1 download failed".to_owned()),
                );
            }
            return NotificationMessage::new("Downloads failed", format!("{f} downloads failed"));
        }
        if r > 0 && c == 0 && f == 0 && p == 0 {
            if r == 1 {
                return NotificationMessage::new(
                    "A download needs a new link",
                    r_name.unwrap_or_else(|| "1 download needs a new link".to_owned()),
                );
            }
            return NotificationMessage::new(
                "Downloads need a new link",
                format!("{r} downloads need a new link"),
            );
        }
        if p == 1 && c == 0 && f == 0 && r == 0 {
            return NotificationMessage::new(
                "An archive needs its password",
                p_name.unwrap_or_else(|| "1 archive needs a password".to_owned()),
            );
        }

        let mut parts = Vec::new();
        if c > 0 {
            parts.push(format!("{c} completed"));
        }
        if f > 0 {
            parts.push(format!("{f} failed"));
        }
        if r > 0 {
            parts.push(format!("{r} need a new link"));
        }
        if p > 0 {
            parts.push(format!("{p} need a password"));
        }
        NotificationMessage::new("Downdeck", parts.join(" · "))
    }
}

/// Sends an OS-native notification strictly from Rust (`tauri-plugin-notification` is never
/// exposed to the WebView). Never raises or focuses any window.
pub fn send_os_notification<R: Runtime>(app: &AppHandle<R>, msg: &NotificationMessage) {
    let mut notification = app
        .notification()
        .builder()
        .title(&msg.title)
        .body(&msg.body);
    if let Some(id) = &msg.finished {
        notification = notification.extra(FINISHED, id);
    }
    let _ = notification.show();
}

/// Lets a click on a notification do something. Windows tells of it as long as the message is on the
/// screen, not from its list of older ones.
pub fn follow_clicks<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    let _ = app.notification().on_action(move |performed| {
        let finished = performed
            .notification()
            .and_then(|shown| shown.extra().get(FINISHED)?.as_str().map(str::to_owned));
        let app = handle.clone();
        tauri::async_runtime::spawn(async move {
            let opened = match finished {
                Some(id) => open_finished(&app, &id).await,
                None => false,
            };
            if !opened {
                let window = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let _ = crate::window::show_main_window(&window);
                });
            }
        });
    });
}

/// `false` when there is nothing to open. The list then says what became of the file.
async fn open_finished<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let detail = with_client(
        &state.supervisor,
        |c| async move { c.get_download(id).await },
    );
    let Ok(path) = detail.await.and_then(openable_path) else {
        return false;
    };
    if starts_a_program(&path) {
        app.opener().reveal_item_in_dir(path).is_ok()
    } else {
        app.opener().open_path(path, None::<&str>).is_ok()
    }
}

/// A click meant for the message must not start something. Such a file is shown in its folder.
fn starts_a_program(path: &str) -> bool {
    const ENDINGS: [&str; 40] = [
        "app",
        "appimage",
        "application",
        "appx",
        "appxbundle",
        "bat",
        "chm",
        "cmd",
        "com",
        "command",
        "cpl",
        "deb",
        "desktop",
        "exe",
        "hta",
        "jar",
        "js",
        "jse",
        "lnk",
        "msc",
        "msi",
        "msix",
        "msixbundle",
        "msp",
        "pif",
        "pkg",
        "ps1",
        "py",
        "pyw",
        "reg",
        "rpm",
        "run",
        "scpt",
        "scr",
        "sh",
        "url",
        "vbe",
        "vbs",
        "ws",
        "wsf",
    ];
    std::path::Path::new(path)
        .extension()
        .is_some_and(|ending| {
            ENDINGS
                .iter()
                .any(|known| ending.eq_ignore_ascii_case(known))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_burst_to_at_most_one_notification_per_two_seconds() {
        let mut c = NotificationCoalescer::new();
        let t0 = Instant::now();

        let first = c.record(
            NotifyKind::Completed {
                id: "1".into(),
                filename: "a.iso".into(),
            },
            t0,
        );
        assert_eq!(
            first,
            Some(NotificationMessage {
                finished: Some("1".into()),
                ..NotificationMessage::new("Download completed", "a.iso".into())
            })
        );

        // Next 12 completions within 1.5 s must coalesce and NOT fire early.
        for i in 0..12 {
            let msg = c.record(
                NotifyKind::Completed {
                    id: "1".into(),
                    filename: format!("f{i}.bin"),
                },
                t0 + Duration::from_millis(100 * (i + 1)),
            );
            assert!(msg.is_none(), "must suppress inside 2 s window (i={i})");
        }
        assert_eq!(c.pending_total(), 12);

        // Still suppressed at 1999 ms.
        assert!(c.flush_if_due(t0 + Duration::from_millis(1999)).is_none());

        // Flushes at 2000 ms as a single rollup.
        let rollup = c.flush_if_due(t0 + Duration::from_secs(2)).expect("rollup");
        assert_eq!(rollup.body, "12 downloads completed");
        assert_eq!(rollup.finished, None, "a click cannot open all of them");
        assert_eq!(c.pending_total(), 0);
    }

    #[test]
    fn an_archive_with_a_password_is_named() {
        let mut c = NotificationCoalescer::new();
        let t0 = Instant::now();
        let filename = || "photos.zip".to_owned();
        let asked = c.record(
            NotifyKind::PasswordRequired {
                filename: filename(),
            },
            t0,
        );
        assert_eq!(asked.map(|m| m.body).as_deref(), Some("photos.zip"));

        for kind in [
            NotifyKind::Completed {
                id: "1".into(),
                filename: filename(),
            },
            NotifyKind::PasswordRequired {
                filename: filename(),
            },
        ] {
            assert_eq!(c.record(kind, t0), None);
        }
        let both = c.flush_if_due(t0 + COALESCE_WINDOW).map(|m| m.body);
        assert_eq!(both.as_deref(), Some("1 completed · 1 need a password"));
    }

    #[test]
    fn a_failure_says_why() {
        let reason =
            short_reason("The server does not answer. Details: connect timeout").to_owned();
        assert_eq!(reason, "The server does not answer.");
        let message = NotificationCoalescer::new().record(
            NotifyKind::Failed {
                filename: "a.iso".into(),
                reason,
            },
            Instant::now(),
        );
        assert_eq!(
            message.map(|m| m.body).as_deref(),
            Some("a.iso\nThe server does not answer.")
        );
    }

    #[test]
    fn mixed_events_produce_combined_summary() {
        let mut c = NotificationCoalescer::new();
        let t0 = Instant::now();
        let _ = c.record(
            NotifyKind::Completed {
                id: "1".into(),
                filename: "ok.bin".into(),
            },
            t0,
        );
        let _ = c.record(
            NotifyKind::Failed {
                filename: "bad.bin".into(),
                reason: "The drive is full".into(),
            },
            t0 + Duration::from_millis(200),
        );
        let _ = c.record(
            NotifyKind::RefreshRequired {
                filename: "exp.bin".into(),
            },
            t0 + Duration::from_millis(400),
        );
        let msg = c.flush_if_due(t0 + Duration::from_secs(2)).expect("mixed");
        assert_eq!(msg.body, "1 failed · 1 need a new link");
        assert_eq!(msg.finished, None);
    }

    #[test]
    fn a_click_opens_files_and_never_starts_a_program() {
        for path in [
            "/d/setup.exe",
            "D:\\a b\\Tool.MSI",
            "/d/run.sh",
            "/d/x.AppImage",
        ] {
            assert!(starts_a_program(path), "{path}");
        }
        for path in ["/d/film.mkv", "/d/book.pdf", "/d/exe", "/d/photos.zip"] {
            assert!(!starts_a_program(path), "{path}");
        }
    }
}
