//! The `FFmpeg` that a package manager has put on this computer.
//!
//! There is no official build for macOS and Linux that Downdeck could install by itself. Only fixed
//! places are looked at, never `PATH`. What is found is a suggestion: it runs after the user has
//! agreed to it, and with the same pin as every other approved program.

use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

use super::{
    SidecarError, SidecarKind, SidecarManager, SidecarOrigin, SidecarRecord, SidecarVariant,
    VerifiedSidecar, compute_file_sha256,
};

/// Homebrew on Apple processors, Homebrew on Intel, `MacPorts`; the packages of the distribution.
const PLACES: &[&str] = if cfg!(target_os = "macos") {
    &[
        "/opt/homebrew/bin/ffmpeg",
        "/opt/homebrew/opt/ffmpeg-full/bin/ffmpeg",
        "/usr/local/bin/ffmpeg",
        "/usr/local/opt/ffmpeg-full/bin/ffmpeg",
        "/opt/local/bin/ffmpeg",
    ]
} else if cfg!(target_os = "linux") {
    &["/usr/bin/ffmpeg"]
} else {
    &[]
};

/// Longer than every version that a distribution writes.
const MAX_VERSION: usize = 40;
const MAX_REASON: usize = 200;

/// The program that the user can agree to with one click. Always `None` for a program that Downdeck
/// installs by itself.
pub fn found_on_system(kind: SidecarKind) -> Option<PathBuf> {
    if kind != SidecarKind::Ffmpeg || kind.has_managed_install() {
        return None;
    }
    PLACES
        .iter()
        .find_map(|place| real_program(Path::new(place)))
}

/// The file behind the links of a package manager, if nobody but this user and the system can
/// change it.
#[cfg(unix)]
fn real_program(place: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt as _;
    let file = place.canonicalize().ok()?;
    let meta = std::fs::symlink_metadata(&file).ok()?;
    let ours = meta.uid() == 0 || meta.uid() == dm_platform::current_euid();
    let (runs, open_to_others) = (meta.mode() & 0o111 != 0, meta.mode() & 0o022 != 0);
    (meta.is_file() && ours && runs && !open_to_others).then_some(file)
}

#[cfg(not(unix))]
const fn real_program(_place: &Path) -> Option<PathBuf> {
    None
}

impl SidecarRecord {
    /// Whether the file that the user agreed to is gone, or is another one now. Both happen when a
    /// package manager updates it. The hash is read only if the file was touched since then.
    pub fn is_replaced(&self) -> bool {
        if self.origin != SidecarOrigin::UserApprovedPath {
            return false;
        }
        let Ok(meta) = std::fs::metadata(&self.path) else {
            return true;
        };
        changed_at_ms(&meta) >= self.approved_at_ms
            && compute_file_sha256(&self.path).is_ok_and(|now| now != self.sha256_hex)
    }
}

/// A package keeps the date that its files were built, so that says nothing about a new file.
#[cfg(unix)]
fn changed_at_ms(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    let ms = meta.ctime().saturating_mul(1000) + meta.ctime_nsec() / 1_000_000;
    u64::try_from(ms).unwrap_or_default()
}

#[cfg(not(unix))]
fn changed_at_ms(meta: &std::fs::Metadata) -> u64 {
    let since = |time: std::time::SystemTime| time.duration_since(std::time::UNIX_EPOCH).ok();
    let changed = meta.modified().ok().and_then(since);
    changed.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl SidecarManager {
    /// Agrees to the program that [`found_on_system`] names now.
    pub async fn approve_found(
        &self,
        kind: SidecarKind,
        cancel: CancellationToken,
    ) -> Result<VerifiedSidecar, SidecarError> {
        let program = found_on_system(kind).ok_or(SidecarError::NotOnThisComputer(kind))?;
        self.approve_package(kind, &program, cancel).await
    }

    /// It has to start first: after an update of another package, a library of it can be missing.
    async fn approve_package(
        &self,
        kind: SidecarKind,
        program: &Path,
        cancel: CancellationToken,
    ) -> Result<VerifiedSidecar, SidecarError> {
        let before = compute_file_sha256(program)?;
        let answer = self.first_line(kind, program, "-version", cancel).await;
        let line = answer.map_err(|error| match error {
            // The system names each place where it looked for a library. The first line says enough.
            SidecarError::NotTheProgram(_, why) => {
                let first = why.lines().next().unwrap_or_default();
                SidecarError::DoesNotStart(kind, first.chars().take(MAX_REASON).collect())
            }
            other => other,
        })?;
        let version = line.strip_prefix("ffmpeg version ").ok_or_else(|| {
            SidecarError::NotTheProgram(kind, "it does not say that it is FFmpeg".to_owned())
        })?;
        let version: String = version
            .chars()
            .take_while(char::is_ascii_graphic)
            .take(MAX_VERSION)
            .collect();
        // Homebrew, MacPorts and the distributions build it with x264, so under the GPL.
        let approved =
            self.approve_system_path(kind, program, SidecarVariant::Gpl, Some(version))?;
        if approved.sha256_hex != before {
            self.remove_sidecar(kind)?;
            return Err(SidecarError::TamperedBinary(
                kind,
                "the file changed while it was checked".to_owned(),
            ));
        }
        Ok(approved)
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;

    const KIND: SidecarKind = SidecarKind::Ffmpeg;

    fn write_program(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
    }

    #[test]
    fn the_file_behind_the_link_is_found_unless_others_can_change_it() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("Cellar/ffmpeg/9.1/bin/ffmpeg");
        let link = root.path().join("ffmpeg");
        symlink(&file, &link).unwrap();
        assert_eq!(real_program(&link), None, "a link to nothing");
        write_program(&file, "exit 0");
        let real = file.canonicalize().unwrap();
        assert_eq!(real_program(&link), Some(real));
        for (mode, why) in [
            (0o775, "group"),
            (0o757, "everybody"),
            (0o644, "no program"),
        ] {
            fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(real_program(&link), None, "{why}");
        }
        assert_eq!(real_program(root.path()), None, "a folder");
    }

    #[tokio::test]
    async fn a_program_of_a_package_has_to_start_and_is_asked_about_again_after_an_update() {
        let root = tempfile::tempdir().unwrap();
        let manager = SidecarManager::new(root.path().join("data/sidecars"));
        let approve = |file: PathBuf| {
            let manager = manager.clone();
            async move {
                manager
                    .approve_package(KIND, &file, CancellationToken::new())
                    .await
            }
        };
        let has = || manager.load_manifest().unwrap().has(KIND);
        let old = root.path().join("9.1/ffmpeg");
        write_program(&old, "echo dyld: Library not loaded >&2; exit 134");
        let broken = approve(old.clone()).await;
        assert!(matches!(broken, Err(SidecarError::DoesNotStart(..))));
        fs::remove_file(&old).unwrap();
        write_program(&old, "echo something else");
        assert!(approve(old.clone()).await.is_err(), "another program");
        assert!(!has());

        fs::remove_file(&old).unwrap();
        write_program(&old, "echo ffmpeg version 9.1_2 Copyright; echo more");
        let approved = approve(old.clone()).await.unwrap();
        assert_eq!(approved.variant, SidecarVariant::Gpl);
        let entry = manager.load_manifest().unwrap().entries.remove(&KIND);
        assert_eq!(entry.unwrap().version.as_deref(), Some("9.1_2"));
        assert!(has() && manager.verify_before_exec(KIND).is_ok());

        // Homebrew puts the new version into a folder of its own and deletes the old one.
        fs::remove_file(&old).unwrap();
        assert!(!has());
        let gone = manager.verify_before_exec(KIND);
        assert!(matches!(gone, Err(SidecarError::NotInstalled(KIND))));
        let new = root.path().join("9.2/ffmpeg");
        write_program(&new, "echo ffmpeg version 9.2 Copyright");
        approve(new.clone()).await.unwrap();
        assert!(has());
        let manifest = manager.load_manifest().unwrap();
        assert!(manifest.previous.is_empty(), "there is no way back to it");

        // A distribution puts it into the same place.
        fs::remove_file(&new).unwrap();
        write_program(&new, "echo ffmpeg version 9.3 Copyright");
        assert!(!has());
        let changed = manager.verify_before_exec(KIND);
        assert!(matches!(changed, Err(SidecarError::TamperedBinary(..))));
    }
}
