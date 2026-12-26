# Proposal: Open Again After Closing

> **Status:** in work since 2026-12-26 at the request of the owner. The Architect has not reviewed it yet. Baseline: `v0.2.0` (commit `3cc52f2`).

## Why

The owner closed the window on a Mac with the red button and could not open it again. Only "Quit" in the menu of the Dock and a new start helped. macOS starts no second copy of a program that already runs. It tells the running one that the user wants to see it, and Downdeck did not listen to that.

The same question was checked for the other systems and for other ways into the same state:

| Case | Before |
| :--- | :--- |
| macOS: click in the Dock, Finder or Spotlight after the red button | nothing happens |
| macOS: the same after a start with the computer, which has no window | nothing happens |
| macOS: the same while only a small window is open | nothing happens |
| Windows and Linux: start again after closing | the window comes back |
| Linux with Wayland and without a place for the icon, as in GNOME | the program goes on without any sign that it runs, and it cannot be quit |

## What Changes

- macOS: a click on the program shows the main window, or makes it again.
- Linux: when no desktop part shows the icon, closing the window ends the program. That was the intention before, but only a failure to make the icon counted, and on Linux making it never fails.
- The CI closes the window and opens the program again, on macOS with the real red button and on Linux with a window manager.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `tauri-desktop-shell`.

## Impact

- **Routes, crates, permissions, settings:** unchanged.
- **Downloads:** the service in the background keeps loading in both cases, as before.

## Non-Goals

- An icon in the Dock that goes away while no window is open.
