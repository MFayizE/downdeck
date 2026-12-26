# Design: FFmpeg from the Package Manager

| System | Places, in this order |
| :--- | :--- |
| macOS | `/opt/homebrew/bin/ffmpeg`, `/opt/homebrew/opt/ffmpeg-full/bin/ffmpeg`, `/usr/local/bin/ffmpeg`, `/usr/local/opt/ffmpeg-full/bin/ffmpeg`, `/opt/local/bin/ffmpeg` |
| Linux | `/usr/bin/ffmpeg` |
| Windows | none, because Downdeck installs its pinned build there |

- **What counts:** the links of the package manager are followed to the real file. It must be a regular file that can be run, belong to this user or to root, and be writable for nobody else.
- **The agreement:** the install route starts the program once with `-version`, in an empty environment. A copy whose libraries are missing after an update of another package is refused at once and not at the first conversion. Then the path and the SHA-256 are pinned as `userapprovedpath`, with the variant `gpl`.
- **After an update:** Homebrew puts the new version into a new folder and deletes the old one. An approved file that is gone therefore counts as not installed, and `yt-dlp` goes on without FFmpeg, as if there never was one. A distribution writes the new file to the same place. Then the time of the last change is newer than the agreement, and only in that case the list reads the hash again.
- **Intel Macs:** since 2026 Homebrew has no finished packages for them and builds FFmpeg and what it needs from the source. The window says that it takes long. A program that the user puts into `/usr/local/bin` is found as well.
- **No silent renewal:** a new file is another program. The user agrees again with one click.
- **Looking again:** when the main window gets the focus and a helper is missing, the list is read again. There is no timer.
