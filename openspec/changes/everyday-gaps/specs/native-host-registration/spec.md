# native-host-registration Delta

## ADDED Requirements

### Requirement: Uninstalling Removes The Browser Entries
The Windows uninstallers SHALL remove the entries that Downdeck made in the browsers, for links and files, and for the start with the computer. It MUST leave entries of other programs, and it MUST NOT do this during an update.

#### Scenario: Uninstall
- **WHEN** the user uninstalls Downdeck
- **THEN** no entry of Downdeck is left, and the downloaded files are still there

#### Scenario: Uninstall with the data
- **WHEN** the user ticks "Delete the application data"
- **THEN** the list, the settings and the saved logins of Downdeck are gone too, and logins and files of others MUST stay

#### Scenario: Update
- **WHEN** the installer replaces an older version
- **THEN** the browser entries MUST stay
