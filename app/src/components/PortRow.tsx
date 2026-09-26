import { useEffect, useRef, useState } from "react";
import {
  copyText,
  openInBrowser,
  revealCwd,
  setLabel,
  stopPort,
  toggleHidden,
  togglePin,
} from "../lib/ipc";
import type { KillReport, PortRow, RefuseReason } from "../types";

interface Props {
  row: PortRow;
  /** Section header rendered above this row, if it starts a group. */
  header: string | null;
  selected: boolean;
  expanded: boolean;
  onSelect: () => void;
  onToggle: () => void;
}

const categoryDot: Record<PortRow["entry"]["classification"]["category"], string> = {
  dev: "bg-emerald-500",
  database: "bg-violet-500",
  docker: "bg-sky-500",
  editor: "bg-slate-400",
  system: "bg-slate-300 dark:bg-slate-600",
  other: "bg-amber-500",
};

export function PortRowItem({ row, header, selected, expanded, onSelect, onToggle }: Props) {
  const { display: d, entry: e, key } = row;
  const subtitle = [
    e.process_name !== d.title ? e.process_name : null,
    d.framework,
    d.branch ? `⎇ ${d.branch}` : null,
    d.worktree ? `wt ${d.worktree}` : null,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <li data-row={`${key.pid}:${key.port}:${key.protocol}`} className="group">
      {header && (
        <div className="px-2.5 pt-2 pb-1 text-[10px] font-semibold uppercase tracking-wide text-slate-400">
          {header}
        </div>
      )}
      <div
        className={`rounded-lg transition-colors ${
          expanded
            ? "bg-black/5 dark:bg-white/10"
            : selected
              ? "bg-sky-50 ring-1 ring-sky-300/60 dark:bg-sky-950/40 dark:ring-sky-700/60"
              : "hover:bg-black/[.035] dark:hover:bg-white/[.06]"
        } ${d.user_hidden ? "opacity-60" : ""}`}
      >
      <button
        type="button"
        onClick={onToggle}
        onMouseEnter={onSelect}
        aria-expanded={expanded}
        className="flex w-full items-center gap-2.5 px-2.5 py-2 text-left"
      >
        <span
          className={`h-2 w-2 shrink-0 rounded-full ${categoryDot[e.classification.category]}`}
          aria-hidden
        />
        <span className="w-[52px] shrink-0 font-mono text-sm font-semibold tabular-nums">
          {key.port}
        </span>
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5">
            <span className="truncate text-[13px] font-medium">{d.title}</span>
            {d.agent && <AgentBadge label={d.agent} alive={d.agent_alive} />}
            {e.scope === "network" && (
              <span
                title="Bound to all interfaces; reachable from the network"
                className="rounded bg-amber-100 px-1 text-[10px] font-medium text-amber-800 dark:bg-amber-900/50 dark:text-amber-300"
              >
                LAN
              </span>
            )}
          </span>
          <span className="block truncate text-[11px] text-slate-500 dark:text-slate-400">
            {d.orphan ? (
              <span className="text-amber-600 dark:text-amber-400">⚠ {d.orphan}</span>
            ) : (
              subtitle || `pid ${key.pid}`
            )}
          </span>
        </span>
        <span className="shrink-0 font-mono text-[11px] tabular-nums text-slate-400">{d.memory}</span>
        <span
          role="button"
          tabIndex={-1}
          title={d.pinned ? "Unpin" : "Pin to top"}
          aria-label={d.pinned ? "Unpin" : "Pin to top"}
          onClick={(ev) => {
            ev.stopPropagation();
            void togglePin(key);
          }}
          className={`shrink-0 text-sm leading-none transition-opacity ${
            d.pinned
              ? "text-amber-500"
              : "text-slate-400 opacity-0 group-hover:opacity-100 hover:text-amber-500"
          }`}
        >
          {d.pinned ? "★" : "☆"}
        </span>
      </button>
      {expanded && <Detail row={row} />}
      </div>
    </li>
  );
}

function AgentBadge({ label, alive }: { label: string; alive: boolean | null }) {
  const ended = alive === false;
  return (
    <span
      title={ended ? `${label} session has ended` : `Started by ${label}`}
      className={`shrink-0 rounded px-1 text-[10px] font-medium ${
        ended
          ? "bg-slate-200 text-slate-600 line-through dark:bg-slate-700 dark:text-slate-300"
          : "bg-fuchsia-100 text-fuchsia-800 dark:bg-fuchsia-900/50 dark:text-fuchsia-300"
      }`}
    >
      {label}
    </span>
  );
}

type StopState =
  | { phase: "idle" }
  | { phase: "confirm" }
  | { phase: "working"; force: boolean }
  | { phase: "done"; report: KillReport }
  | { phase: "failed"; message: string };

function Detail({ row }: { row: PortRow }) {
  const { display: d, entry: e, key } = row;
  const [stop, setStop] = useState<StopState>({ phase: "idle" });
  const [copied, setCopied] = useState(false);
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

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 1200);
    return () => clearTimeout(t);
  }, [copied]);

  const runStop = async (force: boolean) => {
    setStop({ phase: "working", force });
    try {
      const report = await stopPort(key, force);
      setStop({ phase: "done", report });
    } catch (err) {
      setStop({ phase: "failed", message: String(err) });
    }
  };

  const cmd = e.cmdline.join(" ");

  return (
    <div className="flex flex-col gap-2 px-2.5 pb-2.5 text-[11px]">
      <dl className="grid grid-cols-[64px_1fr] gap-x-2 gap-y-0.5 text-slate-600 dark:text-slate-300">
        <dt className="text-slate-400">label</dt>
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
              className="w-full rounded border border-sky-400 bg-white px-1 py-0.5 text-[11px] outline-none dark:bg-slate-800"
            />
          ) : (
            <button
              type="button"
              onClick={() => {
                setDraft(d.label ?? "");
                setEditing(true);
              }}
              className="rounded px-1 -mx-1 text-left hover:bg-black/5 dark:hover:bg-white/10"
              title="Rename"
            >
              {d.label ?? <span className="text-slate-400">add a label…</span>}
            </button>
          )}
        </dd>
        <dt className="text-slate-400">process</dt>
        <dd className="truncate font-mono">
          {e.process_name} · pid {key.pid}
          {e.parent_pid !== null ? ` · ppid ${e.parent_pid}` : ""}
        </dd>
        {cmd && (
          <>
            <dt className="text-slate-400">command</dt>
            <dd className="truncate font-mono" title={cmd}>
              {cmd}
            </dd>
          </>
        )}
        {e.cwd && (
          <>
            <dt className="text-slate-400">folder</dt>
            <dd className={`truncate font-mono ${e.cwd_exists ? "" : "line-through"}`} title={e.cwd}>
              {e.cwd}
            </dd>
          </>
        )}
        <dt className="text-slate-400">bound to</dt>
        <dd className="font-mono">
          {e.bind_addrs.join(", ")} · {key.protocol}
        </dd>
        {e.agent && (
          <>
            <dt className="text-slate-400">agent</dt>
            <dd>
              {d.agent}
              {e.agent.session_id ? ` #${e.agent.session_id}` : ""}
              {e.agent.session_alive === false ? " (session ended)" : ""}
              {e.agent.confidence === "editor_terminal" ? " (editor terminal)" : ""}
            </dd>
          </>
        )}
      </dl>

      <div className="flex flex-wrap items-center gap-1.5">
        {d.url && (
          <Action onClick={() => void openInBrowser(d.url ?? "")}>Open ↗</Action>
        )}
        <Action
          onClick={() => {
            void copyText(String(key.port)).then(() => setCopied(true));
          }}
        >
          {copied ? "Copied" : "Copy port"}
        </Action>
        {e.cwd && e.cwd_exists && (
          <Action onClick={() => void revealCwd(key)}>Reveal folder</Action>
        )}
        <Action onClick={() => void toggleHidden(key)}>{d.user_hidden ? "Unhide" : "Hide"}</Action>
        <div className="flex-1" />
        {stop.phase === "idle" && (
          <StopControls state={stop} row={row} onConfirm={() => setStop({ phase: "confirm" })} onCancel={() => setStop({ phase: "idle" })} onRun={runStop} />
        )}
      </div>
      {stop.phase !== "idle" && (
        <div className="flex flex-wrap items-center justify-end gap-1.5">
          <StopControls state={stop} row={row} onConfirm={() => setStop({ phase: "confirm" })} onCancel={() => setStop({ phase: "idle" })} onRun={runStop} />
        </div>
      )}
    </div>
  );
}

function StopControls({
  state,
  row,
  onConfirm,
  onCancel,
  onRun,
}: {
  state: StopState;
  row: PortRow;
  onConfirm: () => void;
  onCancel: () => void;
  onRun: (force: boolean) => void;
}) {
  const protectedRow = row.entry.classification.protected_by_default || !row.entry.same_user;

  switch (state.phase) {
    case "idle":
      return protectedRow ? (
        <span className="text-slate-400" title="Databases, Docker, editors and other users' processes are protected">
          protected
        </span>
      ) : (
        <Action danger onClick={onConfirm}>
          Stop
        </Action>
      );
    case "confirm":
      return (
        <>
          <span className="text-slate-500">Stop {row.entry.process_name}?</span>
          <Action onClick={onCancel}>Cancel</Action>
          <Action danger onClick={() => onRun(false)}>
            Stop
          </Action>
        </>
      );
    case "working":
      return <span className="text-slate-500">{state.force ? "Forcing…" : "Stopping…"}</span>;
    case "done":
      return <Outcome report={state.report} onForce={() => onRun(true)} onDismiss={onCancel} />;
    case "failed":
      return (
        <>
          <span className="text-red-600 dark:text-red-400">{state.message}</span>
          <Action onClick={onCancel}>OK</Action>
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
        <span className="text-emerald-600 dark:text-emerald-400">
          {verb} in {report.elapsed_ms} ms
          {report.supervisor_hint ? ` · ${report.supervisor_hint}` : ""}
        </span>
      );
    }
    case "still_running":
      return (
        <>
          <span className="text-amber-600 dark:text-amber-400">Still running after SIGTERM.</span>
          <Action onClick={onDismiss}>Leave it</Action>
          <Action danger onClick={onForce}>
            Force stop
          </Action>
        </>
      );
    case "refused":
      return (
        <>
          <span className="text-amber-600 dark:text-amber-400">Refused: {describeRefusal(o.reason)}</span>
          <Action onClick={onDismiss}>OK</Action>
        </>
      );
    case "permission_denied":
      return (
        <>
          <span className="text-red-600 dark:text-red-400">Permission denied.</span>
          <Action onClick={onDismiss}>OK</Action>
        </>
      );
  }
}

function describeRefusal(r: RefuseReason): string {
  switch (r.kind) {
    case "protected":
      return `protected process (${r.matched})`;
    case "own_process":
      return "that is PortKit itself";
    case "system_pid":
      return "system process";
    case "other_user":
      return "owned by another user";
    case "identity_mismatch":
      return `pid now belongs to ${r.actual}`;
  }
}

function Action({
  children,
  onClick,
  danger = false,
}: {
  children: React.ReactNode;
  onClick: () => void;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`rounded-md border px-2 py-1 text-[11px] font-medium transition-colors ${
        danger
          ? "border-red-200 text-red-700 hover:bg-red-50 dark:border-red-900 dark:text-red-300 dark:hover:bg-red-950/50"
          : "border-black/10 text-slate-700 hover:bg-black/5 dark:border-white/15 dark:text-slate-200 dark:hover:bg-white/10"
      }`}
    >
      {children}
    </button>
  );
}
