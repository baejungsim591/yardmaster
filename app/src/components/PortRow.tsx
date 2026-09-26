import { useEffect, useRef, useState } from "react";
import { canStop, rowActions } from "../lib/actions";
import { setLabel, stopPort, togglePin } from "../lib/ipc";
import type { AppSettings, KillReport, Opener, PortRow, RefuseReason } from "../types";
import type { MenuEntry } from "./ContextMenu";
import { Icon, RuntimeTile } from "./icons";
import { Badge, Button, Hairline, SectionLabel } from "./ui";

interface Props {
  row: PortRow;
  /** Section header rendered above this row, if it starts a group. */
  header: string | null;
  selected: boolean;
  expanded: boolean;
  openers: Opener[];
  settings: AppSettings;
  onSelect: () => void;
  onToggle: () => void;
  onContextMenu: (x: number, y: number) => void;
  onFlash: (text: string) => void;
}

const categoryDot: Record<PortRow["entry"]["classification"]["category"], string> = {
  dev: "bg-live",
  database: "bg-db",
  docker: "bg-docker",
  editor: "bg-ink-3",
  system: "bg-ink-3/60",
  other: "bg-accent",
};

/** `2h 14m` style age from a Unix-seconds start time. */
export function formatUptime(startedAt: number | null, nowMs: number): string | null {
  if (!startedAt) return null;
  const s = Math.max(0, Math.floor(nowMs / 1000) - startedAt);
  if (s < 60) return "just now";
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return m % 60 ? `${h}h ${m % 60}m` : `${h}h`;
  const d = Math.floor(h / 24);
  return h % 24 ? `${d}d ${h % 24}h` : `${d}d`;
}

/** Badge text: `Claude Code` → `Claude`, `Gemini CLI` → `Gemini`; the meta line keeps the full name. */
export function shortAgent(label: string): string {
  return label.replace(/\s+(Code|CLI)$/i, "");
}

export function PortRowItem({
  row,
  header,
  selected,
  expanded,
  openers,
  settings,
  onSelect,
  onToggle,
  onContextMenu,
  onFlash,
}: Props) {
  const { display: d, entry: e, key } = row;
  const ghost = d.orphan !== null || d.user_hidden;
  const parts = [
    e.process_name !== d.title ? e.process_name : null,
    d.framework,
    d.branch ? `⎇ ${d.branch}` : null,
    d.worktree ? `wt ${d.worktree}` : null,
    formatUptime(e.started_at, Date.now()),
  ].filter(Boolean);
  const meta = (parts.length > 0 ? parts : [`pid ${key.pid}`]).join("  ·  ");

  return (
    <li data-row={`${key.pid}:${key.port}:${key.protocol}`} className="group/row">
      {header && <SectionLabel>{header}</SectionLabel>}
      <div
        className={`relative rounded-row transition-colors duration-150 ${
          expanded ? "bg-wash-2" : selected ? "bg-accent/8" : "hover:bg-wash"
        }`}
        onContextMenu={(ev) => {
          ev.preventDefault();
          onSelect();
          onContextMenu(ev.clientX, ev.clientY);
        }}
      >
        {(selected || expanded) && (
          <span className="absolute top-2 bottom-2 left-0 w-0.5 rounded-full bg-accent" aria-hidden />
        )}
        <button
          type="button"
          onClick={onToggle}
          onMouseEnter={onSelect}
          aria-expanded={expanded}
          className="flex w-full items-center gap-2.5 px-2.5 py-[7px] text-left"
        >
          <RuntimeTile process={e.process_name} framework={d.framework} muted={ghost} />
          <span
            className={`tnum w-[50px] shrink-0 font-mono text-port font-port tracking-[-0.02em] ${
              ghost ? "text-ink-3" : "text-ink"
            }`}
          >
            {key.port}
          </span>
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-1.5">
              <span
                className={`h-1.5 w-1.5 shrink-0 rounded-full ${categoryDot[e.classification.category]} ${
                  ghost ? "opacity-40" : ""
                }`}
                aria-hidden
              />
              <span
                className={`min-w-[38%] truncate text-title font-title tracking-[-0.01em] ${
                  ghost ? "text-ink-2" : "text-ink"
                }`}
                title={d.title}
              >
                {d.title}
              </span>
              {d.agent && (
                <Badge
                  tone={d.agent_alive === false ? "ghost" : "neutral"}
                  title={d.agent_alive === false ? `${d.agent} session has ended` : `Started by ${d.agent}`}
                >
                  {shortAgent(d.agent)}
                </Badge>
              )}
              {e.scope === "network" && (
                <Badge tone="accent" title="Bound to all interfaces; reachable from your network">
                  LAN
                </Badge>
              )}
            </span>
            <span className="mt-0.5 block truncate text-meta text-ink-3">
              {d.orphan ? (
                <span className="inline-flex items-center gap-1 text-ink-2">
                  <Icon.Moon />
                  {d.orphan}
                  {parts.length > 0 ? `  ·  ${meta}` : ""}
                </span>
              ) : (
                meta
              )}
            </span>
          </span>
          <span className="tnum shrink-0 font-mono text-fine text-ink-3">{d.memory}</span>
          <span
            role="button"
            tabIndex={-1}
            title={d.pinned ? "Unpin" : "Pin to top"}
            aria-label={d.pinned ? "Unpin" : "Pin to top"}
            onClick={(ev) => {
              ev.stopPropagation();
              void togglePin(key);
            }}
            className={`grid h-6 w-5 shrink-0 place-items-center transition-opacity duration-150 ${
              d.pinned ? "text-accent" : "text-ink-3 opacity-0 group-hover/row:opacity-100 hover:text-accent"
            }`}
          >
            <Icon.Star filled={d.pinned} />
          </span>
        </button>
        {expanded && <Detail row={row} openers={openers} settings={settings} onFlash={onFlash} />}
      </div>
    </li>
  );
}

type StopState =
  | { phase: "idle" }
  | { phase: "confirm" }
  | { phase: "working"; force: boolean }
  | { phase: "done"; report: KillReport }
  | { phase: "failed"; message: string };

function Detail({
  row,
  openers,
  settings,
  onFlash,
}: {
  row: PortRow;
  openers: Opener[];
  settings: AppSettings;
  onFlash: (t: string) => void;
}) {
  const { display: d, entry: e, key } = row;
  const [stop, setStop] = useState<StopState>({ phase: "idle" });
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(d.label ?? "");
  const labelInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (editing) labelInput.current?.select();
  }, [editing]);

  const commitLabel = () => {
    setEditing(false);
    const next = draft.trim();
    if (next === (d.label ?? "")) return;
    void setLabel(key, next === "" ? null : next);
  };

  const runStop = async (force: boolean) => {
    setStop({ phase: "working", force });
    try {
      const report = await stopPort(key, force);
      setStop({ phase: "done", report });
    } catch (err) {
      setStop({ phase: "failed", message: String(err) });
    }
  };

  const menu = rowActions(row, openers, settings, onFlash).filter((a): a is MenuEntry => a !== "separator");
  const by = (id: string) => menu.find((a) => a.id === id);
  const primary = [by("open"), by("copy-url"), by("copy-lan"), by("copy-port")].filter(
    (a): a is MenuEntry => a !== undefined,
  );
  const folder = [by("reveal"), ...openers.map((o) => by(`open-${o.id}`))].filter(
    (a): a is MenuEntry => a !== undefined,
  );
  const explain = [by("explain-copy"), by("explain-ask"), by("explain-search")].filter(
    (a): a is MenuEntry => a !== undefined,
  );
  const short: Record<string, string> = {
    open: "Open",
    "copy-url": "URL",
    "copy-lan": "LAN URL",
    "copy-port": "Port",
    reveal: cfg_reveal_label(),
    "explain-copy": "Copy prompt",
    "explain-search": "Search",
  };
  const cmd = e.cmdline.join(" ");

  return (
    <div className="rise px-2.5 pt-1 pb-2.5">
      <Hairline />
      <dl className="grid grid-cols-[64px_1fr] gap-x-3 gap-y-[5px] py-2 text-meta">
        <Dt>label</Dt>
        <dd>
          {editing ? (
            <input
              ref={labelInput}
              type="text"
              value={draft}
              onChange={(ev) => setDraft(ev.target.value)}
              onBlur={commitLabel}
              onKeyDown={(ev) => {
                ev.stopPropagation();
                if (ev.key === "Enter") commitLabel();
                if (ev.key === "Escape") {
                  setDraft(d.label ?? "");
                  setEditing(false);
                }
              }}
              placeholder={d.project ?? e.process_name}
              spellCheck={false}
              className="h-6 w-full rounded-badge bg-field px-1.5 text-meta text-ink outline-none focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
            />
          ) : (
            <button
              type="button"
              onClick={() => {
                setDraft(d.label ?? "");
                setEditing(true);
              }}
              className="-mx-1 inline-flex items-center gap-1 rounded-badge px-1 text-left text-ink hover:bg-wash"
              title="Rename"
            >
              {d.label ?? <span className="text-ink-3">add a label</span>}
              <span className="text-ink-3">
                <Icon.Tag />
              </span>
            </button>
          )}
        </dd>

        <Dt>process</Dt>
        <Dd mono>
          {e.process_name} · pid {key.pid}
          {e.parent_pid !== null ? ` · ppid ${e.parent_pid}` : ""}
          {e.cpu_percent > 0.5 ? ` · ${e.cpu_percent.toFixed(0)}% cpu` : ""}
        </Dd>
        {cmd && (
          <>
            <Dt>command</Dt>
            <Dd mono title={cmd}>
              {cmd}
            </Dd>
          </>
        )}
        {e.cwd && (
          <>
            <Dt>folder</Dt>
            <Dd mono title={e.cwd} strike={!e.cwd_exists}>
              {e.cwd}
            </Dd>
          </>
        )}
        <Dt>bound to</Dt>
        <Dd mono>
          {e.bind_addrs.join(", ")} · {key.protocol}
          {d.lan_url ? ` · ${d.lan_url.replace(/^https?:\/\//, "")}` : ""}
        </Dd>
        {e.agent && (
          <>
            <Dt>agent</Dt>
            <Dd>
              {d.agent}
              {e.agent.session_id ? ` #${e.agent.session_id}` : ""}
              {e.agent.session_alive === false ? " · session ended" : ""}
              {e.agent.confidence === "editor_terminal" ? " · editor terminal" : ""}
            </Dd>
          </>
        )}
      </dl>

      <div className="flex flex-wrap items-center gap-1">
        {primary.map((a, i) => (
          <Button key={a.id} size="sm" icon={a.icon} onClick={a.onSelect} title={i === 0 ? a.label : `${a.label}${a.shortcut ? ` (${a.shortcut})` : ""}`}>
            {short[a.id] ?? a.label}
          </Button>
        ))}
      </div>
      {folder.length > 0 && (
        <div className="mt-1 flex flex-wrap items-center gap-1">
          <span className="small-caps pr-1 text-ui text-ink-3">folder</span>
          {folder.map((a) => (
            <Button key={a.id} size="sm" icon={a.icon} onClick={a.onSelect} title={a.label}>
              {short[a.id] ?? a.label.replace(/^Open in /, "")}
            </Button>
          ))}
        </div>
      )}
      <div className="mt-1 flex flex-wrap items-center gap-1">
        <span className="small-caps pr-1 text-ui text-ink-3">explain</span>
        {explain.map((a) => (
          <Button key={a.id} size="sm" icon={a.icon} onClick={a.onSelect} title={a.label}>
            {short[a.id] ?? a.label}
          </Button>
        ))}
      </div>

      <div className="mt-2 flex items-center gap-3 border-t border-line pt-2">
        <p className="flex-1 text-meta leading-snug text-ink-2 [text-wrap:pretty]">{d.safety}</p>
        {stop.phase === "idle" &&
          (canStop(row) ? (
            <Button variant="danger" icon={<Icon.Stop />} onClick={() => setStop({ phase: "confirm" })}>
              Stop
            </Button>
          ) : (
            <span className="shrink-0 text-fine text-ink-3">protected</span>
          ))}
      </div>

      {stop.phase !== "idle" && (
        <div className="rise mt-2 flex flex-wrap items-center justify-end gap-1.5 rounded-control bg-wash px-2 py-1.5 text-meta">
          <StopControls state={stop} row={row} onCancel={() => setStop({ phase: "idle" })} onRun={runStop} />
        </div>
      )}
    </div>
  );
}

/** Platform name for the file manager. */
function cfg_reveal_label(): string {
  const ua = navigator.userAgent;
  if (/Mac/.test(ua)) return "Finder";
  if (/Windows/.test(ua)) return "Explorer";
  return "Files";
}

function Dt({ children }: { children: React.ReactNode }) {
  return <dt className="small-caps pt-px text-ui text-ink-3">{children}</dt>;
}

function Dd({
  children,
  mono = false,
  strike = false,
  title,
}: {
  children: React.ReactNode;
  mono?: boolean;
  strike?: boolean;
  title?: string;
}) {
  return (
    <dd
      title={title}
      className={`truncate text-ink-2 ${mono ? "tnum font-mono text-fine" : ""} ${strike ? "line-through" : ""}`}
    >
      {children}
    </dd>
  );
}

function StopControls({
  state,
  row,
  onCancel,
  onRun,
}: {
  state: StopState;
  row: PortRow;
  onCancel: () => void;
  onRun: (force: boolean) => void;
}) {
  switch (state.phase) {
    case "idle":
      return null;
    case "confirm":
      return (
        <>
          <span className="mr-auto text-ink-2">
            Stop <span className="font-medium text-ink">{row.entry.process_name}</span> on{" "}
            <span className="tnum font-mono">{row.key.port}</span>? Sends SIGTERM and waits.
          </span>
          <Button onClick={onCancel}>Cancel</Button>
          <Button variant="danger" icon={<Icon.Stop />} onClick={() => onRun(false)} autoFocus>
            Stop
          </Button>
        </>
      );
    case "working":
      return <span className="text-ink-2">{state.force ? "Forcing…" : "Stopping…"}</span>;
    case "done":
      return <Outcome report={state.report} onForce={() => onRun(true)} onDismiss={onCancel} />;
    case "failed":
      return (
        <>
          <span className="mr-auto text-danger">{state.message}</span>
          <Button onClick={onCancel}>OK</Button>
        </>
      );
  }
}

function Outcome({
  report,
  onForce,
  onDismiss,
}: {
  report: KillReport;
  onForce: () => void;
  onDismiss: () => void;
}) {
  const o = report.outcome;
  switch (o.state) {
    case "terminated":
    case "forced":
    case "already_gone": {
      const verb = o.state === "forced" ? "Force-stopped" : o.state === "terminated" ? "Stopped" : "Already gone";
      return (
        <span className="inline-flex items-center gap-1 text-live">
          <Icon.Check />
          {verb} in {report.elapsed_ms} ms
          {report.supervisor_hint ? ` · ${report.supervisor_hint}` : ""}
        </span>
      );
    }
    case "still_running":
      return (
        <>
          <span className="mr-auto text-accent-ink">Still running after SIGTERM.</span>
          <Button onClick={onDismiss}>Leave it</Button>
          <Button variant="danger" icon={<Icon.Bolt />} onClick={onForce}>
            Force stop
          </Button>
        </>
      );
    case "refused":
      return (
        <>
          <span className="mr-auto text-accent-ink">Refused: {describeRefusal(o.reason)}</span>
          <Button onClick={onDismiss}>OK</Button>
        </>
      );
    case "permission_denied":
      return (
        <>
          <span className="mr-auto text-danger">Permission denied.</span>
          <Button onClick={onDismiss}>OK</Button>
        </>
      );
  }
}

function describeRefusal(r: RefuseReason): string {
  switch (r.kind) {
    case "protected":
      return `protected process (${r.matched})`;
    case "own_process":
      return "that is this app itself";
    case "system_pid":
      return "system process";
    case "other_user":
      return "owned by another user";
    case "identity_mismatch":
      return `pid now belongs to ${r.actual}`;
  }
}
