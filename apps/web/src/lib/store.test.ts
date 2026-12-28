import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api, ApiError } from "./api";
import { applyEvent, matchesFilter, toRow, Workspace } from "./store.svelte";
import type { DownloadSummary, Row } from "./types";

const summary = (id: string, over: Partial<DownloadSummary> = {}): DownloadSummary => ({
  id,
  state: "Running",
  original_url: `https://example.com/${id}`,
  filename: `${id}.bin`,
  dest_dir: "/d",
  downloaded_bytes: 0,
  category: "General",
  created_at: 1,
  updated_at: 1,
  ...over,
});

function table(...ids: string[]): { rows: Row[]; index: Map<string, number> } {
  const rows = ids.map((id) => toRow(summary(id)));
  return { rows, index: new Map(rows.map((r, i) => [r.id, i])) };
}

describe("applyEvent reducer", () => {
  it("patches only the rows named in a ProgressBatch, immutably", () => {
    const { rows, index } = table("a", "b");
    const next = applyEvent(rows, index, {
      type: "ProgressBatch",
      seq: 1,
      ts_ms: 1,
      global_bps: 10,
      items: [{ id: "b", downloaded_bytes: 500, total_bytes: 1000, speed_bps: 99, eta_secs: 5, protocol: "h2" }],
    });
    expect(next).not.toBe(rows);
    expect(next[0]).toBe(rows[0]);
    expect(next[1]).toMatchObject({ downloaded_bytes: 500, total_bytes: 1000, speed_bps: 99, eta_secs: 5, protocol: "h2" });
    expect(rows[1]?.downloaded_bytes).toBe(0);
  });

  it("returns the same array for unknown ids and unrelated events", () => {
    const { rows, index } = table("a");
    expect(applyEvent(rows, index, { type: "ProgressBatch", seq: 1, ts_ms: 1, global_bps: 0, items: [{ id: "zz", downloaded_bytes: 1, speed_bps: 1 }] })).toBe(rows);
    expect(applyEvent(rows, index, { type: "StateChanged", id: "zz", from: "Queued", to: "Running", ts_ms: 1 })).toBe(rows);
    expect(applyEvent(rows, index, { type: "SmartRefreshRequired" })).toBe(rows);
    expect(applyEvent(rows, index, { type: "Lagged", missed: 3 })).toBe(rows);
  });

  it("applies StateChanged, Completed and DownloadFailed", () => {
    const { rows, index } = table("a");
    const paused = applyEvent(rows, index, { type: "StateChanged", id: "a", from: "Running", to: "Paused", ts_ms: 1 });
    expect(paused[0]?.state).toBe("Paused");
    expect(paused[0]?.speed_bps).toBe(0);
    const done = applyEvent(paused, index, { type: "Completed", id: "a", final_path: "/d/a.bin", total_bytes: 42, blake3_hex: "x" });
    expect(done[0]).toMatchObject({ state: "Completed", downloaded_bytes: 42, total_bytes: 42, final_path: "/d/a.bin" });
    const failed = applyEvent(done, index, { type: "DownloadFailed", id: "a", code: "NETWORK", message: "m", retryable: true });
    expect(failed[0]).toMatchObject({ state: "Failed", error_code: "NETWORK" });
  });

  it("filters by state group and category", () => {
    const r = toRow(summary("a", { state: "Paused", category: "Video" }));
    expect(matchesFilter(r, "all", null)).toBe(true);
    expect(matchesFilter(r, "paused", null)).toBe(true);
    expect(matchesFilter(r, "active", null)).toBe(false);
    expect(matchesFilter(r, "all", "Video")).toBe(true);
    expect(matchesFilter(r, "all", "Audio")).toBe(false);
    expect(matchesFilter(toRow(summary("b", { state: "Cancelled" })), "failed", null)).toBe(true);
  });
});

describe("counts", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("follow a new state at once, without a request", async () => {
    class Socket {
      static last: Socket | null = null;
      onmessage: (message: { data: string }) => void = () => {};
      constructor() {
        Socket.last = this;
      }
      close() {}
    }
    vi.stubGlobal("WebSocket", Socket);
    vi.spyOn(api, "list").mockResolvedValue({ items: [summary("a"), summary("b", { state: "Paused" })] });
    const stats = vi.spyOn(api, "stats").mockResolvedValue({
      counts_by_state: { Running: 1, Paused: 1 },
      counts_by_category: {},
      global_bps: 0,
      active: 1,
      queued: 0,
    });
    const store = new Workspace();
    store.start("control");
    await store.resync();
    const asked = stats.mock.calls.length;

    const event = { type: "StateChanged", id: "a", from: "Running", to: "Paused", ts_ms: 1 };
    Socket.last?.onmessage({ data: JSON.stringify(event) });

    expect([store.count("active"), store.count("paused"), store.count("all")]).toEqual([0, 2, 2]);
    expect(stats).toHaveBeenCalledTimes(asked);
    store.stop();
  });
});

describe("the list", () => {
  class Socket {
    static last: Socket;
    onopen: () => void = () => {};
    onmessage: (message: { data: string }) => void = () => {};
    constructor() {
      Socket.last = this;
    }
    close() {}
  }
  const tell = (event: object) => Socket.last.onmessage({ data: JSON.stringify(event) });
  const progress = (downloaded_bytes: number, speed_bps: number) =>
    tell({ type: "ProgressBatch", seq: 1, ts_ms: 1, global_bps: speed_bps, items: [{ id: "a", downloaded_bytes, speed_bps }] });
  const list = vi.fn();
  let stats: object;
  let store: Workspace;

  beforeEach(async () => {
    vi.useFakeTimers();
    vi.stubGlobal("WebSocket", Socket);
    stats = { counts_by_state: { Running: 1 }, counts_by_category: {}, global_bps: 0, active: 1, queued: 0 };
    list.mockReset().mockResolvedValue({ items: [summary("a", { downloaded_bytes: 540, total_bytes: 1000 })] });
    vi.spyOn(api, "list").mockImplementation(list);
    vi.spyOn(api, "stats").mockImplementation(async () => structuredClone(stats) as never);
    store = new Workspace();
    store.start("control");
    Socket.last.onopen();
    await vi.advanceTimersByTimeAsync(0);
  });
  afterEach(() => {
    store.stop();
    expect(vi.getTimerCount()).toBe(0);
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });
  const note = () => store.stalls.note(store.rows[0]!);

  it("knows which download gets no data, with and without news about it", async () => {
    progress(541, 5000);
    for (let i = 0; i < 6; i += 1) {
      await vi.advanceTimersByTimeAsync(2000);
      progress(541, 0);
    }
    expect(note()).toBe("No data for 12 s");
    tell({ type: "RuleApplied", id: "a" });
    expect(note()).toBe("No data for 12 s");
    progress(600, 5000);
    expect(note()).toBe("");
    await vi.advanceTimersByTimeAsync(70_000);
    expect(note()).toBe("No data for 1 min");
    expect(store.globalBps).toBe(0);
    tell({ type: "StateChanged", id: "a", from: "Running", to: "Paused", ts_ms: 1 });
    tell({ type: "StateChanged", id: "a", from: "Paused", to: "Running", ts_ms: 1 });
    expect(note()).toBe("");
  });

  it("does not blame the server while the schedule holds everything", async () => {
    stats = { ...stats, effective_max_bps: 0 };
    await vi.advanceTimersByTimeAsync(60_000);
    expect(note()).toBe("");
    expect(store.stalls.isStill(store.rows[0]!)).toBe(true);
  });

  it("is read again when the page is seen again, and when the network is back", async () => {
    list.mockClear();
    const seen = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(list).not.toHaveBeenCalled();
    seen.mockReturnValue("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(list).toHaveBeenCalledTimes(1);
    window.dispatchEvent(new Event("online"));
    expect(list).toHaveBeenCalledTimes(2);
    store.stop();
    window.dispatchEvent(new Event("online"));
    expect(list).toHaveBeenCalledTimes(2);
  });

  it("is read again by itself after no answer", async () => {
    list.mockRejectedValueOnce(new ApiError(0, "TIMEOUT", "The server did not answer in time."));
    await store.resync();
    expect(store.loadError).toContain("in time");
    await vi.advanceTimersByTimeAsync(5000);
    expect(store.loadError).toBeNull();
  });

  it("ignores an event that it does not know", () => {
    const before = store.rows;
    for (const event of [{ type: "Heartbeat" }, { type: "SomethingNew", id: "a" }]) tell(event);
    expect(store.rows).toBe(before);
  });
});
