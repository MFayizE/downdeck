import { cleanup, render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { detailsProps, mockActions, noWork } from "./__fixtures__/details";
import DetailsPanel from "./components/details/DetailsPanel.svelte";
import DownloadTable from "./components/list/DownloadTable.svelte";
import { Stalls } from "./stalls.svelte";
import { DEFAULT_COLUMN_PREFS, type DownloadRow } from "./types";
import { createSelection } from "./windowCache";

const row = (over: Partial<DownloadRow> = {}): DownloadRow => ({
  id: "a",
  state: "Running",
  url: "https://example.com/film.mkv",
  filename: "film.mkv",
  destDir: "D:/Downloads",
  totalBytes: 1000,
  downloadedBytes: 540,
  category: "Video",
  filePresence: "NotFinalized",
  errorCode: null,
  createdAt: 1,
  updatedAt: 1,
  completedAt: null,
  speedBps: 5_000_000,
  etaSecs: 90,
  ...over,
});

let excused = false;
let stalls: Stalls;
const ask = vi.fn();
const onStill = vi.fn();
const pass = (secs: number) => vi.advanceTimersByTime(secs * 1000);

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  excused = false;
  ask.mockReset();
  onStill.mockReset();
  stalls = new Stalls({ excused: () => excused, ask, onStill });
});
afterEach(() => {
  cleanup();
  stalls.destroy();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("a running download without data", () => {
  it("is told after 10 s, and the time counts up", () => {
    stalls.follow(row());
    pass(9);
    expect([stalls.isStill(row()), stalls.note(row())]).toEqual([false, ""]);
    pass(1);
    expect([stalls.isStill(row()), stalls.note(row())]).toEqual([true, "No data for 10 s"]);
    pass(49);
    expect(stalls.note(row())).toBe("No data for 59 s");
    pass(1);
    expect(stalls.note(row())).toBe("No data for 1 min");
    pass(150);
    expect(stalls.note(row())).toBe("No data for 3 min");
  });

  it("counts from the last new byte, and not from the last news", () => {
    stalls.saw("a", 540, true);
    for (let i = 0; i < 6; i += 1) {
      pass(2);
      stalls.saw("a", 540, true);
    }
    expect(stalls.note(row())).toBe("No data for 12 s");
    stalls.saw("a", 541, true);
    expect(stalls.note(row({ downloadedBytes: 541 }))).toBe("");
    // A list that was read again can be behind the progress.
    pass(11);
    stalls.follow(row({ downloadedBytes: 500 }));
    expect(stalls.note(row())).toBe("No data for 11 s");
  });

  it("starts anew after a pause", () => {
    stalls.follow(row());
    pass(20);
    stalls.follow(row({ state: "Paused" }));
    expect(stalls.note(row({ state: "Paused" }))).toBe("");
    expect(vi.getTimerCount()).toBe(0);
    stalls.follow(row());
    pass(5);
    expect(stalls.note(row())).toBe("");
  });

  it.each([
    ["counts no bytes", { downloadedBytes: 0, totalBytes: null }],
    ["has every byte", { downloadedBytes: 1000 }],
    ["only shares", { state: "Completed" as const, downloadedBytes: 1000 }],
    ["still connects", { state: "Probing" as const }],
  ])("is not told when it %s", (_, over) => {
    stalls.saw("a", 0);
    pass(60);
    expect(stalls.note(row(over))).toBe("");
  });

  it("is told when the size is unknown, or not one byte has come", () => {
    stalls.saw("a", 0);
    pass(10);
    expect(stalls.note(row({ totalBytes: null }))).toBe("No data for 10 s");
    expect(stalls.note(row({ downloadedBytes: 0 }))).toBe("No data for 10 s");
  });

  it("is not told while everything is on hold, and that time does not count", () => {
    stalls.follow(row());
    excused = true;
    pass(3600);
    // An old speed goes anyway.
    expect([stalls.isStill(row()), stalls.note(row())]).toEqual([true, ""]);
    excused = false;
    expect(stalls.note(row())).toBe("");
    pass(9);
    expect(stalls.note(row())).toBe("");
    pass(2);
    expect(stalls.note(row())).toBe("No data for 10 s");
  });

  it("does not count the sleep of the computer", () => {
    stalls.follow(row());
    pass(2);
    vi.setSystemTime(Date.now() + 8 * 3_600_000);
    pass(1);
    expect(stalls.note(row())).toBe("");
  });

  it("asks for other reasons before it is told, and not at every second", () => {
    stalls.follow(row());
    pass(7);
    expect(ask).not.toHaveBeenCalled();
    pass(1);
    expect(ask).toHaveBeenCalledTimes(1);
    pass(29);
    expect(ask).toHaveBeenCalledTimes(1);
    pass(1);
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it("ends the speed of all downloads only when the service says nothing", () => {
    stalls.follow(row());
    for (let i = 0; i < 10; i += 1) {
      pass(2);
      stalls.heard();
    }
    expect(onStill).not.toHaveBeenCalled();
    pass(10);
    expect(onStill).toHaveBeenCalled();
  });
});

describe("the main window", () => {
  const cells = () => [...document.querySelectorAll('[role="row"] [role="gridcell"]')].map((c) => c.textContent?.trim());

  it("says it in the list, instead of the speed and the time left", async () => {
    stalls.follow(row());
    render(DownloadTable, {
      rowOrder: ["a"],
      rowMap: new Map([["a", row()]]),
      totalCount: 1,
      rowHeight: 34,
      columns: DEFAULT_COLUMN_PREFS,
      sort: { field: "createdAt", dir: "desc" },
      selection: createSelection(),
      focusedIndex: 0,
      emptyMessage: "",
      work: noWork({ stalls }),
      onSelectionChange: vi.fn(),
      onFocusIndexChange: vi.fn(),
      onSortChange: vi.fn(),
      onColumnsChange: vi.fn(),
      onNeedMore: vi.fn(),
      actions: mockActions(),
    });
    expect(cells()).toEqual(expect.arrayContaining(["5.0 MB/s", "1m 30s"]));
    pass(25);
    await tick();
    expect(document.body.textContent).toContain("No data for 25 s");
    expect(document.body.textContent).not.toMatch(/MB\/s|1m 30s/);
    expect(document.body.textContent).toContain("54%");
  });

  it("says it in the details", async () => {
    stalls.follow(row());
    const props = { ...detailsProps(row()), work: noWork({ stalls }) };
    render(DetailsPanel, props);
    expect(document.body.textContent).toContain("5.0 MB/s · 1m 30s left");
    pass(70);
    await tick();
    const text = document.querySelector("header")?.textContent;
    expect(text).toContain("No data for 1 min");
    expect(text).not.toMatch(/MB\/s|left/);
    // A screen reader must not read out every second.
    expect(document.querySelector('[role="status"], [aria-live]')?.textContent ?? "").not.toContain("No data");
  });
});
