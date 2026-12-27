# Design: Everyday Gaps

## Links and files at the system

The registration that the bundler offers for Windows overwrites the present program without a question, and again with every update. So Windows is done by the shell itself, in the registry of the user, for installed versions only. Checked on Windows 11: an entry in `RegisteredApplications` or in `OpenWithProgids` alone is enough for Windows to switch to that program, when the present one is registered the old way. So Downdeck writes nothing until it takes a kind: at its very first start when no program opens it, or after a click on "Use Downdeck". macOS and Linux get the entry in their packages, which offers Downdeck and takes nothing away.

A magnet link that arrives this way goes through the same check as one from the browser and is shown in the window "Add download". Nothing starts before the user clicks there. A `.torrent` file has to be a regular file with this ending of at most 18 MiB (`MAX_TORRENT_FILE_BYTES`). The web view gets its name and its place in a list, never its path.

## Cookies for one video

When the site shows the video only to members, the extension offers "Use my login". That asks for the permission `cookies` and for the consent for this site, with the words that it uses for files already. Only then it sends the cookies that the browser would send to the page, never those of a private window. There is no separate flag for the consent, because cookies are sent only with it. The connector and the service check that each cookie belongs to the host of the page. The service keeps them in memory, writes `cookies.txt` into the private folder of the run and deletes it with the run. A restart loses them: the download then says that the user has to start it from the browser again.

## Notifications

The library reports a click. The identifier of the download stays in the shell and is looked up when the click comes, so a file that was moved meanwhile is still found. Programs are not started: a file that can run shows its folder, as a double click in the list asks first.

## Uninstalling

Both uninstallers start Downdeck once more with `--clean-up` before they delete it. It removes its own entries for browsers, links and the start with the computer, never entries of others. With the tick for the data (`--clean-up=all`, only in the `.exe` installer), it also deletes its saved logins and the files that it has made, by name. It does not run for an update, nor when the installer of another version removes this one first. Downloads are never deleted.
