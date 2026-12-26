## ADDED Requirements

### Requirement: Magnet Links From the Browser
The host SHALL accept a `magnet:` link with a BitTorrent hash (`xt=urn:btih:`) in `enqueue` for the sources `context_menu` and `linkgrabber`, and MUST refuse it for every other source and in every other operation. It MUST NOT forward request headers with it. When the torrent is in the list already, the item MUST be rejected with `already_added`.

#### Scenario: Entry of the menu
- **WHEN** the user chooses "Download with Downdeck" on a magnet link
- **THEN** the torrent is added with the tag of the browser

#### Scenario: Automatic capture
- **WHEN** an item with the source `intercept` has a magnet link
- **THEN** it is rejected with `unsupported_scheme`
