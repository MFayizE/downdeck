import { api, ApiError } from "./api";
import { EventsClient, type LinkStatus } from "./events";
import { Stalls } from "./stalls.svelte";
import type { DownloadEvent, DownloadState, DownloadSummary, Row, Scope, StatsResponse } from "./types";

const PAGE = 500;
const MAX_ROWS = 5_000;
const RETRY_MS = 5_000;

/** Sidebar state groups. */
export type StateFilter = "all" | "active" | "queued" | "paused" | "completed" | "failed";

const GROUPS: Record<StateFilter, readonly DownloadState[] | null> = {
  all: null,
  active: ["Probing", "Running", "Verifying", "Finalizing"],
  queued: ["Queued"],
  paused: ["Paused", "AwaitingRefresh"],
  completed: ["Completed"],
  failed: ["Failed", "Cancelled"],
};

export function matchesFilter(row: Pick<Row, "state" | "category">, f: StateFilter, category: string | null): boolean {
  const states = GROUPS[f];
  if (states && !states.includes(row.state)) return false;
  return category === null || row.category === category;
}

export function toRow(s: DownloadSummary, prev?: Row): Row {
  return {
    ...s,
    speed_bps: prev?.speed_bps ?? 0,
    eta_secs: prev?.eta_secs ?? null,
    protocol: prev?.protocol ?? null,
  };
}

/** Pure reducer for one live event; returns the same array when nothing changed. */
export function applyEvent(rows: Row[], index: Map<string, number>, evt: DownloadEvent): Row[] {
  switch (evt.type) {
    case "ProgressBatch": {
      let next: Row[] | null = null;
      for (const it of (evt as Extract<DownloadEvent, { type: "ProgressBatch" }>).items) {
        const i = index.get(it.id);
        if (i === undefined) continue;
        next ??= rows.slice();
        const cur = next[i] as Row;
        const patch: Row = {
          ...cur,
          downloaded_bytes: it.downloaded_bytes,
          speed_bps: it.speed_bps,
          eta_secs: it.eta_secs ?? null,
          protocol: it.protocol ?? cur.protocol,
        };
        if (it.total_bytes !== undefined) patch.total_bytes = it.total_bytes;
        next[i] = patch;
      }
      return next ?? rows;
    }
    case "StateChanged": {
      const e = evt as Extract<DownloadEvent, { type: "StateChanged" }>;
      const i = index.get(e.id);
      if (i === undefined) return rows;
      const next = rows.slice();
      const cur = next[i] as Row;
      next[i] = { ...cur, state: e.to, speed_bps: e.to === "Running" ? cur.speed_bps : 0 };
      return next;
    }
    case "Completed": {
      const e = evt as Extract<DownloadEvent, { type: "Completed" }>;
      const i = index.get(e.id);
      if (i === undefined) return rows;
      const next = rows.slice();
      const cur = next[i] as Row;
      next[i] = { ...cur, state: "Completed", downloaded_bytes: e.total_bytes, total_bytes: e.total_bytes, final_path: e.final_path, speed_bps: 0, eta_secs: null };
      return next;
    }
    case "DownloadFailed": {
      const e = evt as Extract<DownloadEvent, { type: "DownloadFailed" }>;
      const i = index.get(e.id);
      if (i === undefined) return rows;
      const next = rows.slice();
      const cur = next[i] as Row;
      next[i] = { ...cur, state: "Failed", error_code: e.code, error_message: e.message, speed_bps: 0, eta_secs: null };
      return next;
    }
    default:
      return rows;
  }
}

/** Reactive application state of the signed-in workspace. */
export class Workspace {
  scope = $state<Scope>("read");
  rows = $state.raw<Row[]>([]);
  /** Whether the list was loaded once. */
  loaded = $state(false);
  stats = $state.raw<StatsResponse | null>(null);
  link = $state<LinkStatus>("connecting");
  filter = $state<StateFilter>("all");
  category = $state<string | null>(null);
  query = $state("");
  searchHits = $state.raw<Row[] | null>(null);
  loadError = $state<string | null>(null);
  notice = $state<string | null>(null);
  globalBps = $state(0);
  /** Which running downloads get no data. */
  readonly stalls = new Stalls({
    excused: () => this.link !== "live" || this.stats?.effective_max_bps === 0,
    ask: () => void this.loadStats(),
    onStill: () => (this.globalBps = 0),
  });

  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- plain lookup cache, never read reactively
  private index = new Map<string, number>();
  private events: EventsClient;
  private searchTimer: ReturnType<typeof setTimeout> | null = null;
  private searchSeq = 0;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private started = false;
  /** Set when the daemon rejects our session (expired / revoked): the shell returns to login. */
  onSignedOut: () => void = () => {};

  constructor() {
    this.events = new EventsClient(
      (e) => this.onEvent(e),
      () => void this.resync(),
      (s) => (this.link = s),
    );
  }

  get canControl(): boolean {
    return this.scope === "control" || this.scope === "admin";
  }
  get isAdmin(): boolean {
    return this.scope === "admin";
  }

  /** How many downloads a filter shows, from the daemon's counts (the list may be longer than the page). */
  count(filter: StateFilter): number {
    return Object.entries(this.stats?.counts_by_state ?? {}).reduce(
      (sum, [state, n]) => (GROUPS[filter]?.includes(state as DownloadState) ?? true ? sum + n : sum),
      0,
    );
  }

  visible = $derived.by(() => {
    const live = this.rows;
    // What a search has found goes on as well.
    const base = this.searchHits?.map((hit) => live[this.index.get(hit.id) ?? -1] ?? hit) ?? live;
    return base.filter((r) => matchesFilter(r, this.filter, this.category));
  });

  /** What happened while the page slept or was without a network is read at once. */
  private readonly comeBack = (): void => {
    if (document.visibilityState !== "visible") return;
    this.events.wake();
    void this.resync();
  };

  start(scope: Scope): void {
    this.scope = scope;
    this.started = true;
    this.events.start();
    document.addEventListener("visibilitychange", this.comeBack);
    window.addEventListener("online", this.comeBack);
  }

  stop(): void {
    this.started = false;
    document.removeEventListener("visibilitychange", this.comeBack);
    window.removeEventListener("online", this.comeBack);
    this.events.stop();
    this.stalls.destroy();
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    if (this.retryTimer !== null) clearTimeout(this.retryTimer);
    this.rows = [];
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- plain lookup cache, never read reactively
    this.index = new Map();
    this.searchHits = null;
  }

  private reindex(): void {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- plain lookup cache, never read reactively
    this.index = new Map(this.rows.map((r, i) => [r.id, i]));
  }

  private onEvent(evt: DownloadEvent): void {
    if (evt.type === "ProgressBatch") {
      const { global_bps, items } = evt as Extract<DownloadEvent, { type: "ProgressBatch" }>;
      this.globalBps = global_bps;
      this.stalls.heard();
      for (const { id, downloaded_bytes } of items) {
        if (this.rows[this.index.get(id) ?? -1]?.state === "Running") this.stalls.saw(id, downloaded_bytes, true);
      }
    }
    if (evt.type === "StateChanged") this.recount(evt as Extract<DownloadEvent, { type: "StateChanged" }>);
    const next = applyEvent(this.rows, this.index, evt);
    if (next !== this.rows) this.rows = next;
    if (["StateChanged", "Completed", "DownloadFailed"].includes(evt.type)) this.restartClock(evt as { id: string });
    // New downloads appear via StateChanged/Queued for an unknown id: pick them up.
    if (evt.type === "StateChanged" && !this.index.has((evt as { id: string }).id)) void this.resync();
    if (evt.type === "Completed" || evt.type === "DownloadFailed") void this.loadStats();
  }

  /** A new state of a download: the time without data begins again, if it runs. */
  private restartClock({ id, from, to }: { id: string; from?: DownloadState; to?: DownloadState }): void {
    // Without a new state, it is only news about a torrent or a folder.
    if (!to || from !== to) this.stalls.forget(id);
    const row = this.rows[this.index.get(id) ?? -1];
    if (row) this.stalls.follow(row);
  }

  /** Moves one download from its old state to the new one, so that the counts need no request. */
  private recount({ id, to }: { id: string; to: DownloadState }): void {
    const from = this.rows[this.index.get(id) ?? -1]?.state;
    if (!this.stats || !from || from === to) return;
    const counts = { ...this.stats.counts_by_state };
    counts[from] = Math.max(0, (counts[from] ?? 0) - 1);
    counts[to] = (counts[to] ?? 0) + 1;
    this.stats = { ...this.stats, counts_by_state: counts };
  }

  /** Full reload of the list and stats (initial load, reconnect, `Lagged`, after a mutation). */
  async resync(): Promise<void> {
    if (this.retryTimer !== null) clearTimeout(this.retryTimer);
    this.retryTimer = null;
    try {
      const all: Row[] = [];
      let cursor: string | undefined;
      while (all.length < MAX_ROWS) {
        const page = await api.list(PAGE, cursor);
        // eslint-disable-next-line svelte/prefer-svelte-reactivity -- plain lookup cache, never read reactively
        const prev = new Map(this.rows.map((r) => [r.id, r]));
        all.push(...page.items.map((s) => toRow(s, prev.get(s.id))));
        if (!page.next_cursor) break;
        cursor = page.next_cursor;
      }
      const before = this.rows;
      this.rows = all;
      this.reindex();
      for (const { id } of before) if (!this.index.has(id)) this.stalls.forget(id);
      for (const row of all) this.stalls.follow(row);
      this.loaded = true;
      this.loadError = null;
      await this.loadStats();
    } catch (err) {
      this.handleError(err, "Could not load downloads.");
      // Without an answer, the list would stay old or empty until the next event.
      if (this.started && err instanceof ApiError && err.status === 0) {
        if (this.retryTimer !== null) clearTimeout(this.retryTimer);
        this.retryTimer = setTimeout(() => void this.resync(), RETRY_MS);
      }
    }
  }

  async loadStats(): Promise<void> {
    try {
      this.stats = await api.stats();
    } catch (err) {
      this.handleError(err, null);
    }
  }

  /** A 401 means the session ended (expiry, revocation): go back to the login screen. */
  handleError(err: unknown, fallback: string | null): string {
    if (err instanceof ApiError && err.status === 401) {
      this.onSignedOut();
      return "Your session ended. Sign in again.";
    }
    const msg =
      err instanceof ApiError
        ? err.status === 403
          ? "Your key's scope does not allow that."
          : err.message
        : (fallback ?? "Request failed.");
    if (fallback !== null) this.loadError = msg;
    return msg;
  }

  setQuery(q: string): void {
    this.query = q;
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    const trimmed = q.trim();
    if (trimmed === "") {
      this.searchSeq++;
      this.searchHits = null;
      return;
    }
    this.searchTimer = setTimeout(() => void this.runSearch(trimmed), 250);
  }

  private async runSearch(q: string): Promise<void> {
    const seq = ++this.searchSeq;
    try {
      const res = await api.search(q);
      if (seq === this.searchSeq) this.searchHits = res.items.map((s) => toRow(s, this.rows[this.index.get(s.id) ?? -1]));
    } catch (err) {
      if (seq === this.searchSeq) this.notice = this.handleError(err, "Search failed.");
    }
  }

  /** Runs a mutation, surfaces failures, and refreshes state. */
  async act(fn: () => Promise<unknown>, done?: string): Promise<boolean> {
    try {
      await fn();
      if (done) this.notice = done;
      await this.resync();
      return true;
    } catch (err) {
      this.notice = this.handleError(err, "Request failed.");
      return false;
    }
  }
}
