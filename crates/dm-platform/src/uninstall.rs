//! What the Windows uninstaller needs besides deleting files.

use std::path::Path;

use crate::error::PlatformError;
use crate::windows;

/// Ends every program that runs from a file in `dir`, except this one, so that the files can be deleted.
pub fn end_programs_in(dir: &Path) {
    windows::end_programs_in(dir);
}

/// Deletes all that the credential store of the user has for `service`, and tells how much it was.
pub fn forget_credentials(service: &str) -> Result<usize, PlatformError> {
    windows::forget_credentials(service)
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn only_programs_in_the_folder_are_ended() {
        let system = std::env::var_os("SystemRoot").expect("SystemRoot");
        let ping = Path::new(&system).join("System32").join("PING.EXE");
        let tmp = tempfile::tempdir().expect("folder");
        let start = |folder: &str| {
            let folder = tmp.path().join(folder);
            std::fs::create_dir(&folder).expect("folder");
            let program = folder.join("waits.exe");
            std::fs::copy(&ping, &program).expect("program");
            let mut command = Command::new(&program);
            command.args(["-n", "60", "127.0.0.1"]);
            command.stdout(Stdio::null()).spawn().expect("start")
        };
        let mut ours = start("ours");
        let mut other = start("ours too");
        end_programs_in(&tmp.path().join("ours"));
        end_programs_in(&tmp.path().join("missing"));

        let is_running = other.try_wait().expect("state").is_none();
        other.kill().expect("end");
        other.wait().expect("end");
        assert!(is_running);
        assert!(ours.try_wait().expect("state").is_some());
        std::fs::remove_dir_all(tmp.path().join("ours")).expect("the file is free");
    }

    /// Only looks. What it deletes is tested with the store of a computer in CI (`vault.rs`).
    #[test]
    fn a_service_without_secrets_is_nothing_to_forget() {
        assert_eq!(forget_credentials("test.of.nobody").expect("none"), 0);
    }
}
