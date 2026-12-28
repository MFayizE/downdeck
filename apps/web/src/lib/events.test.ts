import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { backoffSchedule, EventsClient } from "./events";
import { explainLoginError } from "./explain";
import { parseUrls } from "./parseUrls";
import { ApiError } from "./api";

describe("reconnect backoff", () => {
  it("doubles from 1s and caps at 30s", () => {
    expect(backoffSchedule(8)).toEqual([1000, 2000, 4000, 8000, 16000, 30000, 30000, 30000]);
  });
});

describe("login error guidance", () => {
  it("explains each failure without echoing anything secret", () => {
    expect(explainLoginError(new ApiError(429, "UNAUTHORIZED", "x", 60))).toContain("about 60 seconds");
    expect(explainLoginError(new ApiError(429, "UNAUTHORIZED", "x"))).toContain("Too many failed attempts");
    expect(explainLoginError(new ApiError(403, "UNAUTHORIZED", "cookie_login_disabled"))).toContain("listening without TLS");
    expect(explainLoginError(new ApiError(403, "UNAUTHORIZED", "origin mismatch"))).toContain("public origin");
    expect(explainLoginError(new ApiError(401, "UNAUTHORIZED", "authentication required"))).toContain("not accepted");
    expect(explainLoginError(new ApiError(503, "CONFLICT", "busy"))).toContain("busy");
    expect(explainLoginError(new ApiError(0, "NETWORK", "n"))).toContain("Cannot reach");
    expect(explainLoginError(new Error("ddk_aaaaaaaa_secret"))).toBe("Sign-in failed.");
  });
});

describe("parseUrls", () => {
  it("keeps one trimmed URL per non-empty line", () => {
    const text = " https://a/x \r\n\n  magnet:?xt=urn:btih:abc\nhttps://a/x";
    expect(parseUrls(text)).toEqual({ urls: ["https://a/x", "magnet:?xt=urn:btih:abc"], problem: null });
    expect(parseUrls("   \n")).toEqual({ urls: [], problem: null });
  });

  it("writes out a pattern, and says what it cannot use", () => {
    expect(parseUrls("https://a.test/p[08-10].zip").urls).toEqual(["08", "09", "10"].map((n) => `https://a.test/p${n}.zip`));
    expect(parseUrls("https://a.test/[1-9999]").problem).toContain("more than 500 links");
    const mixed = parseUrls("hello\nhttps://a.test/1");
    expect(mixed.urls).toEqual(["https://a.test/1"]);
    expect(mixed.problem).toContain("“hello” is not a link");
  });
});

describe("the live connection", () => {
  class Socket {
    static all: Socket[] = [];
    onopen: (() => void) | null = null;
    onmessage: ((m: { data: unknown }) => void) | null = null;
    onclose: (() => void) | null = null;
    closed = false;
    constructor() {
      Socket.all.push(this);
    }
    close() {
      this.closed = true;
    }
  }
  const onEvent = vi.fn();
  const onResync = vi.fn();
  const onStatus = vi.fn();
  let client: EventsClient;
  const last = () => Socket.all.at(-1)!;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("WebSocket", Socket);
    Socket.all = [];
    for (const mock of [onEvent, onResync, onStatus]) mock.mockReset();
    client = new EventsClient(onEvent, onResync, onStatus);
    client.start();
    last().onopen?.();
  });
  afterEach(() => {
    client.stop();
    expect(vi.getTimerCount()).toBe(0);
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it.each(["Heartbeat", "heartbeat", "ServerHeartbeat"])("is made again when the heartbeat stops: %s", (type) => {
    const old = last();
    old.onmessage?.({ data: JSON.stringify({ type, ts_ms: 1 }) });
    expect(onEvent).not.toHaveBeenCalled();
    vi.advanceTimersByTime(44_000);
    // Any news are a sign of life.
    old.onmessage?.({ data: "not even JSON" });
    vi.advanceTimersByTime(44_000);
    expect(old.closed).toBe(false);
    vi.advanceTimersByTime(1000);
    expect(old.closed).toBe(true);
    expect(onStatus).toHaveBeenLastCalledWith("reconnecting");
    vi.advanceTimersByTime(1000);
    expect(Socket.all).toHaveLength(2);
    last().onopen?.();
    expect(onResync).toHaveBeenCalledTimes(2);
    // Whether this server has a heartbeat is not known yet.
    vi.advanceTimersByTime(600_000);
    expect(Socket.all).toHaveLength(2);
  });

  it("stays while an older server without a heartbeat has nothing to say", () => {
    last().onmessage?.({ data: JSON.stringify({ type: "StateChanged", id: "a" }) });
    vi.advanceTimersByTime(3_600_000);
    expect(Socket.all).toHaveLength(1);
  });

  it("does not trip over what it does not know", () => {
    for (const data of ["null", "7", "[]", '{"a":1}', new ArrayBuffer(2)]) last().onmessage?.({ data });
    expect(onEvent).not.toHaveBeenCalled();
    last().onmessage?.({ data: '{"type":"SomethingNew"}' });
    expect(onEvent).toHaveBeenCalledTimes(1);
  });

  it("does not wait for the next try when it is woken", () => {
    for (let i = 0; i < 4; i += 1) {
      last().onclose?.();
      if (i < 3) vi.advanceTimersByTime(30_000);
    }
    expect(Socket.all).toHaveLength(4);
    client.wake();
    expect(Socket.all).toHaveLength(5);
    // One that is there stays.
    client.wake();
    expect(Socket.all).toHaveLength(5);
  });
});
