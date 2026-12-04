// Captures the real app UI (app `pnpm dev` with fixture data on :1420) into
// public/shots/*.png with headless Chrome over the DevTools protocol. Run `pnpm
// --dir ../app dev` first, then `pnpm shots`. Node 22+ (built-in WebSocket).
import { spawn } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import { setTimeout as sleep } from "node:timers/promises";

const CHROME =
  process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const APP = process.env.APP_URL ?? "http://localhost:1420";
const OUT = new URL("../public/shots/", import.meta.url);
const PORT = 9333;

const SHOTS = [
  { name: "popover", url: "/", width: 400, height: 600 },
  { name: "now", url: "/?window=dashboard&tab=now", width: 1120, height: 720 },
  { name: "reclaim", url: "/?window=dashboard&tab=reclaim", width: 1120, height: 720 },
  { name: "history", url: "/?window=dashboard&tab=history", width: 1120, height: 720 },
  { name: "usage", url: "/?window=dashboard&tab=usage", width: 1120, height: 720 },
  // `clicks`: button labels clicked in order after the page settles (a subtab, a scan).
  { name: "hygiene", url: "/?window=dashboard&tab=hygiene", width: 1120, height: 720, clicks: ["Risks"] },
  { name: "config", url: "/?window=dashboard&tab=config", width: 1120, height: 720, clicks: ["Skills"] },
];

/** Clicks the first button whose visible label starts with `label`. */
async function click(cdp, label) {
  const { result } = await cdp.send("Runtime.evaluate", {
    expression: `(() => {
      const b = [...document.querySelectorAll("button, [role=tab]")]
        .find((el) => el.textContent.trim().startsWith(${JSON.stringify(label)}));
      if (!b) return false;
      b.click();
      return true;
    })()`,
    returnByValue: true,
  });
  if (!result.value) throw new Error(`no button labelled "${label}"`);
  await sleep(1200);
}

const chrome = spawn(
  CHROME,
  [
    "--headless=new",
    "--disable-gpu",
    "--hide-scrollbars",
    `--remote-debugging-port=${PORT}`,
    `--user-data-dir=/tmp/yardmaster-shots-${process.pid}`,
    "about:blank",
  ],
  { stdio: "ignore" },
);

async function waitForChrome() {
  for (let i = 0; i < 50; i++) {
    try {
      const res = await fetch(`http://127.0.0.1:${PORT}/json/version`);
      if (res.ok) return res.json();
    } catch {
      /* not up yet */
    }
    await sleep(100);
  }
  throw new Error("Chrome did not expose the DevTools port");
}

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.id = 0;
    this.pending = new Map();
    ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        msg.error ? reject(new Error(msg.error.message)) : resolve(msg.result);
      }
    });
  }
  static async connect(url) {
    const ws = new WebSocket(url);
    await new Promise((resolve, reject) => {
      ws.addEventListener("open", resolve, { once: true });
      ws.addEventListener("error", reject, { once: true });
    });
    return new Cdp(ws);
  }
  send(method, params = {}) {
    const id = ++this.id;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
}

async function capture(shot, scheme) {
  const target = await fetch(`http://127.0.0.1:${PORT}/json/new?about:blank`, {
    method: "PUT",
  }).then((r) => r.json());
  const cdp = await Cdp.connect(target.webSocketDebuggerUrl);
  await cdp.send("Page.enable");
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: shot.width,
    height: shot.height,
    deviceScaleFactor: 2,
    mobile: false,
  });
  await cdp.send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: scheme }],
  });
  await cdp.send("Page.navigate", { url: APP + shot.url });
  await sleep(2500); // first scan + skeleton settle in the mock backend
  for (const label of shot.clicks ?? []) await click(cdp, label);
  const { data } = await cdp.send("Page.captureScreenshot", { format: "png" });
  const file = new URL(`${shot.name}-${scheme}.png`, OUT);
  await writeFile(file, Buffer.from(data, "base64"));
  cdp.ws.close();
  await fetch(`http://127.0.0.1:${PORT}/json/close/${target.id}`);
  console.log(`wrote ${file.pathname}`);
}

try {
  await mkdir(OUT, { recursive: true });
  await waitForChrome();
  for (const shot of SHOTS) {
    for (const scheme of ["dark", "light"]) await capture(shot, scheme);
  }
} finally {
  chrome.kill();
}
