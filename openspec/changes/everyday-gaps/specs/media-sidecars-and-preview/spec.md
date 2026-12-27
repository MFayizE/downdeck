# media-sidecars-and-preview Delta

## ADDED Requirements

### Requirement: Cookies Of One Site For One Video
The service SHALL pass cookies to `yt-dlp` only for a request that carries the consent of the user for that site. They MUST NOT reach the database, the log or an answer of the API, and the file with them MUST be readable by the user only and MUST be gone after the run.

#### Scenario: With consent
- **WHEN** a video is requested from the browser with the consent for its site
- **THEN** `yt-dlp` runs with the cookies of that site, and no file with them is left afterwards

#### Scenario: Without consent
- **WHEN** the request carries cookies without the consent
- **THEN** the connector MUST remove them

#### Scenario: After a restart
- **WHEN** the service restarted before the video was complete
- **THEN** the download MUST say that it needs a new start from the browser
