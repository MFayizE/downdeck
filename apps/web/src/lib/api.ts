// The ONLY network entry point of the Web UI (rule W-9): same-origin `v1/*`, cookie session,
// CSRF value held in this module's memory (never in a browser storage API, never in a URL).
import type {
  AuthSession,
  DownloadDiagnostics,
  DownloadPeers,
  EnqueueResponse,
  Health,
  ListDownloadsResponse,
  Scope,
  SearchResponse,
  SettingsView,
  StatsResponse,
} from "./types";

const CSRF_HEADER = "X-Downdeck-CSRF";
/** After that, the user hears that there is no answer, instead of waiting for ever. */
const TIME_LIMIT_MS = 30_000;
/** For work on many downloads or on a whole file: each running download may take seconds to stop. */
const LONG_TIME_LIMIT_MS = 180_000;

/** In-memory only: lost on reload, which simply asks the user to sign in again. */
let csrfToken: string | null = null;

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly retryAfterSecs: number | null;
  constructor(status: number, code: string, message: string, retryAfterSecs: number | null = null) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.retryAfterSecs = retryAfterSecs;
  }
}

interface CallOptions {
  body?: unknown;
  /** Login is the one state-changing call that cannot carry a CSRF value yet. */
  withCsrf?: boolean;
  /** The body as it was sent, for a file that must not change by one byte. */
  asFile?: boolean;
  timeLimitMs?: number;
}

/** `path` has no leading slash: it is relative to the page, which may be below a base path. */
async function call<T>(method: string, path: string, opts: CallOptions = {}): Promise<T> {
  const headers: Record<string, string> = { Accept: "application/json" };
  if (opts.body !== undefined) headers["Content-Type"] = "application/json";
  const changesState = method !== "GET" && method !== "HEAD";
  if (changesState && opts.withCsrf !== false && csrfToken !== null) {
    headers[CSRF_HEADER] = csrfToken;
  }
  const abort = new AbortController();
  // It counts for the body as well: a connection can also die in the middle of it.
  const timer = setTimeout(() => abort.abort(), opts.timeLimitMs ?? TIME_LIMIT_MS);
  try {
    return await exchange<T>(path, opts, {
      method,
      headers,
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
      signal: abort.signal,
      ...(opts.body !== undefined ? { body: JSON.stringify(opts.body) } : {}),
    });
  } catch (err) {
    if (abort.signal.aborted) throw new ApiError(0, "TIMEOUT", "The server did not answer in time.");
    throw err instanceof ApiError ? err : new ApiError(0, "NETWORK", "Cannot reach the daemon.");
  } finally {
    clearTimeout(timer);
  }
}

async function exchange<T>(path: string, opts: CallOptions, init: RequestInit): Promise<T> {
  const res = await fetch(path, init);
  if (!res.ok) {
    let code = "ERROR";
    let message = res.statusText || `HTTP ${res.status}`;
    try {
      const env = (await res.json()) as { error?: { code?: string; message?: string } };
      code = env.error?.code ?? code;
      message = env.error?.message ?? message;
    } catch {
      // Non-JSON error body: keep the status text.
    }
    const retry = Number(res.headers.get("Retry-After"));
    throw new ApiError(res.status, code, message, Number.isFinite(retry) && retry > 0 ? retry : null);
  }
  if (res.status === 204) return undefined as T;
  return (opts.asFile ? await res.blob() : await res.json()) as T;
}

const enc = encodeURIComponent;

export const api = {
  /** Exchanges the API key for a cookie session. The key is never stored by the UI. */
  async login(key: string): Promise<{ scope: Scope }> {
    const s = await call<AuthSession>("POST", "v1/auth/session", {
      body: { key },
      withCsrf: false,
    });
    csrfToken = s.csrf;
    return { scope: s.scope };
  },
  async logout(): Promise<void> {
    try {
      await call<void>("DELETE", "v1/auth/session");
    } finally {
      csrfToken = null;
    }
  },
  clearSession(): void {
    csrfToken = null;
  },
  hasCsrf: (): boolean => csrfToken !== null,

  health: () => call<Health>("GET", "v1/health"),
  stats: () => call<StatsResponse>("GET", "v1/stats"),
  list: (limit: number, cursor?: string) =>
    call<ListDownloadsResponse>(
      "GET",
      `v1/downloads?limit=${limit}${cursor ? `&cursor=${enc(cursor)}` : ""}`,
    ),
  search: (q: string, limit = 200) =>
    call<SearchResponse>("GET", `v1/history/search?q=${enc(q)}&limit=${limit}`),
  peers: (id: string) => call<DownloadPeers>("GET", `v1/downloads/${enc(id)}/peers`),
  diagnostics: (id: string) => call<DownloadDiagnostics>("GET", `v1/downloads/${enc(id)}/diagnostics`),
  /** The signed receipt of a completed download. Parsing it here could round its numbers. */
  receipt: (id: string) => call<Blob>("GET", `v1/downloads/${enc(id)}/receipt`, { asFile: true, timeLimitMs: LONG_TIME_LIMIT_MS }),
  settings: () => call<SettingsView>("GET", "v1/settings"),

  add: (url: string, paused: boolean) =>
    call<EnqueueResponse>("POST", "v1/downloads", { body: { url, start_paused: paused } }),
  pause: (id: string) => call<void>("POST", `v1/downloads/${enc(id)}/pause`),
  resume: (id: string) => call<void>("POST", `v1/downloads/${enc(id)}/resume`, { body: { restart_from_zero: false } }),
  /** Puts a waiting download at the head of the line. */
  downloadFirst: (id: string) =>
    call<void>("POST", `v1/downloads/${enc(id)}/resume`, { body: { restart_from_zero: false, place: "first" } }),
  cancel: (id: string) => call<void>("POST", `v1/downloads/${enc(id)}/cancel`, { body: { delete_partial: true } }),
  remove: (id: string, deleteFile: boolean) =>
    call<void>("DELETE", `v1/downloads/${enc(id)}${deleteFile ? "?delete_file=true" : ""}`),
  pauseAll: () =>
    call<{ affected: number }>("POST", "v1/downloads/pause-all", { timeLimitMs: LONG_TIME_LIMIT_MS }),
  resumeAll: () =>
    call<{ affected: number }>("POST", "v1/downloads/resume-all", {
      body: { restart_from_zero: false },
      timeLimitMs: LONG_TIME_LIMIT_MS,
    }),
  /** `null` removes the speed limit; a field that is absent stays as it is. */
  updateSettings: (patch: Partial<Omit<SettingsView, "global_max_bps">> & { global_max_bps?: number | null }) =>
    call<SettingsView>("PUT", "v1/settings", { body: patch }),
};

/** `v1/events` beside this page (same origin: the session cookie authenticates the upgrade). */
export function eventsUrl(intervalMs = 250): string {
  const url = new URL(`v1/events?interval_ms=${intervalMs}&heartbeat=true`, document.baseURI);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}
