# Proposal: In-App Update

> **Status:** in work since 2026-12-27 at the request of the owner, for version 0.4.0. The Architect has not reviewed it yet. Baseline: `v0.3.0` (commit `5a13bf1`).

## Why

Downdeck tells the user about a new version, and then the user has to find the right file, download it and install it by hand. The owner looked for a button that does this and found none. The first half exists since Phase 2 (`updater.rs`): a signed list of files, checked before anything is loaded. It was never switched on, because there is no signing key, and it ended with an opened installer.

## What Changes

- **"Update now"** in the line about a new version and in *Settings, About*. One click loads the right file for this kind of installation, checks it, installs it and opens Downdeck again. Nothing is installed without that click.
- **The list `latest.json`** names a file for every kind of installation, not only one for each system.
- **A signature is required.** A release without a key or signature shows the page of the release, as before.
- **When the system refuses,** the old version stays complete and keeps running, and the user gets the file and one sentence that says what to do.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `tauri-desktop-shell`: the update from the click to the new start.

## Impact

- **Crates, npm packages, routes, rights of the window:** none new.
- **For the Architect:** (1) the shell starts an installer or replaces its own file, which ADR-005 left for later. (2) A file that passed the signature check carries no mark "from the internet", because macOS would refuse to start it. (3) On Linux, `pkexec` asks for the password of an administrator.
- **0.3.0 and older** have no key and cannot do this. The user installs 0.4.0 by hand once.

## Non-Goals

- Updates without a click, and going back to an older version.
- The portable version and Docker. They show the page of the release.
- A paid signature.
