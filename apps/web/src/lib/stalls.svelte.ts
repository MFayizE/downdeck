import type { DownloadSummary } from "./types";

/** So long, no news is nothing special. */
const TELL_AFTER_SECS = 10;
/** Before the user is told, and from then on once in a while: is there another reason? */
const ASK_AFTER_MS = 8_000;
const ASK_EVERY_MS = 30_000;
/** A hidden window ticks once a minute. After a longer gap, the computer slept. */
const SLEPT_MS = 90_000;

type Row = Pick<DownloadSummary, "id" | "state" | "downloaded_bytes" | "total_bytes">;

export interface StallsOwner {
  /** Another reason why nothing comes: the schedule holds everything, or the service is gone. */
  excused: () => boolean;
  /** Reads again whether there is such a reason. */
  ask: () => void;
  /** The service says nothing at all, so the speed of all downloads is not true any more. */
  onStill: () => void;
}

/** Knows since when a running download gets no data. A service may also just say nothing then. */
export class Stalls {
  #now = $state(Date.now());
  /** By download: its bytes, and when they last changed. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- the clock draws the rows again
  readonly #seen = new Map<string, { bytes: number; at: number }>();
  readonly #owner: StallsOwner;
  #timer: ReturnType<typeof setInterval> | undefined;
  #excused = false;
  #askedAt = 0;
  #heardAt = 0;

  constructor(owner: StallsOwner) {
    this.#owner = owner;
  }

  /** News of the progress have come, of any download. */
  heard(): void {
    this.#heardAt = Date.now();
  }

  /** `live`: from the progress. A list can be behind it, so the list only starts the clock. */
  saw(id: string, bytes: number, live = false): void {
    const last = this.#seen.get(id);
    if (last && (!live || last.bytes === bytes)) return;
    const now = Date.now();
    this.#seen.set(id, { bytes, at: now });
    // It moves again: draws the row at once, and not only at the next second.
    if (last && now - last.at >= TELL_AFTER_SECS * 1000) this.#now = now;
    if (this.#timer) return;
    this.#now = this.#heardAt = now;
    this.#timer = setInterval(() => this.#tick(), 1000);
  }

  /** It does not run any more, or it starts anew. */
  forget(id: string): void {
    if (this.#seen.delete(id) && this.#seen.size === 0) this.destroy();
  }

  /** Starts the clock of a running download, and ends that of any other. */
  follow({ id, state, downloaded_bytes }: Row): void {
    if (state === "Running") this.saw(id, downloaded_bytes);
    else this.forget(id);
  }

  /** The last speed and time left are not true any more. */
  isStill({ id, state }: Row): boolean {
    return state === "Running" && this.#secs(id) >= TELL_AFTER_SECS;
  }

  /** What to say instead of the speed, or nothing. */
  note(row: Row): string {
    const { downloaded_bytes, total_bytes } = row;
    if (!this.isStill(row) || this.#excused || this.#owner.excused()) return "";
    // A helper program that counts no bytes, or the work after the last byte.
    if (total_bytes ? downloaded_bytes >= total_bytes : !downloaded_bytes) return "";
    const secs = this.#secs(row.id);
    return `No data for ${secs < 60 ? `${secs} s` : `${Math.floor(secs / 60)} min`}`;
  }

  #secs(id: string): number {
    return Math.floor((this.#now - (this.#seen.get(id)?.at ?? this.#now)) / 1000);
  }

  #tick(): void {
    const now = Date.now();
    const excused = this.#owner.excused();
    // That time says nothing about the server.
    if ((this.#excused && !excused) || now - this.#now > SLEPT_MS) {
      for (const seen of this.#seen.values()) seen.at = now;
    }
    this.#excused = excused;
    this.#now = now;
    if (now - this.#heardAt >= TELL_AFTER_SECS * 1000) this.#owner.onStill();
    const oldest = Math.min(...[...this.#seen.values()].map(({ at }) => at));
    if (now - oldest >= ASK_AFTER_MS && now - this.#askedAt >= ASK_EVERY_MS) {
      this.#askedAt = now;
      this.#owner.ask();
    }
  }

  destroy(): void {
    clearInterval(this.#timer);
    this.#timer = undefined;
  }
}
