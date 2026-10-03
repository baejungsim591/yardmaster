import { useState } from "react";
import type { AgentRow, AgentsPayload } from "../types";
import { AgentTile } from "./icons";
import { Badge, SectionLabel } from "./ui";

/** Serde name of an agent (`claude-code`, or the free text of `Other`). */
function agentId(row: AgentRow): string {
  const a = row.live.agent;
  return typeof a === "string" ? a : a.other;
}

function matches(row: AgentRow, query: string): boolean {
  if (!query) return true;
  const q = query.toLowerCase();
  const d = row.display;
  return [d.title, d.agent, d.project ?? "", d.folder ?? "", ...d.ports.map(String)].some((s) =>
    s.toLowerCase().includes(q),
  );
}

/** How many rows `AgentsSection` would show for `query`. */
export function agentsMatching(agents: AgentsPayload | null, query: string): number {
  return (agents?.rows ?? []).filter((r) => matches(r, query)).length;
}

/**
 * Live agent sessions above the port list: what each one is doing and what it holds.
 * Rows and labels come from Rust (`agents_view.rs`); this only filters and renders.
 */
export function AgentsSection({ agents, query }: { agents: AgentsPayload | null; query: string }) {
  const [open, setOpen] = useState<string | null>(null);
  const rows = (agents?.rows ?? []).filter((r) => matches(r, query));
  if (rows.length === 0) return null;
  const waiting = agents?.waiting ?? 0;

  return (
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
          <AgentItem key={r.key} row={r} open={open === r.key} onToggle={() => setOpen((k) => (k === r.key ? null : r.key))} />
        ))}
      </ul>
    </section>
  );
}

function AgentItem({ row, open, onToggle }: { row: AgentRow; open: boolean; onToggle: () => void }) {
  const d = row.display;
  const idle = d.status === "idle";
  const meta = [d.agent, d.project && d.project !== d.title ? d.project : null, d.meta]
    .filter(Boolean)
    .join(" · ");

  return (
    <li className={`rounded-row ${open ? "bg-wash" : ""}`}>
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        title={d.folder ?? undefined}
        className="flex w-full items-center gap-2.5 rounded-row px-2.5 py-1.5 text-left transition-colors duration-150 hover:bg-wash"
      >
        <AgentTile agent={agentId(row)} label={d.agent} muted={idle} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5">
            <span className={`truncate text-title font-title ${idle ? "text-ink-2" : "text-ink"}`}>{d.title}</span>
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
        <dl className="rise grid grid-cols-[72px_minmax(0,1fr)] gap-x-3 gap-y-1 px-2.5 pt-0.5 pb-2.5 pl-[44px] text-meta">
          <Term>folder</Term>
          <dd className="truncate font-mono text-ink-2">{d.folder ?? "not recorded"}</dd>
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
          {row.live.session_id && (
            <>
              <Term>session</Term>
              <dd className="tnum truncate font-mono text-ink-2">{row.live.session_id}</dd>
            </>
          )}
        </dl>
      )}
    </li>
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
          <span className="shimmer h-1.5 w-1.5 rounded-full bg-ink-2" aria-hidden />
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
  return <dt className="small-caps pt-px text-ui text-ink-3">{children}</dt>;
}
