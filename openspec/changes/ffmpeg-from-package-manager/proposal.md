# Proposal: FFmpeg from the Package Manager

> **Status:** in work since 2026-12-26 at the request of the owner. The Architect has not reviewed it yet. Baseline: `v0.2.0` (commit `3cc52f2`).

## Why

The owner could not tick "Best video quality, MP3 and cutting" on a Mac. The pinned builds of FFmpeg exist only for Windows. On macOS and Linux the window said "It comes from the package manager of your system. Choose it afterwards in Settings", without the command, and the user then had to find a file deep in the folders of Homebrew. After each update by Homebrew the file was gone, while Downdeck still called FFmpeg ready.

## What Changes

- **Downdeck finds it.** The daemon looks into the fixed places of Homebrew, MacPorts and the packages of Linux distributions. A copy that is there appears as a tick like every other helper: the user reads the licence and agrees with one click. Nothing is downloaded.
- **Missing:** on a Mac the window shows `brew install ffmpeg` with a button to copy it, on Linux it names the package. When the user comes back to the window, Downdeck looks again.
- **After an update:** a copy that is gone or changed is "not there" any more and is offered again, instead of failing with the first conversion.
- "Set up…" in the settings is there as long as any helper is missing. Before, a Mac without FFmpeg said "Ready".

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `media-sidecars-and-preview`: the search, the agreement and what an update means.
- `high-density-download-ui`: the words and the command in the window.

## Impact

- **Routes, crates, permissions:** unchanged. The status of a helper gains `found_path`, and `POST /v1/sidecars/ffmpeg/install` works without addresses on macOS and Linux as well.
- **For the Architect:** (1) this is a second way to approve a path, by a fixed list instead of a file dialog. `PATH` stays a suggestion that runs nothing. (2) Homebrew keeps the libraries of FFmpeg in files of their own. As before for a path that the user chose, only the program itself is pinned.

## Non-Goals

- A build of FFmpeg for macOS or Linux that Downdeck installs itself. There is no publisher with stable files and hashes for a Mac.
- Homebrew itself. Downdeck runs no package manager.
