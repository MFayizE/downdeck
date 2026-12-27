# Design: In-App Update

## Trust

`latest.json` is signed with minisign (Ed25519). The public key is compiled in. The order is fixed: signature over the raw bytes, then JSON, then the version (higher than the running one and not lower than the highest one ever seen), then the address (`https`, the releases of this project), then SHA-256 of the loaded file. The file is hashed once more right before it is used, in a folder that only the user can write to. The window can only say "install"; it never names a file, an address or a version.

## Which file

The kind of installation decides, not only the system. The bundler writes it into the program (`tauri::utils::platform::bundle_type`).

| Kind | Key in `platforms` | Steps |
| :--- | :--- | :--- |
| Windows `.exe` | `windows-<arch>` | installer with `/P /R /UPDATE`, then this program ends |
| Windows `.msi` | `windows-<arch>-msi` | `msiexec /i … /passive`, Windows asks for the administrator |
| macOS | `macos-<arch>` | mount the image, copy the app beside the old one, check its seal, exchange both in one step, start |
| AppImage | `linux-<arch>-appimage` | write beside the old file, make it executable, rename over it, start |
| `.deb` | `linux-<arch>` | `pkexec apt-get install -y`, or `dpkg -i` where there is no `apt-get` |
| `.rpm` | `linux-<arch>-rpm` | `pkexec rpm -U` |
| Portable, unknown | none | page of the release |

The keys without an ending are those of 0.3.0, so the format of the file does not change.

## macOS without a paid signature

Checked on GitHub's computers on 2026-12-27 with a small app that has the same kind of signature: it can exchange its own bundle and start the new one on macOS 15 and 26. With the mark `com.apple.quarantine` the new one does not start. **Not proven there:** whether macOS refuses the exchange on a normal Mac ("App Management"). The control of the test could change foreign apps as well, because those computers run without System Integrity Protection. So both cases are built. After a refusal the image opens, and the window says to drag Downdeck to Applications.

The exchange is `renamex_np(RENAME_SWAP)`: at no moment is there no app. `unsafe` stays in `dm-platform`.

## While downloads run

The service in the background belongs to the old version. The new one replaces it after its start, as `kept-promises` does for every update: it waits while a download would lose its progress.

## Failure

Every step before the exchange leaves the old version as it is. The window shows the reason and offers the page of the release.
