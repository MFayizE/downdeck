## ADDED Requirements

### Requirement: No Request Waits for Ever
A connection that gives less than `1 KiB` in `60 s` MUST end with a timeout over HTTP/1.1, HTTP/2 and HTTP/3. Time that the application itself spends on a speed limit or on the disk MUST NOT count. The setup of HTTP/3 as a whole MUST have a time limit, and a break in the body over HTTP/3 MUST open the circuit breaker of this server.

#### Scenario: A server that sends almost nothing
- **WHEN** a server sends one byte every few seconds
- **THEN** the request ends with a timeout, and the download tries again by itself

#### Scenario: A low speed limit
- **WHEN** the speed limit of the user is lower than that
- **THEN** the connection stays open

### Requirement: Other Ways to the Same Server
Addresses of one name SHALL be dialled one after the other without waiting for the end of the one before. A server that never answers `HEAD` SHALL be asked with `GET`. An answer whose `Content-Range` starts at another place than the request MUST be refused.

#### Scenario: The first address is dead
- **WHEN** the first address of a server never answers and the second one does
- **THEN** the download starts over the second one
