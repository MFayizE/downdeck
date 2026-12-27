# Tasks: In-App Update

## 1. The signed list
- [ ] 1.1 `release.yml` names a file for each kind of installation. Verify: the script on the files of 0.3.0 gives eleven entries with the right hashes.
- [ ] 1.2 The release stops when a key is set and the signature cannot be checked with the public key of the build. Verify: a run on a throwaway branch with a throwaway key.
- [ ] 1.3 The highest version ever seen is kept. Verify: unit test with an older signed list.

## 2. Installing
- [ ] 2.1 Kind of the installation and its key. Verify: unit tests, and each package asked in CI.
- [ ] 2.2 Windows `.exe` and `.msi`. Verify: a real installation of a lower version updates itself on Windows, list and settings stay.
- [ ] 2.3 macOS. Verify: a real image in CI, exchange, start, and a folder without the right to write.
- [ ] 2.4 AppImage, `.deb`, `.rpm`. Verify: real packages in CI, also without `pkexec`.

## 3. The window
- [ ] 3.1 "Update now", progress, the restart, and every failure in words. Verify: vitest, pictures in light and dark.

## 4. Release
- [ ] 4.1 Key of the owner in GitHub, public key in the build.
- [ ] 4.2 The owner updates the own Mac from 0.4.0 to the next version.
- [ ] 4.3 Review by the Architect.
