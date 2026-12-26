## ADDED Requirements

### Requirement: Magnet Links in All Entries of the Application
The drop basket, the clipboard watcher and the start arguments SHALL take magnet links under the same limits as web links. A torrent from the browser SHALL lead to the question where to save when that question is on, with a name that cannot be changed.

#### Scenario: Magnet link on the drop basket
- **WHEN** the user drops a magnet link on the basket
- **THEN** the torrent is added

### Requirement: Start of a Downloaded Torrent File
A complete download with the ending `.torrent` SHALL have the action "Start torrent". The window sends only the id of the download; the application reads the file and adds the torrent in the same folder.

#### Scenario: Torrent file from a web page
- **WHEN** the user presses "Start torrent" on such a download
- **THEN** the torrent is added to the list, and the file stays
