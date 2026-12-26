# Design: Magnet Links Everywhere

## One entry

`enqueue` looks at the scheme first. A magnet link becomes a torrent with the folder, the tags, the speed limit and `start_paused` of the request. What a torrent cannot keep is refused and not dropped in silence: an own proxy, a checksum and a list of allowed hosts. Request headers are dropped, because no server of the link may see them. Limits for remote callers are those of the request (own folder, no private network).

## Connector

`Item::validate` takes `magnet:` only for the sources `context_menu` and `linkgrabber`. It checks the length, control characters and that the link names a hash (`xt=urn:btih:`); the daemon reads it completely. The answer 409 of the daemon means that the torrent is in the list, so the code `already_added` says that.

## Another folder for a torrent

`relink` with `move_file` moved the first file of a torrent only, and gave it the name of the whole torrent. Now the folder of the new path counts, and the files keep their names:

- **Not complete:** the run is stopped, the partial files get their new place, and the run goes on. Pieces are checked against their hashes at each start, so a file that could not be moved costs only time. On another drive the torrent starts from zero.
- **Complete, one file:** as before.
- **Complete, several files:** refused with a reason.

## Extension

`parseMagnet` gives the hash and the name. Two links with the same hash are one entry in the link collection. The log of the last hand-offs marks an entry from the menu, so that the popup does not say "The browser kept the last download".
