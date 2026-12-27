# media-sidecars-and-preview Delta

## ADDED Requirements

### Requirement: Cookies Of One Site For One Video
The extension SHALL send cookies only for a video of a site for which the user has agreed to it. The connector and the service SHALL refuse a cookie that a browser would not send to the host of the page. They MUST NOT reach the database, the log or an answer of the API, and the file with them MUST be readable by the user only and MUST be gone after the run.

#### Scenario: With consent
- **WHEN** the user agreed to use the login for this site
- **THEN** `yt-dlp` runs with the cookies of that site, and no file with them is left afterwards

#### Scenario: Without consent
- **WHEN** the site wants a login and the user has not agreed
- **THEN** the extension MUST offer "Use my login" and MUST NOT read a cookie before the user agrees

#### Scenario: A cookie of another site
- **WHEN** the request carries a cookie that does not belong to the host of the page
- **THEN** the connector and the service MUST refuse the request

#### Scenario: After a restart
- **WHEN** the service restarted before the video was complete
- **THEN** the download MUST say that it needs a new start from the browser
