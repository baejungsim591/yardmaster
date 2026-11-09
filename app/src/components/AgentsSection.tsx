import { useEffect, useState } from "react";
import { endAgentSession, focusSession, stopLeftovers } from "../lib/ipc";
import type { AgentRow, AgentsPayload, EndedRow, LeftoverRow, StopSummary } from "../types";
import { AgentTile, Icon } from "./icons";
import { Badge, Button, SectionLabel } from "./ui";

/** Serde name of an agent (`claude-code`, or the free text of `Other`). */
function agentId(agent: AgentRow["live"]["agent"]): string {
  return typeof agent === "string" ? agent : agent.other;
}

function hit(fields: string[], query: string): boolean {
  if (!query) return true;
  const q = query.toLowerCase();
  return fields.some((s) => s.toLowerCase().includes(q));
}

function matches(row: AgentRow, query: string): boolean {
  const d = row.display;
  return hit([d.title, d.agent, d.project ?? "", d.folder ?? "", ...d.ports.map(String)], query);
}

function endedMatches(row: EndedRow, query: string): boolean {
  return hit([row.title, row.agent_label, row.project ?? ""], query);
}

function leftoverMatches(row: LeftoverRow, query: string): boolean {
  const d = row.display;
  return hit([d.command, d.agent, d.project ?? "", d.folder ?? "", ...d.ports.map(String)], query);
}

/** How many rows (sessions and leftovers) `AgentsSection` would show for `query`. */
export function agentsMatching(agents: AgentsPayload | null, query: string): number {
  return (
    (agents?.rows ?? []).filter((r) => matches(r, query)).length +
    (agents?.leftovers ?? []).filter((r) => leftoverMatches(r, query)).length
  );
}

/**
 * Live agent sessions above the port list: what each one is doing and what it holds,
 * then what ended sessions left running. Rows and labels come from Rust
 * (`agents_view.rs`); this only filters and renders.
 */
export function AgentsSection({ agents, query }: { agents: AgentsPayload | null; query: string }) {
  const [open, setOpen] = useState<string | null>(null);
  const rows = (agents?.rows ?? []).filter((r) => matches(r, query));
  const leftovers = (agents?.leftovers ?? []).filter((r) => leftoverMatches(r, query));
  if (rows.length === 0 && leftovers.length === 0) return null;
  const waiting = agents?.waiting ?? 0;
  const toggle = (key: string) => setOpen((k) => (k === key ? null : key));

  return (
    <>
      {rows.length > 0 && (
        <section aria-label="Agent sessions">
          <SectionLabel
            trailing={
              waiting > 0 ? <span className="tnum text-fine text-accent-ink">{waiting} waiting</span> : undefined
            }
          >
            Agents
          </SectionLabel>
          <ul className="flex flex-col gap-px">
            {rows.map((r) => (
              <AgentItem key={r.key} row={r} open={open === r.key} onToggle={() => toggle(r.key)} />
            ))}
          </ul>
        </section>
      )}
      {leftovers.length > 0 && agents && (
        <LeftoversSection agents={agents} rows={leftovers} open={open} onToggle={toggle} />
      )}
    </>
  );
}

/**
 * Sessions that ended today while Yardmaster was watching, newest first (Rust keeps the
 * list in `agents_view::merge_ended`). Nothing to act on; it answers "what just finished".
 */
export function EndedSection({ agents, query }: { agents: AgentsPayload | null; query: string }) {
  const rows = (agents?.ended ?? []).filter((r) => endedMatches(r, query));
  if (rows.length === 0) return null;
  return (
    <section aria-label="Sessions finished today">
      <SectionLabel>Finished today</SectionLabel>
      <ul className="flex flex-col gap-px">
        {rows.map((r) => (
          <li key={r.key} className="flex items-center gap-2.5 rounded-row px-2.5 py-1.5">
            <AgentTile agent={agentId(r.agent)} label={r.agent_label} muted />
            <span className="min-w-0 flex-1">
              <span className="block truncate text-title font-title text-ink-2">{r.title}</span>
              <span className="block truncate text-meta text-ink-3">
                {[r.agent_label, r.project && r.project !== r.title ? r.project : null].filter(Boolean).join(" · ")}
              </span>
            </span>
            <span className="tnum shrink-0 text-fine text-ink-3">{r.ended}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** How many ended sessions `EndedSection` would show for `query`. */
export function endedMatching(agents: AgentsPayload | null, query: string): number {
  return (agents?.ended ?? []).filter((r) => endedMatches(r, query)).length;
}

function AgentItem({ row, open, onToggle }: { row: AgentRow; open: boolean; onToggle: () => void }) {
  const d = row.display;
  const idle = d.status === "idle";
  const meta = [d.agent, d.project && d.project !== d.title ? d.project : null, d.meta]
    .filter(Boolean)
    .join(" · ");
  const processes = row.live.footprint.pids.length;

  return (
    <li className={`rounded-row ${open ? "bg-wash" : ""}`}>
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        title={d.folder ?? undefined}
        className="flex w-full items-center gap-2.5 rounded-row px-2.5 py-1.5 text-left transition-colors duration-150 hover:bg-wash"
      >
        <AgentTile agent={agentId(row.live.agent)} label={d.agent} muted={idle} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5">
            <span className={`truncate text-title font-title ${idle ? "text-ink-2 opacity-60" : "text-ink"}`}>
              {d.title}
            </span>
            <Status row={row} />
          </span>
          <span className="block truncate text-meta text-ink-3">{meta}</span>
        </span>
        {d.ports.length > 0 && (
          <span className="tnum shrink-0 font-mono text-meta text-ink-2">
            {d.ports.map((p) => `:${p}`).join(" ")}
          </span>
        )}
      </button>
      {open && (
        <div className="rise px-2.5 pt-0.5 pb-2.5 pl-[44px]">
          <dl className="grid grid-cols-[72px_minmax(0,1fr)] gap-x-3 gap-y-1 text-meta">
            <Term>folder</Term>
            <dd className="truncate font-mono text-ink-2">{d.folder ?? "not recorded"}</dd>
            {d.worktree && (
              <dd className="col-start-2 truncate text-ink-3" title={d.worktree_detail ?? undefined}>
                {[d.worktree, d.worktree_detail].filter(Boolean).join(" · ")}
              </dd>
            )}
            {d.host && (
              <>
                <Term>where</Term>
                <dd className="text-ink-2">{d.host.replace(/^in /, "")}</dd>
              </>
            )}
            <Term>process</Term>
            <dd className="tnum font-mono text-ink-2">
              pid {row.live.pid}
              {row.live.footprint.children.length > 0 ? ` · ${row.live.footprint.children.join(", ")}` : ""}
            </dd>
            {row.live.detached.length > 0 && (
              <>
                <Term>detached</Term>
                <dd className="tnum truncate font-mono text-ink-2">
                  {row.live.detached.map((t) => `${t.name} ${t.pid}`).join(", ")}
                </dd>
              </>
            )}
            {row.live.session_id && (
              <>
                <Term>session</Term>
                <dd className="tnum truncate font-mono text-ink-2">{row.live.session_id}</dd>
              </>
            )}
          </dl>
          <div className="mt-2 flex flex-wrap items-center justify-end gap-1.5 border-t border-line pt-2">
            {d.can_focus && <FocusButton rowKey={row.key} waiting={d.status === "waiting"} />}
            {d.can_end ? (
              <StopFlow
                label="End session"
                confirm={
                  <>
                    End <span className="font-medium text-ink">{d.title}</span>? Stops {d.agent} and{" "}
                    {processes === 1 ? "its process" : `all ${processes} processes`}. The transcript stays, so it can
                    be resumed.
                  </>
                }
                run={(force) => endAgentSession(row.key, force)}
              />
            ) : (
              <p className="text-meta text-ink-3">Runs inside Claude Desktop; end it there.</p>
            )}
          </div>
        </div>
      )}
    </li>
  );
}

type FocusState = { phase: "idle" } | { phase: "working" } | { phase: "done"; text: string } | { phase: "failed"; message: string };

/** "Go to terminal": the confirmation fades back to the button after a few seconds. */
function FocusButton({ rowKey, waiting }: { rowKey: string; waiting: boolean }) {
  const [state, setState] = useState<FocusState>({ phase: "idle" });
  useEffect(() => {
    if (state.phase !== "done") return;
    const t = setTimeout(() => setState({ phase: "idle" }), 3000);
    return () => clearTimeout(t);
  }, [state]);
  const go = () => {
    setState({ phase: "working" });
    focusSession(rowKey)
      .then((f) => setState({ phase: "done", text: `Brought ${f.what} to the front` }))
      .catch((err: unknown) => setState({ phase: "failed", message: String(err) }));
  };
  if (state.phase === "done") {
    return (
      <span className="rise inline-flex items-center gap-1 text-meta text-live" role="status">
        <Icon.Check />
        {state.text}
      </span>
    );
  }
  if (state.phase === "failed") {
    return (
      <span className="rise inline-flex items-center gap-1.5 text-meta text-danger" role="alert">
        {state.message}
        <Button onClick={() => setState({ phase: "idle" })}>OK</Button>
      </span>
    );
  }
  return (
    <Button
      variant={waiting ? "accent" : "tint"}
      icon={<Icon.Terminal />}
      onClick={go}
      disabled={state.phase === "working"}
    >
      Go to terminal
    </Button>
  );
}

function LeftoversSection({
  agents,
  rows,
  open,
  onToggle,
}: {
  agents: AgentsPayload;
  rows: LeftoverRow[];
  open: string | null;
  onToggle: (key: string) => void;
}) {
  return (
    <section aria-label="Left behind by agent sessions">
      <SectionLabel trailing={<span className="tnum text-fine text-ink-3">{agents.leftover_summary}</span>}>
        Left behind
      </SectionLabel>
      <ul className="flex flex-col gap-px">
        {rows.map((r) => (
          <LeftoverItem key={r.key} row={r} open={open === r.key} onToggle={() => onToggle(r.key)} />
        ))}
      </ul>
      {agents.sweepable > 1 && (
        <div className="flex justify-end px-1 pt-1">
          <StopFlow
            label={`Stop all ${agents.sweepable}`}
            compact
            confirm={
              <>
                Stop the {agents.sweepable} process trees whose session ended? Unclear and protected ones stay.
              </>
            }
            run={(force) => stopLeftovers(null, force)}
          />
        </div>
      )}
    </section>
  );
}

function LeftoverItem({ row, open, onToggle }: { row: LeftoverRow; open: boolean; onToggle: () => void }) {
  const d = row.display;
  const meta = [d.agent, d.project, d.meta].filter(Boolean).join(" · ");
  return (
    <li className={`rounded-row ${open ? "bg-wash" : ""}`}>
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        title={d.folder ?? undefined}
        className="flex w-full items-center gap-2.5 rounded-row px-2.5 py-1.5 text-left transition-colors duration-150 hover:bg-wash"
      >
        <AgentTile agent={agentId(row.leftover.agent)} label={d.agent} muted />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5">
            <span className="truncate font-mono text-meta text-ink-2" title={d.command}>
              {d.command}
            </span>
            <span className="shrink-0 text-fine text-ink-3">{d.state}</span>
          </span>
          <span className="block truncate text-meta text-ink-3">{meta}</span>
        </span>
        {d.ports.length > 0 && (
          <span className="tnum shrink-0 font-mono text-meta text-ink-2">
            {d.ports.map((p) => `:${p}`).join(" ")}
          </span>
        )}
      </button>
      {open && (
        <div className="rise px-2.5 pt-0.5 pb-2.5 pl-[44px]">
          <p className="text-meta leading-snug text-ink-2 [text-wrap:pretty]">{d.explain}</p>
          <dl className="mt-1.5 grid grid-cols-[72px_minmax(0,1fr)] gap-x-3 gap-y-1 text-meta">
            <Term>folder</Term>
            <dd className="truncate font-mono text-ink-2">{d.folder ?? "not recorded"}</dd>
            <Term>process</Term>
            <dd className="tnum font-mono text-ink-2">
              pid {row.leftover.process.pid}
              {row.leftover.footprint.pids.length > 1
                ? ` + ${row.leftover.footprint.pids.length - 1} below it`
                : ""}
            </dd>
          </dl>
          {d.stoppable && (
            <div className="mt-2 border-t border-line pt-2">
              <StopFlow
                label="Stop"
                confirm={
                  <>
                    Stop <span className="font-mono text-ink">{row.leftover.process.name}</span>
                    {row.leftover.footprint.pids.length > 1 ? " and its children" : ""}? Sends SIGTERM and waits.
                  </>
                }
                run={(force) => stopLeftovers([row.key], force)}
              />
            </div>
          )}
        </div>
      )}
    </li>
  );
}

type Flow =
  | { phase: "idle" }
  | { phase: "confirm" }
  | { phase: "working"; force: boolean }
  | { phase: "done"; summary: StopSummary }
  | { phase: "failed"; message: string };

/**
 * Confirm → run → result, graceful first; a force retry is offered only when Rust says
 * something ignored SIGTERM. Shared by End session, Stop, and Stop all.
 */
function StopFlow({
  label,
  confirm,
  run,
  compact = false,
}: {
  label: string;
  confirm: React.ReactNode;
  run: (force: boolean) => Promise<StopSummary>;
  compact?: boolean;
}) {
  const [flow, setFlow] = useState<Flow>({ phase: "idle" });
  const go = (force: boolean) => {
    setFlow({ phase: "working", force });
    run(force)
      .then((summary) => setFlow({ phase: "done", summary }))
      .catch((err: unknown) => setFlow({ phase: "failed", message: String(err) }));
  };
  const reset = () => setFlow({ phase: "idle" });

  if (flow.phase === "idle") {
    return (
      <div className={compact ? "" : "flex justify-end"}>
        <Button variant="danger" size={compact ? "sm" : "md"} icon={<Icon.Stop />} onClick={() => setFlow({ phase: "confirm" })}>
          {label}
        </Button>
      </div>
    );
  }
  return (
    <div className="rise flex flex-wrap items-center justify-end gap-1.5 rounded-control bg-wash px-2 py-1.5 text-meta">
      {flow.phase === "confirm" && (
        <>
          <span className="mr-auto text-ink-2 [text-wrap:pretty]">{confirm}</span>
          <Button onClick={reset}>Cancel</Button>
          <Button variant="danger" icon={<Icon.Stop />} onClick={() => go(false)} autoFocus>
            {label}
          </Button>
        </>
      )}
      {flow.phase === "working" && (
        <span className="text-ink-2">{flow.force ? "Forcing…" : "Stopping…"}</span>
      )}
      {flow.phase === "done" &&
        (flow.summary.result === "done" ? (
          <span className="inline-flex items-center gap-1 text-live">
            <Icon.Check />
            {flow.summary.message}
          </span>
        ) : (
          <>
            <span className={`mr-auto ${flow.summary.result === "denied" ? "text-danger" : "text-accent-ink"}`}>
              {flow.summary.message}
            </span>
            <Button onClick={reset}>{flow.summary.can_force ? "Leave it" : "OK"}</Button>
            {flow.summary.can_force && (
              <Button variant="danger" icon={<Icon.Bolt />} onClick={() => go(true)}>
                Force stop
              </Button>
            )}
          </>
        ))}
      {flow.phase === "failed" && (
        <>
          <span className="mr-auto text-danger">{flow.message}</span>
          <Button onClick={reset}>OK</Button>
        </>
      )}
    </div>
  );
}

function Status({ row }: { row: AgentRow }) {
  const d = row.display;
  const title = d.since ? `${d.status_label} ${d.since}` : d.status_label;
  switch (d.status) {
    case "waiting":
      return (
        <span title={title}>
          <Badge tone="accent">{d.status_label}</Badge>
        </span>
      );
    case "working":
      return (
        <span className="inline-flex items-center gap-1 text-fine text-ink-2" title={title}>
          <span className="working-pulse h-1.5 w-1.5 rounded-full bg-accent" aria-hidden />
          {d.status_label}
        </span>
      );
    case "idle":
      return (
        <span className="truncate text-fine text-ink-3" title={title}>
          {d.status_label}
          {d.since ? ` ${d.since}` : ""}
        </span>
      );
    case "unknown":
      return null;
  }
}

function Term({ children }: { children: React.ReactNode }) {
  return <dt className="pt-px text-ui text-ink-3">{children}</dt>;
}
