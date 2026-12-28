## ADDED Requirements

### Requirement: Small Windows Let Go of Cancelled Downloads
The progress window and the window that asks where to save SHALL drop a download that is cancelled or removed, also when that happened in the main window or in another program. The progress window MUST close after its last download is dropped.

#### Scenario: Cancelled in the main window
- **WHEN** the user cancels or removes the only download of the progress window in the main window
- **THEN** the progress window closes

#### Scenario: The message is lost
- **WHEN** a download is cancelled while the connection to the daemon is interrupted
- **THEN** the windows drop it when the connection is back
