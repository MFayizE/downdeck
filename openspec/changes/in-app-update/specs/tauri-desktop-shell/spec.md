# tauri-desktop-shell Delta

## ADDED Requirements

### Requirement: Update With One Click
The shell SHALL install a newer version after one click of the user, with the file that fits the kind of the installation, and SHALL start the new version afterwards. It MUST NOT install anything without that click. The WebView MUST NOT name a file, an address or a version.

#### Scenario: Installed with the Windows installer
- **WHEN** the user clicks "Update now" and the file passes all checks
- **THEN** the installer runs without questions, keeps the list and the settings, and the new version starts

#### Scenario: The kind of installation has no file
- **WHEN** Downdeck is portable, or the signed list has no file for this kind
- **THEN** the shell MUST open the page of the release and MUST NOT load a file of another kind

#### Scenario: No key or no signature
- **WHEN** the build has no public key, or the release has no signature
- **THEN** the shell MUST show the page of the release and MUST NOT load an installer

### Requirement: The Old Version Survives A Failed Update
Until the new version is in place completely, the old one SHALL stay complete and usable.

#### Scenario: The system refuses the exchange
- **WHEN** macOS does not let Downdeck change its bundle, or the user gives no password on Linux
- **THEN** the old version MUST still be there and run, and the window MUST say what the user can do

#### Scenario: The loaded file was changed
- **WHEN** the SHA-256 of the file differs from the signed list right before the installation
- **THEN** the shell MUST delete the file and MUST NOT start it
