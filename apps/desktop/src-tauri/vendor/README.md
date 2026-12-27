# Tauri plugins with zbus 6

Three plugins of Tauri, taken from crates.io without a change of their version:

| Plugin | Version | Changed for Linux |
| :--- | :--- | :--- |
| `tauri-plugin-notification` | 2.8.1 | `Cargo.toml`, `src/desktop.rs` |
| `tauri-plugin-opener` | 2.7.3 | `Cargo.toml`, `src/reveal_item_in_dir.rs` |
| `tauri-plugin-single-instance` | 2.5.5 | `Cargo.toml`, `src/platform_impl/linux.rs` |

**Why:** the versions on crates.io need `zbus` 5. It has the vulnerability
[RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724), which is corrected only in `zbus` 6.9.0.
Tauri has not published plugins with `zbus` 6 yet
([issue 3716](https://github.com/tauri-apps/plugins-workspace/issues/3716)).

**What is different:** only the calls to the desktop on Linux. They do the same with the interface of
`zbus` 6. The code for Windows and macOS is as published. Left out are the parts that Downdeck does not
build: the sources for Android and iOS, the tests, the change logs.

**When it goes:** as soon as Tauri publishes the three plugins with `zbus` 6.9 or newer. Then delete this
folder and the section `[patch.crates-io]` in `../Cargo.toml`, and update the versions there. Until then a
new version of one of these plugins has to be taken over by hand.

To see the difference, compare a folder with the package from crates.io, for example
`https://static.crates.io/crates/tauri-plugin-opener/tauri-plugin-opener-2.7.3.crate`.

The plugins belong to the Tauri Programme within The Commons Conservancy and have the licence
`Apache-2.0 OR MIT`. The texts are in each folder.
