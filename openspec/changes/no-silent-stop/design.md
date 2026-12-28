# Design: No Silent Stop

## Decisions

- **Bytes instead of permits per piece.** The bound of 16 MiB for all downloads stays. A piece now takes as much of it as it has bytes.
- **A floor instead of a longer idle limit.** An idle limit alone never ends a connection that sends one byte now and then. Less than 1 KiB in 60 s counts as standing still. Time that the application spends on a speed limit or on a slow drive does not count, otherwise a low limit would end healthy downloads.
- **HTTP/3 falls back.** A break in the body opens the circuit breaker for this server, so the next try takes HTTP/2 and the download goes on where it was.
- **The registry owns a run until its task has ended.** Pause and cancel wait for a short time. After that the run stays known as "ending"; what the user wanted is stored and holds when it has ended.
- **The heartbeat is an opt-in.** Older clients do not know the message. A client applies its silence limit only after it has heard the daemon once, so a new window works with an older daemon.
- **The shell cleans up the small windows by itself.** The daemon has no message for a removed download, and a new one would break older clients. The commands for cancel and delete tell the windows directly. The list after a new connection, and each reading of the window, drop what is cancelled or gone.
