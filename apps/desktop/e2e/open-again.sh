#!/usr/bin/env bash
# Closes the main window and opens the program again, as a user does it. The window must come back.
#
#   macOS:  open-again.sh <program>     needs the right to control the computer (Accessibility)
#   Linux:  dbus-run-session -- xvfb-run -a open-again.sh <program>     needs openbox and wmctrl
#
# Made for the computers of the CI: the program uses the data folder of the user who runs this.
set -euo pipefail

program="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
work="$(mktemp -d)"
log="$work/stderr.log"
: > "$log"
pid=""
# With this, the program writes a line for each main window that it makes.
export DOWNDECK_TRACE_TIMINGS=1

cleanup() {
  [ -z "$pid" ] || kill "$pid" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

fail() {
  echo "FAILED: $1"
  echo "--- the program wrote:"
  cat "$log"
  exit 1
}

# Asks once a second until the command succeeds.
wait_until() {
  local what="$1"
  shift
  for _ in $(seq 60); do
    if "$@"; then
      echo "ok: $what"
      return
    fi
    sleep 1
  done
  fail "$what"
}

made() { [ "$(grep -c main_window_built "$log")" -eq "$1" ]; }
runs() { kill -0 "$pid" 2>/dev/null; }
ended() { ! runs; }

if [ "$(uname)" = Darwin ]; then
  name=DowndeckCheck
  app="$work/$name.app"
  mkdir -p "$app/Contents/MacOS"
  cp "$program" "$app/Contents/MacOS/$name"
  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>io.github.mfayize.downdeck.check</string>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>1</string>
</dict></plist>
PLIST
  start() { open --env DOWNDECK_TRACE_TIMINGS=1 --stderr "$log" "$app" "$@"; }
  events() { osascript -e "tell application \"System Events\" to tell process \"$name\" to $1"; }
  windows() { [ "$(events 'count windows')" = "$1" ]; }
  find_pid() { pid="$(pgrep -x "$name")"; }

  start
  wait_until "the program runs" find_pid
  wait_until "it has a window" made 1
  wait_until "the window is on the screen" windows 1
  events 'click (first button of window 1 whose subrole is "AXCloseButton")' > /dev/null
  wait_until "the red button closes the window" windows 0
  runs || fail "the program goes on without a window"
  start
  wait_until "a click on the program makes the window again" made 2
  wait_until "the window is on the screen again" windows 1

  # After a login it starts without a window.
  kill "$pid"
  wait_until "the program ends" ended
  : > "$log"
  start --args --background
  wait_until "the program runs in the background" find_pid
  sleep 3
  made 0 || fail "a window came without being asked for"
  start
  wait_until "a click on the program shows a window" made 1
else
  shown() { wmctrl -l | grep -q "Downdeck"; }
  hidden() { ! shown; }
  managed() { wmctrl -m > /dev/null 2>&1; }

  openbox &
  wait_until "the window manager is there" managed

  "$program" 2>> "$log" &
  pid=$!
  wait_until "the window is on the screen" shown
  wmctrl -c Downdeck
  wait_until "the close button closes the window" hidden
  runs || fail "the program goes on without a window"
  "$program" || fail "the second start ends well"
  wait_until "a second start shows the window again" shown
  made 2 || fail "the first program made the second window"
  kill "$pid"
  wait_until "the program ends" ended

  # Wayland without a place for the icon, as in GNOME: closing must not leave a program that nobody sees.
  XDG_SESSION_TYPE=wayland GDK_BACKEND=x11 "$program" 2>> "$log" &
  pid=$!
  wait_until "the window is on the screen" shown
  wmctrl -c Downdeck
  wait_until "closing ends the program" ended
fi
echo "The window comes back."
