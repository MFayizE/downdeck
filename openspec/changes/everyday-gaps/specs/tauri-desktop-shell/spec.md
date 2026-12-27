# tauri-desktop-shell Delta

## ADDED Requirements

### Requirement: Magnet Links And Torrent Files From The System
An installed Downdeck SHALL open magnet links and `.torrent` files that the system hands to it. It MUST NOT take them from another program without a click of the user.

#### Scenario: Another program has them
- **WHEN** Downdeck starts or is updated and another program opens magnet links
- **THEN** that program MUST stay, and the settings MUST name it and offer "Use Downdeck"

#### Scenario: A link arrives
- **WHEN** the system hands a magnet link to a running or a closed Downdeck
- **THEN** Downdeck MUST show it in the window "Add download" and MUST NOT start it without a click there

#### Scenario: Something else arrives
- **WHEN** the argument is no magnet link, no web address and no regular `.torrent` file
- **THEN** it MUST be ignored

### Requirement: A Click On A Notification Leads To The Download
A click on a notification about one complete file SHALL open that file, and any other click SHALL show the main window. A file that can run a program MUST NOT be started by the click.

#### Scenario: One complete file
- **WHEN** the user clicks "Download completed" of a document
- **THEN** the document opens

#### Scenario: A program was loaded
- **WHEN** the user clicks the notification of an installer
- **THEN** its folder is shown and nothing is started

### Requirement: Rename And Move Complete Downloads
The list SHALL offer to rename and to move a complete download. A file with the same name MUST NOT be overwritten.

#### Scenario: Rename
- **WHEN** the user gives a complete file another name
- **THEN** the file and its row have the new name, and "Open" opens it
