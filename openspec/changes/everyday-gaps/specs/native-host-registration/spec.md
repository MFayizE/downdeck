# native-host-registration Delta

## ADDED Requirements

### Requirement: Uninstalling Removes The Browser Entries
The Windows uninstaller SHALL remove the entries that Downdeck made in the browsers. It MUST leave entries of other programs, and it MUST NOT do this during an update.

#### Scenario: Uninstall
- **WHEN** the user uninstalls Downdeck
- **THEN** no browser entry of Downdeck is left, and the downloaded files are still there

#### Scenario: Update
- **WHEN** the installer replaces an older version
- **THEN** the browser entries MUST stay
