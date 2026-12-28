import { eventsUrl } from "./api";
import type { DownloadEvent } from "./types";

export type LinkStatus = "connecting" | "live" | "reconnecting" | "closed";

const MIN_BACKOFF_MS = 1_000;
const MAX_BACKOFF_MS = 30_000;
/** A server with a heartbeat is never silent for so long, unless the connection is dead. */
const SILENCE_MS = 45_000;

/**
 * Same-origin live event stream with exponential reconnect backoff. Every (re)connect calls
 * `onResync` so the caller reloads state it may have missed while disconnected; a `Lagged`
 * event from the server triggers the same resync.
 */
export class EventsClient {
  private socket: WebSocket | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private silence: ReturnType<typeof setTimeout> | null = null;
  private backoff = MIN_BACKOFF_MS;
  private stopped = true;

  constructor(
    private readonly onEvent: (e: DownloadEvent) => void,
    private readonly onResync: () => void,
    private readonly onStatus: (s: LinkStatus) => void,
  ) {}

  start(): void {
    this.stopped = false;
    this.backoff = MIN_BACKOFF_MS;
    this.open("connecting");
  }

  stop(): void {
    this.stopped = true;
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.drop();
    this.onStatus("closed");
  }

  /** The network or the reader is back: a waiting reconnect comes at once. */
  wake(): void {
    if (this.stopped || this.timer === null) return;
    clearTimeout(this.timer);
    this.timer = null;
    this.backoff = MIN_BACKOFF_MS;
    this.open("reconnecting");
  }

  /** Lets go of the socket without waiting for it: a dead one may never report its end. */
  private drop(): void {
    if (this.silence !== null) clearTimeout(this.silence);
    this.silence = null;
    const s = this.socket;
    this.socket = null;
    if (s) {
      s.onopen = s.onmessage = s.onclose = s.onerror = null;
      s.close();
    }
  }

  private heard(): void {
    if (this.silence !== null) clearTimeout(this.silence);
    this.silence = setTimeout(() => {
      this.drop();
      this.scheduleReconnect();
    }, SILENCE_MS);
  }

  private open(status: LinkStatus): void {
    this.onStatus(status);
    let ws: WebSocket;
    try {
      ws = new WebSocket(eventsUrl());
    } catch {
      this.scheduleReconnect();
      return;
    }
    this.socket = ws;
    // An older server sends no heartbeat, and may well say nothing for hours.
    let beats = false;
    ws.onopen = () => {
      this.backoff = MIN_BACKOFF_MS;
      this.onStatus("live");
      this.onResync();
    };
    ws.onmessage = (m: MessageEvent) => {
      if (beats) this.heard();
      if (typeof m.data !== "string") return;
      let evt: DownloadEvent | null;
      try {
        evt = JSON.parse(m.data) as DownloadEvent | null;
      } catch {
        return;
      }
      if (typeof evt?.type !== "string") return;
      if (/heartbeat/i.test(evt.type)) {
        beats = true;
        this.heard();
        return;
      }
      if (evt.type === "Lagged") this.onResync();
      this.onEvent(evt);
    };
    ws.onclose = () => {
      if (this.socket === ws) this.drop();
      if (!this.stopped) this.scheduleReconnect();
    };
    ws.onerror = () => {
      // `onclose` always follows; reconnection is handled there.
    };
  }

  private scheduleReconnect(): void {
    if (this.stopped || this.timer !== null) return;
    this.onStatus("reconnecting");
    const wait = this.backoff;
    this.backoff = Math.min(this.backoff * 2, MAX_BACKOFF_MS);
    this.timer = setTimeout(() => {
      this.timer = null;
      if (!this.stopped) this.open("reconnecting");
    }, wait);
  }
}

/** Backoff schedule exposed for tests: 1s, 2s, 4s, ... capped at 30s. */
export function backoffSchedule(attempts: number): number[] {
  const out: number[] = [];
  let b = MIN_BACKOFF_MS;
  for (let i = 0; i < attempts; i++) {
    out.push(b);
    b = Math.min(b * 2, MAX_BACKOFF_MS);
  }
  return out;
}
