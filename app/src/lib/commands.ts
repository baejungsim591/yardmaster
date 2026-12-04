import type { DashboardTab } from "../types";

/** The popover's tabs (kept here so the command list and `App.tsx` agree on the names). */
export type PopoverTab = "now" | "limits" | "sessions" | "ports" | "tokens" | "disk";

/** What a palette command can do. Each member maps to an existing action; none stops a process. */
export interface CommandContext {
  /** Switch the popover to a tab. */
  goTab: (tab: PopoverTab) => void;
  /** Open (or focus) the main window on a tab. */
  openWindow: (tab: DashboardTab) => void;
  /** Read ports, sessions, and limits again. */
  refresh: () => void;
  /** Measure the dev disk again (Reclaim's `rescan`), then open Reclaim. */
  measureDisk: () => void;
  /** Show the Ports tab filtered to a port number (stopping stays with the row's own actions). */
  findPort: (port: number) => void;
  /** Open the popover's Settings. */
  openSettings: () => void;
}

export interface Command {
  id: string;
  title: string;
  /** Right-hand hint: where it goes. */
  hint: string;
  /** Extra words that find it. */
  keywords: string[];
  run: (ctx: CommandContext) => void;
}

/** Every static command. Data, not branches: add a line to add a command. */
export const COMMANDS: Command[] = [
  { id: "now", title: "Show Now", hint: "Popover", keywords: ["overview", "summary", "agents"], run: (c) => c.goTab("now") },
  { id: "ports", title: "Show open ports", hint: "Popover", keywords: ["listening", "port", "servers", "kill", "free"], run: (c) => c.goTab("ports") },
  { id: "sessions", title: "Show agents", hint: "Popover", keywords: ["sessions", "claude", "codex", "running", "waiting"], run: (c) => c.goTab("sessions") },
  { id: "limits", title: "Show limits", hint: "Popover", keywords: ["plan", "quota", "5-hour", "weekly", "left"], run: (c) => c.goTab("limits") },
  { id: "tokens", title: "Show tokens today", hint: "Popover", keywords: ["usage", "used"], run: (c) => c.goTab("tokens") },
  { id: "disk", title: "Show disk", hint: "Popover", keywords: ["space", "free", "storage", "cleanup"], run: (c) => c.goTab("disk") },
  { id: "measure", title: "Measure disk now", hint: "Reclaim", keywords: ["scan", "rescan", "size", "space", "reclaim"], run: (c) => c.measureDisk() },
  { id: "reclaim", title: "Open Reclaim", hint: "Window", keywords: ["clean", "cleanup", "caches", "trash", "disk", "free space"], run: (c) => c.openWindow("reclaim") },
  { id: "history", title: "Open History", hint: "Window", keywords: ["sessions", "transcripts", "search", "past"], run: (c) => c.openWindow("history") },
  { id: "usage", title: "Open Usage", hint: "Window", keywords: ["tokens", "limits", "models", "projects"], run: (c) => c.openWindow("usage") },
  { id: "config", title: "Open Config", hint: "Window", keywords: ["mcp", "skills", "rules", "hooks", "permissions"], run: (c) => c.openWindow("config") },
  { id: "hygiene", title: "Check secrets", hint: "Window", keywords: ["hygiene", "credentials", "keys", "audit", "risks"], run: (c) => c.openWindow("hygiene") },
  { id: "window", title: "Open window", hint: "Window", keywords: ["dashboard", "main"], run: (c) => c.openWindow("now") },
  { id: "refresh", title: "Refresh", hint: "⌘R", keywords: ["rescan", "reload", "update"], run: (c) => c.refresh() },
  { id: "settings", title: "Open Settings", hint: "⌘,", keywords: ["preferences", "options", "appearance", "shortcut"], run: (c) => c.openSettings() },
];

/** `port 3000`, `kill 3000`, `:3000`, or a bare 2 to 5 digit number. */
const PORT_QUERY = /^(?:(?:kill|stop|port|free|who|whois|find|open)\s+|:)?(\d{2,5})$/i;

/**
 * Case-insensitive score of a command for a query: a title that starts with a word
 * ranks first, then a title word that starts with it, then any substring of the title,
 * then a keyword. Every query word must match somewhere; 0 means no match.
 */
export function score(command: Command, query: string): number {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return 1;
  const title = command.title.toLowerCase();
  const titleWords = title.split(/\s+/);
  const keys = command.keywords.map((k) => k.toLowerCase());
  let total = 0;
  for (const w of words) {
    let s: number;
    if (title.startsWith(w)) s = 100;
    else if (titleWords.some((t) => t.startsWith(w))) s = 60;
    else if (title.includes(w)) s = 40;
    else if (keys.some((k) => k.split(/\s+/).some((t) => t.startsWith(w)))) s = 25;
    else if (keys.some((k) => k.includes(w))) s = 10;
    else return 0;
    total += s;
  }
  return total;
}

const RECENT_KEY = "yardmaster.palette.recent";

/** Ids of the last commands run, newest first. */
export function recentCommands(): string[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(raw) ? raw.filter((x): x is string => typeof x === "string").slice(0, 5) : [];
  } catch {
    return [];
  }
}

/** Remember a command as the most recent. */
export function rememberCommand(id: string): void {
  try {
    const next = [id, ...recentCommands().filter((x) => x !== id)].slice(0, 5);
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    // Storage unavailable: recents are a convenience.
  }
}

/**
 * The commands to list for a query. Empty input: the recent ones, then the rest in the
 * order above. A port number (`kill 3000`, `port 3000`, `3000`) adds "Find who owns port
 * N" first; it only filters the Ports tab, so stopping stays with the row's own actions.
 */
export function commandsFor(query: string, recent: string[]): Command[] {
  const q = query.trim();
  const out: Command[] = [];
  const port = PORT_QUERY.exec(q)?.[1];
  if (port && Number(port) >= 1 && Number(port) <= 65535) {
    const n = Number(port);
    out.push({
      id: `find-port-${n}`,
      title: `Find who owns port ${n}`,
      hint: "Ports",
      keywords: [],
      run: (c) => c.findPort(n),
    });
  }
  if (!q) {
    const byId = new Map(COMMANDS.map((c) => [c.id, c]));
    const first = recent.flatMap((id) => byId.get(id) ?? []);
    return [...out, ...first, ...COMMANDS.filter((c) => !first.includes(c))];
  }
  const ranked = COMMANDS.map((c, i) => ({ c, s: score(c, q), i }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s || a.i - b.i)
    .map((x) => x.c);
  return [...out, ...ranked];
}
