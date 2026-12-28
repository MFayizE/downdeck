## ADDED Requirements

### Requirement: The Write Buffer Counts Bytes
The bound of the write buffer SHALL count the bytes that wait for the disk. The size of the pieces in which the network brings them MUST NOT change how much fits.

#### Scenario: Small pieces
- **WHEN** a file arrives in pieces of about 1,200 bytes, as over HTTP/3
- **THEN** it is written completely, and the writer never waits for room that only it could make
