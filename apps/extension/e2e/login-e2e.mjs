// A video that the site shows only to members, in a real Chromium: the button asks for the login, the
// person agrees in a window of the browser, and Downdeck gets the cookies of this page and no others.
//
// The application is scripted, as in `m72-e2e.mjs`. What it does with the cookies is tested in
// `crates/dm-native-host/src/session.rs` and `crates/dm-daemon/tests/m73/media.rs`.
//
// Run from apps/extension, after `npm run build:chrome:dev`:
//   node e2e/login-e2e.mjs

import assert from "node:assert/strict";
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "@playwright/test";
import { closeWelcomePage } from "./welcome.mjs";

const BUILD = resolve(".output/chrome-mv3-dev");
assert.ok(existsSync(join(BUILD, "popup.html")), "Run `npm run build:chrome:dev` first");

const work = mkdtempSync(join(tmpdir(), "downdeck-login-e2e-"));
const extension = join(work, "extension");
cpSync(BUILD, extension, { recursive: true });
// No script can click on the question of the browser for an optional permission. So this copy has the
// permission from the start, and it cannot reach an installed Downdeck.
const manifestFile = join(extension, "manifest.json");
const manifest = JSON.parse(readFileSync(manifestFile, "utf8"));
assert.deepEqual(manifest.optional_permissions, ["cookies"], "the login needs a question of the browser");
manifest.permissions = [...manifest.permissions.filter((name) => name !== "nativeMessaging"), "cookies"];
delete manifest.optional_permissions;
writeFileSync(manifestFile, JSON.stringify(manifest));

const site = http.createServer((req, res) => {
  res.writeHead(200, {
    "Content-Type": "text/html",
    "Set-Cookie": ["sid=member; Path=/; HttpOnly", "seen=1; Path=/watch", "elsewhere=1; Path=/account"],
  });
  // As at the large video sites, the page feeds the video itself.
  res.end(`<title>Members only</title><body style="margin:0">
    <video id="v" style="width:900px;height:500px;background:#222"></video>
    <script>v.src = URL.createObjectURL(new MediaSource())</script>`);
});
await new Promise((r) => site.listen(0, "127.0.0.1", r));
const page = `http://127.0.0.1:${site.address().port}/watch`;

let context;
try {
  context = await chromium.launchPersistentContext(join(work, "profile"), {
    headless: false,
    viewport: { width: 1000, height: 700 },
    ...(process.env.DOWNDECK_E2E_BROWSER ? { executablePath: process.env.DOWNDECK_E2E_BROWSER } : {}),
    args: [
      `--disable-extensions-except=${extension}`,
      `--load-extension=${extension}`,
      "--headless=new",
      "--no-first-run",
      "--no-default-browser-check",
      "--no-sandbox",
      "--disable-dev-shm-usage",
    ],
  });
  let [sw] = context.serviceWorkers();
  if (!sw) sw = await context.waitForEvent("serviceworker", { timeout: 10_000 });
  await closeWelcomePage(context);

  await sw.evaluate(() => {
    globalThis.frames = [];
    globalThis.chrome.runtime.connectNative = () => {
      let listener = () => {};
      return {
        postMessage(msg) {
          globalThis.frames.push(msg);
          const member = msg.cookies?.some((c) => c.name === "sid" && c.value === "member");
          const answers = {
            hello: { host_version: "0.4.0", daemon: { state: "online", version: "0.4.0" } },
            status: { active_downloads: 0, queued: 0, global_bps: 0, awaiting_refresh: 0 },
            inspect_media: { title: "The film", duration_ms: 61000, options: [{ label: "1080p", format_selector: "137+140", ext: "mp4" }] },
            enqueue_media: { id: "0190a3f2-7b1c-7d2e-9a4b-000000000001", state: "Queued" },
          };
          const refused = msg.op.endsWith("_media") && !member;
          const error = { code: "daemon_error", message: "The application refused this.", http: 403, daemon_code: "Unauthorized" };
          const answer = refused ? { ok: false, error } : { ok: true, ...answers[msg.op] };
          setTimeout(() => listener({ v: 1, rid: msg.rid, ...answer }), 5);
        },
        disconnect() {},
        onMessage: { addListener: (fn) => (listener = fn) },
        onDisconnect: { addListener() {} },
      };
    };
  });
  const media = async () => {
    const frames = await sw.evaluate(() => globalThis.frames.filter((f) => f.op.endsWith("_media")));
    return frames.map(({ rid, ...frame }) => {
      assert.equal(typeof rid, "number");
      return frame;
    });
  };

  const tab = await context.newPage();
  await tab.goto(page);
  // The button is in a closed part of the page, which only the browser itself can look into.
  const cdp = await context.newCDPSession(tab);
  const until = async (what, look) => {
    const end = Date.now() + 10_000;
    while (Date.now() < end) {
      const found = await look();
      if (found) return found;
      await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error(`${what} did not come`);
  };
  const nodes = async (name) => {
    const { nodes } = await cdp.send("Accessibility.getFullAXTree");
    return nodes.filter((node) => !node.ignored && name.test(node.name?.value ?? ""));
  };
  const read = (name) => until(`the text ${name}`, async () => (await nodes(name))[0]);
  const click = async (name) => {
    const node = await until(`the button ${name}`, async () => (await nodes(name)).find((n) => n.role?.value === "button"));
    const { model } = await cdp.send("DOM.getBoxModel", { backendNodeId: node.backendDOMNodeId });
    const [x, y, , , right, bottom] = model.border;
    await tab.mouse.move((x + right) / 2, (y + bottom) / 2);
    await tab.mouse.click((x + right) / 2, (y + bottom) / 2);
  };
  // The button comes when the pointer moves over the video, once the script of the extension is there.
  let step = 0;
  const openButton = async () => {
    await until("the button on the video", async () => {
      await tab.mouse.move(400 + (step++ % 9) * 5, 250);
      return (await nodes(/^Download/)).length > 0;
    });
    await click(/^Download/);
  };

  // 1. The site wants a login. Nothing of it has left the browser.
  await openButton();
  await read(/only when you are signed in/);
  assert.deepEqual(await media(), [{ v: 1, op: "inspect_media", url: page }]);

  // 2. The question comes in a window of the browser, and names the site.
  const opened = context.waitForEvent("page", { timeout: 8_000 });
  await click(/^Use my login$/);
  const question = await opened;
  await question.waitForURL(/^chrome-extension:\/\/[a-p]{32}\/popup\.html#login=\d+$/);
  await question.getByText("asks for your login").waitFor({ timeout: 5_000 });
  assert.equal((await media()).length, 1, "nothing is sent before the answer");
  const closed = question.waitForEvent("close", { timeout: 8_000 });
  await question.getByRole("button", { name: "Trust 127.0.0.1" }).click();
  await closed;

  // 3. The same button now has the list, and the download takes the login along.
  await tab.bringToFront();
  await openButton();
  await click(/1080p/);
  await read(/^Sent to Downdeck$/);
  const cookie = (name, path) => ({ domain: "127.0.0.1", host_only: true, path, secure: false, name, value: name === "sid" ? "member" : "1" });
  const byName = (list) => [...list].sort((a, b) => a.name.localeCompare(b.name));
  const [, inspect, enqueue] = await media();
  for (const frame of [inspect, enqueue]) {
    assert.deepEqual(byName(frame.cookies), [cookie("seen", "/watch"), cookie("sid", "/")], "the cookies of this page only");
  }
  assert.equal(inspect.op, "inspect_media");
  assert.deepEqual(
    { ...enqueue, cookies: 0 },
    { v: 1, op: "enqueue_media", url: page, source_title: "The film", format_selector: "137+140", cookies: 0 },
  );

  // 4. Nothing of the login stays in the extension.
  const stored = await sw.evaluate(async () =>
    JSON.stringify([await globalThis.chrome.storage.local.get(), await globalThis.chrome.storage.session.get()]),
  );
  assert.ok(stored.includes("127.0.0.1") && !stored.includes("member"), "the site is stored, the login is not");

  console.log(JSON.stringify({ ok: true, frames: (await media()).map((f) => f.op) }));
} finally {
  if (context) await context.close().catch(() => {});
  site.close();
  rmSync(work, { recursive: true, force: true });
}
