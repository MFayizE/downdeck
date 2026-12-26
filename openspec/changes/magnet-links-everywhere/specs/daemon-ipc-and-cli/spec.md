## ADDED Requirements

### Requirement: Magnet Link at the Common Entry
`POST /v1/downloads` SHALL accept a `magnet:` link and create a torrent download with the folder, tags, speed limit and `start_paused` of the request. It MUST refuse a request that also has a proxy, a checksum or a list of allowed hosts, and MUST NOT send or store request headers for it.

#### Scenario: Magnet link from the web page
- **WHEN** a paired device sends a magnet link to `POST /v1/downloads`
- **THEN** the torrent is added inside the folder for remote devices, and peers in the private network are not used

#### Scenario: Magnet link with a proxy of its own
- **WHEN** the request names a proxy
- **THEN** the daemon answers `400` and adds nothing

#### Scenario: Link list in the watch folder
- **WHEN** a text file in the watch folder has a magnet link and a web link
- **THEN** both are added

### Requirement: Another Folder for a Torrent
`POST /v1/downloads/{id}/relink` with `move_file` SHALL use only the folder of the new path for a torrent. A torrent that is not complete MUST go on in the new folder, and MUST NOT leave partial files in the old one. A complete torrent with several files MUST be refused and stay as it is.

#### Scenario: Folder chosen while the torrent loads
- **WHEN** the user chooses another folder for a running torrent with several files
- **THEN** all its files arrive in the new folder below their own names

#### Scenario: Folder chosen while the details are fetched
- **WHEN** the name of the torrent is not known yet
- **THEN** the torrent is loaded into the chosen folder
