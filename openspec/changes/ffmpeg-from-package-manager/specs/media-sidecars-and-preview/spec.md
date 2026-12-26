## ADDED Requirements

### Requirement: `FFmpeg` of a Package Manager
Where Downdeck has no build of `FFmpeg` to install, the daemon SHALL look for the copy of a package manager in a fixed list of places, and MUST NOT use `PATH` for it. It SHALL name only a regular file that belongs to the user or to root and that nobody else can change. The copy MUST NOT be started before the user has agreed to it, and is then pinned by its canonical path and SHA-256 like every approved program.

#### Scenario: Homebrew has installed it
- **WHEN** `ffmpeg` of Homebrew is on a Mac and the user agrees to it
- **THEN** the daemon starts it once for its version, pins it, and uses it without a download

#### Scenario: Not agreed
- **WHEN** a copy is found and the user has not agreed
- **THEN** the status only names its place, and nothing starts it

#### Scenario: Others could change it
- **WHEN** the file is writable for a group or for everybody, or belongs to another user
- **THEN** it is not offered

#### Scenario: It does not start
- **WHEN** a library of it is missing
- **THEN** the agreement is refused with the reason, and nothing is pinned

### Requirement: Approved Program That Was Updated
An approved program whose file is gone or whose content has changed MUST count as not installed, and MUST NOT run until the user agrees again.

#### Scenario: Update by Homebrew
- **WHEN** Homebrew replaces an approved `FFmpeg` by a newer version in another folder
- **THEN** the status says that it is not installed and names the new copy, and videos of `yt-dlp` load without it meanwhile

#### Scenario: Update by a distribution
- **WHEN** the file at the same place has another SHA-256
- **THEN** the status says that it is not installed, and a start is refused
