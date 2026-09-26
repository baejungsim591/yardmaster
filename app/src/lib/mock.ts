// Fixture backend for `pnpm dev` in a plain browser (no Tauri). Lets the UI be styled
// and tested without launching the tray app. Never bundled into production builds:
// `ipc.ts` only imports it when `import.meta.env.DEV` and Tauri internals are absent.

import type {
  AppSettings,
  Config,
  ConfigPayload,
  Diff,
  KillReport,
  PortRow,
  RowKey,
  SnapshotPayload,
} from "../types";

function row(partial: {
  port: number;
  pid: number;
  name: string;
  title: string;
  project?: string;
  framework?: string;
  branch?: string;
  agent?: string;
  agentAlive?: boolean | null;
  orphan?: string;
  scope?: "loopback" | "network";
  category?: PortRow["entry"]["classification"]["category"];
  hidden?: boolean;
  protectedRow?: boolean;
  cwd?: string;
  cmd?: string[];
  mem?: number;
}): PortRow {
  const category = partial.category ?? "dev";
  return {
    key: { pid: partial.pid, port: partial.port, protocol: "tcp" },
    display: {
      title: partial.title,
      label: null,
      pinned: false,
      user_hidden: false,
      project: partial.project ?? null,
      framework: partial.framework ?? null,
      branch: partial.branch ?? null,
      worktree: null,
      agent: partial.agent ?? null,
      agent_alive: partial.agentAlive ?? null,
      orphan: partial.orphan ?? null,
      url: category === "dev" || category === "other" ? `http://localhost:${partial.port}` : null,
      lan_url:
        partial.scope === "network" && (category === "dev" || category === "other")
          ? `http://192.168.1.24:${partial.port}`
          : null,
      safety:
        category === "database"
          ? "Database server. Protected: stopping it can lose unsaved data; use its own tooling."
          : partial.orphan
            ? "Nobody is driving it: started by a Claude Code session that has ended 22 hours ago. Safe to stop."
            : "Dev server started by you 1 hour ago. Stopping sends SIGTERM first.",
      memory: `${Math.round((partial.mem ?? 40 << 20) / (1 << 20))} MB`,
    },
    entry: {
      port: partial.port,
      protocol: "tcp",
      bind_addrs: [partial.scope === "network" ? "::" : "127.0.0.1"],
      scope: partial.scope ?? "loopback",
      pid: partial.pid,
      parent_pid: 1,
      process_name: partial.name,
      exe: `/opt/homebrew/bin/${partial.name}`,
      cmdline: partial.cmd ?? [partial.name],
      cwd: partial.cwd ?? null,
      cwd_exists: partial.orphan !== "cwd deleted",
      started_at: Math.floor(Date.now() / 1000) - 3600,
      cpu_percent: 0.4,
      memory_bytes: partial.mem ?? 40 << 20,
      user: "501",
      same_user: true,
      project: null,
      agent: partial.agent
        ? {
            agent: "claude-code",
            confidence: "agent",
            evidence: "environment",
            session_id: "062ad61d",
            session_pid: 14961,
            session_alive: partial.agentAlive ?? null,
            entrypoint: "cli",
          }
        : null,
      orphan: partial.orphan === "cwd deleted" ? "cwd_deleted" : partial.orphan ? "agent_session_ended" : null,
      classification: {
        category,
        hidden_by_default: partial.hidden ?? false,
        helper_port: false,
        protected_by_default: partial.protectedRow ?? false,
      },
    },
  };
}

const fixture: PortRow[] = [
  row({
    port: 3000,
    pid: 33746,
    name: "node",
    title: "istanbul-travel-blog",
    project: "istanbul-travel-blog",
    framework: "Next.js 14",
    branch: "main",
    agent: "Claude Code",
    agentAlive: false,
    orphan: "agent session ended",
    scope: "network",
    cwd: "/Users/me/repos/istanbul-blog",
    cmd: ["next-server (v14.2.3)"],
    mem: 92_667_904,
  }),
  row({
    port: 5173,
    pid: 41002,
    name: "node",
    title: "kolay-randevu-monorepo-app/web",
    project: "kolay-randevu-monorepo-app/web",
    framework: "Vite 6",
    branch: "feat/booking-flow",
    agent: "Cursor",
    agentAlive: true,
    cwd: "/Users/me/repos/kolay/apps/web",
    cmd: ["node", "node_modules/vite/bin/vite.js"],
    mem: 61 << 20,
  }),
  row({
    port: 5432,
    pid: 812,
    name: "postgres",
    title: "postgres",
    category: "database",
    protectedRow: true,
    mem: 24 << 20,
  }),
  row({
    port: 8000,
    pid: 51230,
    name: "python3.12",
    title: "api",
    project: "api",
    framework: "FastAPI",
    branch: "main",
    cwd: "/Users/me/repos/api",
    cmd: ["uvicorn", "app.main:app", "--reload"],
    mem: 130 << 20,
  }),
  row({
    port: 1420,
    pid: 35900,
    name: "node",
    title: "portkit-app",
    project: "portkit-app",
    framework: "Vite 8",
    branch: "main",
    cwd: "/Users/me/repos/portkit/app",
    mem: 70 << 20,
  }),
  row({ port: 5000, pid: 640, name: "ControlCenter", title: "ControlCenter", category: "system", hidden: true, protectedRow: true, mem: 30 << 20 }),
  row({ port: 7000, pid: 640, name: "ControlCenter", title: "ControlCenter", category: "system", hidden: true, protectedRow: true, mem: 30 << 20 }),
];

let rows = [...fixture];
let onChanged: ((d: Diff) => void) | undefined;
let onConfig: ((c: ConfigPayload) => void) | undefined;
let onSnapshot: ((s: SnapshotPayload) => void) | undefined;

const config: Config = {
  protected: [],
  labels: {},
  pins: [],
  hidden: [],
  app: {
    shortcut: "Alt+Shift+P",
    notify_new_ports: true,
    notify_orphans: true,
    show_hidden: false,
    theme: "system",
    accent: "amber",
    panel_opacity: 95,
    text_size: "medium",
    text_weight: "regular",
    window_width: 400,
    window_height: 520,
    tray_icon: "ring",
    tray_count: "all",
    tray_pulse: true,
    tray_attention: true,
    assistant: "claude",
    search_engine: "duckduckgo",
  },
};
let autostart = false;

function keyOf(key: RowKey): string {
  return `${key.protocol}:${key.port}`;
}

/** Re-derive display fields from the config the way the Rust `view::row` does. */
function applyConfig(): void {
  rows = rows.map((r) => {
    const k = keyOf(r.key);
    const label = config.labels[k] ?? null;
    return {
      ...r,
      display: {
        ...r.display,
        label,
        title: label ?? r.display.project ?? r.entry.process_name,
        pinned: config.pins.includes(k),
        user_hidden: config.hidden.includes(k),
      },
    };
  });
  onConfig?.({ config: structuredClone(config), path: "/Users/me/Library/Application Support/portkit/config.json", error: null });
  onSnapshot?.({ taken_at_ms: Date.now(), rows });
}

function toggleIn(list: string[], k: string): boolean {
  const i = list.indexOf(k);
  if (i >= 0) {
    list.splice(i, 1);
    return false;
  }
  list.push(k);
  return true;
}

export const mockBackend = {
  getSnapshot(): Promise<SnapshotPayload> {
    return Promise.resolve({ taken_at_ms: Date.now(), rows });
  },
  rescan(): Promise<void> {
    return Promise.resolve();
  },
  hideWindow(): Promise<void> {
    console.info("[mock] hide window");
    return Promise.resolve();
  },
  quitApp(): Promise<void> {
    console.info("[mock] quit");
    return Promise.resolve();
  },
  setPinned(): Promise<void> {
    return Promise.resolve();
  },
  revealCwd(key: RowKey): Promise<void> {
    console.info("[mock] reveal", key);
    return Promise.resolve();
  },
  stopPort(key: RowKey, force: boolean): Promise<KillReport> {
    const target = rows.find((r) => r.key.pid === key.pid && r.key.port === key.port);
    if (!target) return Promise.reject(new Error("that process is no longer listed"));
    // Port 8000 pretends to ignore SIGTERM so the force path can be exercised.
    const stubborn = key.port === 8000 && !force;
    const report: KillReport = {
      port: key.port,
      protocol: key.protocol,
      pid: key.pid,
      process_name: target.entry.process_name,
      outcome: stubborn ? { state: "still_running" } : { state: force ? "forced" : "terminated" },
      children: [],
      port_free: !stubborn,
      supervisor_hint: null,
      elapsed_ms: stubborn ? 3004 : 27,
    };
    if (!stubborn) {
      rows = rows.filter((r) => r !== target);
      setTimeout(() => onChanged?.({ added: [], removed: [key], updated: [] }), 300);
    }
    return new Promise((resolve) => setTimeout(() => resolve(report), 400));
  },
  openInBrowser(url: string): Promise<void> {
    window.open(url, "_blank");
    return Promise.resolve();
  },
  copyText(text: string): Promise<void> {
    return navigator.clipboard.writeText(text);
  },
  getConfig(): Promise<ConfigPayload> {
    return Promise.resolve({ config: structuredClone(config), path: "/Users/me/Library/Application Support/portkit/config.json", error: null });
  },
  setLabel(key: RowKey, label: string | null): Promise<void> {
    if (label) config.labels[keyOf(key)] = label;
    else delete config.labels[keyOf(key)];
    applyConfig();
    return Promise.resolve();
  },
  togglePin(key: RowKey): Promise<boolean> {
    const on = toggleIn(config.pins, keyOf(key));
    applyConfig();
    return Promise.resolve(on);
  },
  toggleHidden(key: RowKey): Promise<boolean> {
    const on = toggleIn(config.hidden, keyOf(key));
    applyConfig();
    return Promise.resolve(on);
  },
  updateSettings(settings: AppSettings): Promise<void> {
    if (settings.shortcut && !/\+/.test(settings.shortcut)) {
      return Promise.reject(new Error(`'${settings.shortcut}' needs a modifier such as Alt, Shift, or CmdOrCtrl`));
    }
    config.app = settings;
    applyConfig();
    return Promise.resolve();
  },
  autostartEnabled(): Promise<boolean> {
    return Promise.resolve(autostart);
  },
  setAutostart(enabled: boolean): Promise<void> {
    autostart = enabled;
    return Promise.resolve();
  },
  listOpeners() {
    // A browser cannot read app bundles; a tiny inline PNG stands in for one real icon.
    const png =
      "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAOklEQVQ4T2NkwAT/GdDA//8MjOhijJgKRg0YNWBoGYAemOgBSQMDQ0MDA3pgYgkFUgwYNWDUgKFmAADdXhEgC9wJswAAAABJRU5ErkJggg==";
    return Promise.resolve([
      { id: "cursor", name: "Cursor", kind: "editor" as const, icon: png },
      { id: "vscode", name: "VS Code", kind: "editor" as const, icon: null },
      { id: "ghostty", name: "Ghostty", kind: "terminal" as const, icon: null },
    ]);
  },
  openIn(key: RowKey, opener: string): Promise<void> {
    console.info("[mock] open", opener, key);
    return Promise.resolve();
  },
  explainPrompt(key: RowKey): Promise<string> {
    const t = rows.find((r) => r.key.pid === key.pid && r.key.port === key.port);
    if (!t) return Promise.reject(new Error("that process is no longer listed"));
    return Promise.resolve(
      [
        "I'm looking at a process listening on my machine. In a few sentences: what is it, is it normal to have it running on a developer machine, and how do I stop it cleanly if I don't need it?",
        "",
        `Port: ${t.key.port} (${t.key.protocol}), bound to ${t.entry.bind_addrs.join(", ")}`,
        `Process: ${t.entry.process_name} (pid ${t.key.pid})`,
        `Command: ${t.entry.cmdline.join(" ")}`,
        t.entry.cwd ? `Folder: ${t.entry.cwd}` : "",
        `Memory: ${t.display.memory}`,
        "",
        `The tool that listed it says: "${t.display.safety}"`,
      ]
        .filter((l, i, all) => l !== "" || all[i - 1] !== "")
        .join("\n"),
    );
  },
  explainOpen(key: RowKey, target: "assistant" | "search"): Promise<void> {
    console.info("[mock] explain", target, key, config.app.assistant, config.app.search_engine);
    return Promise.resolve();
  },
  stopAllDev(force: boolean): Promise<KillReport[]> {
    const targets = rows.filter((r) => r.entry.classification.category === "dev" && !r.display.user_hidden);
    const reports = targets.map((t) => ({
      port: t.key.port,
      protocol: t.key.protocol,
      pid: t.key.pid,
      process_name: t.entry.process_name,
      outcome: force ? { state: "forced" as const } : { state: "terminated" as const },
      children: [],
      port_free: true,
      supervisor_hint: null,
      elapsed_ms: 31,
    }));
    rows = rows.filter((r) => !targets.includes(r));
    setTimeout(() => onChanged?.({ added: [], removed: targets.map((t) => t.key), updated: [] }), 300);
    return new Promise((resolve) => setTimeout(() => resolve(reports), 500));
  },
  subscribe(handlers: {
    onChanged: (d: Diff) => void;
    onConfig: (c: ConfigPayload) => void;
    onSnapshot: (s: SnapshotPayload) => void;
    onAnchor: (a: { arrow_x: number | null }) => void;
    onNavigate: (n: { view: "list" | "settings" }) => void;
  }): Promise<() => void> {
    onChanged = handlers.onChanged;
    onConfig = handlers.onConfig;
    onSnapshot = handlers.onSnapshot;
    setTimeout(() => handlers.onAnchor({ arrow_x: 312 }), 50);
    return Promise.resolve(() => {
      onChanged = undefined;
      onConfig = undefined;
      onSnapshot = undefined;
    });
  },
};
