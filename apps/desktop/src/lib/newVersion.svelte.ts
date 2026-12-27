import { api } from "./ipc";
import { Task } from "./task.svelte";

const KEY = "downdeck_new_version_v1";
const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;

/** Looks for a newer version of Downdeck once a day, through the daemon. Only a click installs it. */
export class NewVersion {
  on = $state(true);
  /** The newest version, when it is newer than this one. */
  found = $state<string | null>(null);
  /** This installation can exchange itself for the new version. */
  canUpdate = $state(false);
  readonly update = new Task();
  #skipped = $state<string | null>(null);
  #lookedAt = 0;
  /** The version that did the last look. After an update, what it found is old. */
  #by = "";

  constructor() {
    try {
      const from = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, unknown>;
      const text = (value: unknown) => (typeof value === "string" ? value : null);
      this.on = from.on !== false;
      this.found = text(from.found);
      this.#skipped = text(from.skipped);
      this.#by = text(from.by) ?? "";
      this.#lookedAt = Number(from.lookedAt) || 0;
    } catch {
      // Without storage it looks once for each start.
    }
  }

  /** What to tell the user about. */
  readonly shown = $derived(this.on && this.found !== this.#skipped ? this.found : null);

  setOn(on: boolean): void {
    this.on = on;
    this.#store();
  }

  skip(): void {
    this.#skipped = this.found;
    this.#store();
  }

  async lookIfDue(now = Date.now()): Promise<void> {
    if (!this.on) return;
    if (this.found && (await this.#installed()) !== this.#by) this.found = null;
    // A clock that was wrong must not stop it for ever.
    if (now >= this.#lookedAt && now - this.#lookedAt < DAY_MS) return;
    // Not again with every tick while there is no answer.
    this.#lookedAt = now - DAY_MS + HOUR_MS;
    await this.look(now).catch(() => {});
  }

  async look(now = Date.now()): Promise<void> {
    const { installed, latest, update_available } = await api.checkSidecarUpdate("downdeck");
    this.found = update_available ? latest : null;
    if (this.found) await this.#installed();
    this.#by = installed ?? "";
    this.#lookedAt = now;
    this.#store();
  }

  async #installed(): Promise<string> {
    const { desktopVersion, canUpdate } = await api.getAppInfo();
    this.canUpdate = canUpdate;
    return desktopVersion;
  }

  #store(): void {
    const { on, found } = this;
    const kept = { on, found, skipped: this.#skipped, lookedAt: this.#lookedAt, by: this.#by };
    try {
      localStorage.setItem(KEY, JSON.stringify(kept));
    } catch {
      // As above.
    }
  }
}
