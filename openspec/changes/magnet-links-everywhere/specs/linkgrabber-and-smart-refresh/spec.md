## ADDED Requirements

### Requirement: Magnet Links in the Menu and the Link Collection
The menu entries for links and the link collection SHALL take magnet links, and MUST NOT read or send cookies for them. Links with the same hash MUST be one entry.

#### Scenario: Page with magnet links
- **WHEN** the user collects the links of a page with web links and magnet links
- **THEN** both kinds are listed, and a magnet link shows the name that it gives

### Requirement: Reason in Words for a Link That Was Not Added
When a link from the menu cannot be added, the popup SHALL say so and give the reason. For a video without an address of its own, the extension SHALL open the list of detected videos.

#### Scenario: The torrent is there already
- **WHEN** the user sends the same magnet link again
- **THEN** the popup says that it is in the list of Downdeck already
