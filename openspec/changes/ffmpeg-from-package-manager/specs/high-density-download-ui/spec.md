## ADDED Requirements

### Requirement: Way to `FFmpeg` on macOS and Linux
The start screen and the settings SHALL offer a found `FFmpeg` with a tick, its place and its licence, and MUST NOT name a size to download for it. When there is none, they SHALL say how to get it: on macOS with the command for Homebrew and a button that copies it, on Linux with the name of the package. When the user comes back to the main window, the state MUST be read again. The settings MUST NOT say that everything is ready while a helper is missing.

#### Scenario: Found
- **WHEN** a copy of Homebrew is there and nothing else is missing
- **THEN** the button says "Accept and use", and one click makes FFmpeg ready

#### Scenario: Missing on a Mac
- **WHEN** no copy is there
- **THEN** `brew install ffmpeg` is shown and can be copied

#### Scenario: Installed meanwhile
- **WHEN** the user runs the command in the Terminal and returns to Downdeck
- **THEN** the tick is there without another step
