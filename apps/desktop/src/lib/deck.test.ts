import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Deck } from "./deck.svelte";
import { formatStateLabel } from "./format";
import { api } from "./ipc";
import { Notices } from "./notices.svelte";
import { Preferences } from "./preferences.svelte";
import type { DiscreteEventView, DownloadRow, DownloadState, StatsView } from "./types";

const row = (id: string, state: DownloadState = "Running", createdAt = 1): DownloadRow => ({
  id,
  state,
  url: `https://example.com/${id}`,
  filename: `${id}.iso`,
  destDir: "D:/Downloads",
  totalBytes: 1000,
  downloadedBytes: 10,
  category: "General",
  filePresence: "NotFinalized",
  errorCode: null,
  createdAt,
  updatedAt: 1,
  completedAt: null,
});

/** What the daemon has. */
let daemon: DownloadRow[] = [];
let deck: Deck;

const stats = (): StatsView => {
  const countsByState: Record<string, number> = {};
  for (const { state } of daemon) countsByState[state] = (countsByState[state] ?? 0) + 1;
  return { countsByState, countsByCategory: {}, globalBps: 0, active: 0, queued: 0 };
};
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(async () => {
  daemon = [row("b", "Running", 2), row("a", "Running", 1)];
  vi.spyOn(api, "getStats").mockImplementation(async () => stats());
  vi.spyOn(api, "listDownloads").mockImplementation(async ({ states } = {}) => ({
    items: daemon.filter((r) => !states?.length || states.includes(r.state)).map((r) => ({ ...r })),
    nextCursor: null,
  }));
  const prefs = new Preferences();
  deck = new Deck(prefs, new Notices(prefs));
  await deck.refresh();
});

afterEach(() => {
  deck.destroy();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("downloads that another program adds", () => {
  const started: DiscreteEventView = {
    type: "state_changed",
    id: "c",
    from: "Queued",
    to: "Running",
    tsMs: 1,
  };

  it("appear with the first event about them", async () => {
    daemon = [row("c", "Running", 3), ...daemon];
    deck.event(started);
    await settled();
    expect(deck.rowOrder).toEqual(["c", "b", "a"]);
    expect(deck.rowMap.get("c")?.filename).toBe("c.iso");
  });

  it("appear with the next counters when no event tells of them", async () => {
    daemon = [row("c", "Paused", 3), ...daemon];
    await deck.loadStats();
    await settled();
    expect(deck.rowOrder).toEqual(["c", "b", "a"]);
  });

  it("appear in the view that they move to", async () => {
    deck.setFilter("Completed");
    await settled();
    expect(deck.rowOrder).toEqual([]);
    daemon = [row("b", "Completed", 2), row("a", "Running", 1)];
    deck.event({ type: "completed", id: "b", totalBytes: 1000, blake3Hex: "" });
    await settled();
    expect(deck.rowOrder).toEqual(["b"]);
  });

  it("appear when another one leaves the view at the same moment", async () => {
    deck.setFilter("Active");
    await settled();
    daemon = [row("c", "Probing", 3), row("b", "Completed", 2), row("a", "Running", 1)];
    deck.event({ type: "completed", id: "b", totalBytes: 1000, blake3Hex: "" });
    await settled();
    deck.event({ type: "state_changed", id: "c", from: "Queued", to: "Probing", tsMs: 1 });
    await settled();
    expect(deck.rowOrder).toEqual(["c", "a"]);
  });

  it("do not cause one request each when there are many", async () => {
    const list = vi.mocked(api.listDownloads);
    list.mockClear();
    const many = Array.from({ length: 50 }, (_, i) => row(`n${i}`, "Queued", 10 + i));
    daemon = [...many, ...daemon];
    for (const { id } of many) {
      deck.event({ type: "state_changed", id, from: "Queued", to: "Probing", tsMs: 1 });
    }
    await settled();
    expect(deck.rowOrder).toHaveLength(52);
    expect(list.mock.calls.length).toBeLessThanOrEqual(2);
  });

  it("do not move the cursor of a view that was opened in the meantime", async () => {
    deck.focusedIndex = 1;
    daemon = [row("c", "Running", 3), ...daemon];
    await deck.loadStats();
    deck.setFilter("Active");
    await settled();
    expect(deck.rowOrder).toEqual(["c", "b", "a"]);
    expect(deck.focusedIndex).toBe(0);
  });

  it("do not take back a key press", async () => {
    let answer: () => void = () => {};
    vi.mocked(api.listDownloads).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answer = () => resolve({ items: daemon, nextCursor: null });
        }),
    );
    daemon = [row("c", "Running", 3), ...daemon];
    await deck.loadStats();
    deck.focusedIndex = 1;
    answer();
    await settled();
    expect(deck.targets()).toEqual(["a"]);
  });

  it("leave the keyboard cursor on its download", async () => {
    deck.focusedIndex = 1;
    expect(deck.targets()).toEqual(["a"]);
    daemon = [row("c", "Running", 3), ...daemon];
    deck.event(started);
    await settled();
    expect(deck.targets()).toEqual(["a"]);
  });

  it("do not bring back rows whose removal can still be undone", async () => {
    vi.spyOn(api, "deleteDownload").mockResolvedValue(undefined);
    deck.remove(["a"]);
    daemon = [row("c", "Running", 3), ...daemon];
    deck.event(started);
    await settled();
    expect(deck.rowOrder).toEqual(["c", "b"]);
    deck.undoRemoval();
    await settled();
    expect(deck.rowOrder).toEqual(["c", "b", "a"]);
  });
});

it("drops what the save window has deleted, also when a late event tells of it", async () => {
  deck.selection = { ...deck.selection, ids: new Set(["a"]) };
  daemon = [row("b", "Running", 2)];
  deck.event({ type: "removed", id: "a" });
  deck.event({ type: "state_changed", id: "a", from: "Running", to: "Cancelled", tsMs: 1 });
  await settled();
  expect(deck.rowOrder).toEqual(["b"]);
  expect(deck.selection.ids.size).toBe(0);
});

it("reads the list only when there is something new", async () => {
  const list = vi.mocked(api.listDownloads);
  list.mockClear();
  deck.event({ type: "state_changed", id: "a", from: "Running", to: "Paused", tsMs: 1 });
  await deck.loadStats();
  await settled();
  expect(list).not.toHaveBeenCalled();
});

it("does not add the next page of a list that was read again", async () => {
  type Page = Awaited<ReturnType<typeof api.listDownloads>>;
  const list = vi.mocked(api.listDownloads);
  list.mockResolvedValueOnce({ items: [row("b", "Running", 2)], nextCursor: "after b" });
  await deck.load();
  let answer: (page: Page) => void = () => {};
  list.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
  const more = deck.loadMore();
  list.mockResolvedValueOnce({ items: [row("c", "Running", 3)], nextCursor: "after c" });
  await deck.load();
  answer({ items: [row("a", "Running", 1)], nextCursor: null });
  await more;
  expect(deck.rowOrder).toEqual(["c"]);
  // The row between them comes with the right page.
  list.mockResolvedValueOnce({ items: daemon, nextCursor: null });
  await deck.loadMore();
  expect(list.mock.lastCall?.[0]).toMatchObject({ cursor: "after c" });
  expect(deck.rowOrder).toEqual(["c", "b", "a"]);
});

it("ignores the answer to an older request", async () => {
  let answerOld: (page: { items: DownloadRow[]; nextCursor: null }) => void = () => {};
  vi.mocked(api.listDownloads).mockImplementationOnce(
    () => new Promise((resolve) => (answerOld = resolve)),
  );
  const old = deck.load();
  await deck.load();
  answerOld({ items: [], nextCursor: null });
  await old;
  expect(deck.rowOrder).toEqual(["b", "a"]);
});

it("deletes files without cancelling first, and says when one stays", async () => {
  const cancel = vi.spyOn(api, "cancelDownload").mockResolvedValue(undefined);
  const trash = vi
    .spyOn(api, "trashDownload")
    .mockResolvedValueOnce(undefined)
    .mockRejectedValueOnce(new Error("in use"))
    .mockRejectedValueOnce({ kind: "api", status: 422, message: "no recycle bin" });
  const remove = vi.spyOn(api, "deleteDownload").mockResolvedValue(undefined);
  const show = vi.spyOn(Notices.prototype, "show");
  expect(await deck.deleteFiles(["a", "b", "c"], false)).toEqual(["c"]);
  expect(cancel).not.toHaveBeenCalled();
  expect(trash.mock.calls).toEqual([["a"], ["b"], ["c"]]);
  expect(remove).not.toHaveBeenCalled();
  expect(show).toHaveBeenCalledExactlyOnceWith(
    expect.stringContaining("1 file was not deleted"),
    "err",
  );
  expect(await deck.deleteFiles(["c"], true)).toEqual([]);
  expect(remove.mock.calls).toEqual([["c", true]]);
});

it("shows the new name and folder of a running download that has moved", async () => {
  const summary = { ...row("a"), filename: "film.iso", destDir: "E:/Films", downloadedBytes: 1 };
  vi.spyOn(api, "getDownloadDetail").mockResolvedValue({ summary } as never);
  const changed = vi.fn();
  deck.onChanged = changed;
  deck.event({ type: "state_changed", id: "a", from: "Running", to: "Running", tsMs: 1 });
  await settled();
  expect(deck.rowMap.get("a")).toMatchObject({
    filename: "film.iso",
    destDir: "E:/Films",
    state: "Running",
    downloadedBytes: 10,
  });
  expect(changed).toHaveBeenCalledWith("a");
  expect(deck.logs.get("a")?.at(-1)).toContain("Moved to the chosen folder");
});

it("tells a download that tries again from one that waits for its turn", async () => {
  const summary = { ...row("a", "Queued"), errorCode: "INTERNAL_ERROR" };
  vi.spyOn(api, "getDownloadDetail").mockResolvedValue({ summary } as never);
  deck.event({ type: "state_changed", id: "a", from: "Running", to: "Queued", tsMs: 1 });
  await settled();
  const waiting = deck.rowMap.get("a");
  expect(formatStateLabel("Queued", null, waiting?.errorCode)).toBe("Trying again");
  deck.event({ type: "state_changed", id: "a", from: "Queued", to: "Probing", tsMs: 2 });
  expect(deck.rowMap.get("a")?.errorCode).toBeNull();
  expect(formatStateLabel("Queued", null, null)).toBe("Queued");
});

it("says why a download failed, and that a complete file can be opened", () => {
  const notify = vi.spyOn(Notices.prototype, "notify");
  const message = "The server was not found. Details: no such host";
  deck.event({ type: "download_failed", id: "a", code: "NetworkError", message } as never);
  expect(deck.rowMap.get("a")?.errorMessage).toBe(message);
  expect(notify).toHaveBeenLastCalledWith("Failed: a.iso. The server was not found.", "err");
  deck.event({ type: "completed", id: "a", totalBytes: 5 } as never);
  expect(deck.rowMap.get("a")?.filePresence).toBe("Present");
});

describe("an action that fails", () => {
  const first = { kind: "api", message: "The disk is full." };
  const actions: [string, string, keyof typeof api, () => Promise<void>][] = [
    ["resume", "Could not resume the download.", "resumeDownload", () => deck.resume(["a", "b"])],
    ["pause", "Could not pause the download.", "pauseDownload", () => deck.pause(["a", "b"])],
    ["cancel", "Could not cancel the download.", "cancelDownload", () => deck.cancel(["a", "b"])],
    ["arrange", "Could not change the order.", "changeDownload", () => deck.arrange(["a", "b"], "last")],
    ["stopSharing", "Could not stop the sharing.", "changeDownload", () => deck.stopSharing([row("a"), row("b")])],
    ["again", "Could not download it again.", "resumeDownload", () => deck.again(["a", "b"])],
  ];

  it.each(actions)("%s says why, and goes on with the others", async (_, sentence, command, run) => {
    const show = vi.spyOn(Notices.prototype, "show");
    const call = vi.spyOn(api, command) as unknown as ReturnType<typeof vi.fn>;
    call.mockRejectedValueOnce(first).mockRejectedValueOnce({ message: "second" });
    await run();
    expect(call).toHaveBeenCalledTimes(2);
    expect(show).toHaveBeenCalledExactlyOnceWith("The disk is full.", "err");
    show.mockClear();
    call.mockReset().mockRejectedValueOnce(undefined).mockResolvedValue(undefined);
    await run();
    expect(show).toHaveBeenCalledExactlyOnceWith(sentence, "err");
    show.mockClear();
    call.mockReset().mockResolvedValue(undefined);
    await run();
    expect(show).not.toHaveBeenCalled();
  });

  it("puts a row back that could not be removed, and says so", async () => {
    const show = vi.spyOn(Notices.prototype, "show");
    vi.spyOn(api, "deleteDownload").mockRejectedValue(first);
    vi.useFakeTimers();
    deck.remove(["a"]);
    expect(deck.rowOrder).toEqual(["b"]);
    await vi.advanceTimersByTimeAsync(8000);
    expect(show).toHaveBeenCalledExactlyOnceWith("1 item was not removed. The disk is full.", "err");
    expect(deck.rowOrder).toEqual(["b", "a"]);
  });

  it("does not bring back what is gone already", async () => {
    const show = vi.spyOn(Notices.prototype, "show");
    vi.spyOn(api, "deleteDownload").mockRejectedValue({ kind: "api", status: 404, message: "gone" });
    vi.useFakeTimers();
    deck.remove(["a"]);
    await vi.advanceTimersByTimeAsync(8000);
    expect(show).not.toHaveBeenCalled();
    expect(deck.rowOrder).toEqual(["b"]);
  });
});

it("reads the list again by itself when the first reading fails", async () => {
  vi.useFakeTimers();
  const prefs = new Preferences();
  const late = new Deck(prefs, new Notices(prefs));
  const list = vi.mocked(api.listDownloads);
  list.mockRejectedValueOnce({ message: "no answer" }).mockRejectedValueOnce({ message: "no answer" });
  await late.refresh();
  expect(late.loaded).toBe(false);
  await vi.advanceTimersByTimeAsync(6000);
  expect(late.loaded).toBe(true);
  expect(late.rowOrder).toEqual(["b", "a"]);
  list.mockClear();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(list).not.toHaveBeenCalled();
  // Closed: nothing is asked any more.
  list.mockRejectedValueOnce({ message: "no answer" });
  await late.load();
  late.destroy();
  list.mockClear();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(list).not.toHaveBeenCalled();
});

it("knows which download gets no data, also when only the clock goes on", async () => {
  vi.useFakeTimers();
  deck.destroy();
  const prefs = new Preferences();
  deck = new Deck(prefs, new Notices(prefs));
  deck.connection = { state: "connected", daemonVersion: "0.5.0", portable: false };
  await deck.refresh();
  const news = (downloadedBytes: number, speedBps: number) =>
    deck.progress({
      seq: 1,
      tsMs: 1,
      globalBps: speedBps,
      items: [{ id: "a", downloadedBytes, totalBytes: 1000, speedBps, etaSecs: null, activeWorkers: 1, protocol: "h2" }],
    } as never);
  const note = (id: string) => deck.stalls.note(deck.rowMap.get(id)!);
  news(20, 5000);
  await vi.advanceTimersByTimeAsync(5000);
  news(30, 5000);
  await vi.advanceTimersByTimeAsync(7000);
  expect([note("a"), note("b")]).toEqual(["", "No data for 12 s"]);
  expect(deck.stats.globalBps).toBe(0);
  await vi.advanceTimersByTimeAsync(4000);
  expect(note("a")).toBe("No data for 11 s");
  // The schedule holds everything.
  deck.stats = { ...deck.stats, effectiveMaxBps: 0 };
  expect(note("a")).toBe("");
  deck.event({ type: "state_changed", id: "a", from: "Running", to: "Paused", tsMs: 1 });
  deck.event({ type: "state_changed", id: "a", from: "Paused", to: "Running", tsMs: 1 });
  deck.stats = { ...deck.stats, effectiveMaxBps: null };
  expect(note("a")).toBe("");
});

it("ignores an event that it does not know", () => {
  const before = deck.rowOrder;
  expect(() => deck.event({ type: "heartbeat" } as never)).not.toThrow();
  expect(deck.rowOrder).toBe(before);
});

it("says once that a choice could not be stored", async () => {
  const store = vi.spyOn(api, "updateUiPreferences").mockRejectedValue({ message: "no" });
  const prefs = new Preferences();
  prefs.onProblem = vi.fn();
  prefs.update({ theme: "dark" });
  prefs.update({ theme: "light" });
  await settled();
  expect(prefs.onProblem).toHaveBeenCalledTimes(1);
  store.mockResolvedValueOnce(undefined as never);
  prefs.update({ theme: "dark" });
  await settled();
  prefs.update({ theme: "light" });
  await settled();
  expect(prefs.onProblem).toHaveBeenCalledTimes(2);
});
