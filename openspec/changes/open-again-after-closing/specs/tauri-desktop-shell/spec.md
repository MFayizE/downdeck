## ADDED Requirements

### Requirement: Way Back to the Window
While the desktop application runs without its main window, starting it again in the usual way of the system SHALL show the main window. It MUST NOT go on without a window when nothing on the screen can bring the window back or end the program.

#### Scenario: Red button on macOS
- **WHEN** the user closes the window with the red button and then clicks the program in the Dock, Finder or Spotlight
- **THEN** the main window is there again

#### Scenario: Started with the computer on macOS
- **WHEN** the program was started at the sign-in without a window and the user clicks it
- **THEN** the main window opens

#### Scenario: Only a small window is open on macOS
- **WHEN** the main window is closed, the small window of a download is open, and the user clicks the program in the Dock
- **THEN** the main window opens as well

#### Scenario: Second start on Windows and Linux
- **WHEN** the main window is closed and the user starts the program again
- **THEN** the running program shows its main window and the second one ends

#### Scenario: Linux without a place for the icon
- **WHEN** a Wayland desktop has nothing that shows the icon and the user closes the main window
- **THEN** the application ends, and the service in the background finishes the downloads
