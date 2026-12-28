## ADDED Requirements

### Requirement: The End of a Run
A download SHALL count as running until its task has ended. A second run MUST NOT start on the same file before that. What the user wanted, pause or cancel, MUST hold when the task ends late. A run that ends without a result MUST NOT leave its download `Running`.

#### Scenario: A late end after a cancel
- **WHEN** the user cancels a download whose task needs longer than the answer
- **THEN** the download is `Cancelled`, also after the task has ended

### Requirement: Windows Notice a Dead Daemon and a Dead Connection
Local requests that read or give a short order SHALL end after `30 s`. The daemon SHALL send a ping on each event stream every `20 s`, and `?heartbeat=true` SHALL add a `Heartbeat` message for clients that cannot see a ping. A client that has heard the daemon once MUST connect again after `70 s` of silence. When no data arrives, progress messages SHALL go on with the speed `0`.

#### Scenario: Nothing arrives
- **WHEN** a running download gets no data
- **THEN** the windows get its speed as `0`, and say "No data"
