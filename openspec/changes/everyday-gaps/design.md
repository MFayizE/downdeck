# Design: Everyday Gaps

## Links and files at the system

The registration that the bundler offers for Windows overwrites the present program without a question, and again with every update. So Windows is done by the shell itself, in the registry of the user, for installed versions only. macOS and Linux get the entry in their packages, which offers Downdeck and takes nothing away.

A magnet link that arrives this way goes through the same check and the same question where to save it as one from the browser. A `.torrent` file has to be a regular file with this ending of at most 16 MiB. Its path is handed to the present way for torrent files.

## Cookies for one video

The extension asks for the permission `cookies` and for the consent for the site, with the words that it uses for files already. It sends the cookies of the site of the page with the request. The connector lets them through only with the consent. The service keeps them in memory, writes `cookies.txt` into the private folder of the run and deletes it with the run. A restart loses them: the download then says that the user has to start it from the browser again.

## Notifications

The library reports a click. The identifier of the download stays in the shell and is looked up when the click comes, so a file that was moved meanwhile is still found. Programs are not started: a file that can run shows its folder, as a double click in the list asks first.

## Uninstalling

The hook of the installer calls the connector registration of Downdeck to remove its own entries, never entries of others. It does not run for an update. The folder of the data goes only with the tick, and the download folder never.
