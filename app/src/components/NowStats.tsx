import type { ReactNode } from "react";
import type { Agent, AgentsPayload, LiveStatus, Storage, UsagePart, UsagePayload } from "../types";
import { AGENTS } from "./TokensReport";
import { BarChart, VendorDot, vendorColor } from "./ui";

/** The agent id a colour is looked up by (`other` for agents without their own). */
export function agentKey(agent: Agent | null): string {
  if (agent === null) return "other";
  return typeof agent === "string" ? agent : agent.other;
}

/**
 * A stat card of the Now row: label, one figure, detail lines, and a graphic pinned to
 * the bottom so cards of a row (which stretch to the tallest) end on the same line. With
 * `onOpen` the whole card is one button to the view behind the figure.
 */
export function NowCard({
  label,
  value,
  detail,
  graphic,
  onOpen,
  openTitle,
}: {
  label: string;
  value: string;
  detail?: ReactNode;
  graphic?: ReactNode;
  onOpen?: () => void;
  openTitle?: string;
}) {
  const body = (
    <>
      <span className="truncate text-meta text-ink-3">{label}</span>
      <span className="tnum truncate font-mono text-figure font-semibold tracking-[-0.02em] text-ink">{value}</span>
      {detail && <span className="flex flex-col gap-0.5 text-meta text-ink-3">{detail}</span>}
      {graphic && <div className="mt-auto min-w-0 pt-2">{graphic}</div>}
    </>
  );
  const shape = "flex h-full min-w-0 flex-col gap-1 rounded-row bg-wash px-3 py-2.5 text-left";
  if (!onOpen) return <section className={shape}>{body}</section>;
  return (
    <button
      type="button"
      title={openTitle}
      onClick={onOpen}
      className={`${shape} transition-colors duration-150 ease-out-quick hover:bg-wash-2`}
    >
      {body}
    </button>
  );
}

const STATE_COLOR: Record<"working" | "waiting" | "idle", string> = {
  working: "var(--series-2)",
  waiting: "var(--accent)",
  idle: "var(--ink-3)",
};

function stateOf(s: LiveStatus): "working" | "waiting" | "idle" {
  return s === "working" || s === "waiting" ? s : "idle";
}

/** Agents running now: the figure, who waits, what finished, a state bar, and the count per tool. */
export function AgentsTile({ agents }: { agents: AgentsPayload | null }) {
  const rows = agents?.rows ?? [];
  const running = rows.length;
  const waiting = agents?.waiting ?? 0;
  const finished = agents?.ended.length ?? 0;
  const counts = (["working", "waiting", "idle"] as const).map((s) => ({
    state: s,
    n: rows.filter((r) => stateOf(r.display.status) === s).length,
  }));
  const perTool = new Map<string, { label: string; n: number }>();
  for (const r of rows) {
    const id = agentKey(r.live.agent);
    const cur = perTool.get(id);
    perTool.set(id, { label: r.display.agent, n: (cur?.n ?? 0) + 1 });
  }
  return (
    <NowCard
      label="Agents running"
      value={agents ? String(running) : "—"}
      detail={
        agents && (
          <>
            {waiting > 0 ? (
              <span className="text-accent-ink">{waiting} waiting for you</span>
            ) : (
              <span>{running > 0 ? "None waiting" : "Nothing running"}</span>
            )}
            {finished > 0 && <span className="tnum">{finished} finished today</span>}
            {agents.leftover_summary && (
              <span className="truncate" title={agents.leftover_summary}>
                {agents.leftover_summary}
              </span>
            )}
          </>
        )
      }
      graphic={
        agents && (
          <div className="flex flex-col gap-1.5">
            <div
              className="flex h-1.5 gap-[2px] overflow-hidden rounded-full bg-track"
              role="img"
              aria-label={counts.map((c) => `${c.n} ${c.state}`).join(", ")}
            >
              {counts
                .filter((c) => c.n > 0)
                .map((c) => (
                  <div
                    key={c.state}
                    className="h-full"
                    style={{ flexGrow: c.n, flexBasis: 0, minWidth: 3, background: STATE_COLOR[c.state] }}
                  />
                ))}
            </div>
            <div className="flex flex-wrap gap-x-3 gap-y-0.5 text-fine text-ink-3">
              {counts
                .filter((c) => c.n > 0)
                .map((c) => (
                  <span key={c.state} className="inline-flex items-center gap-1.5">
                    <span aria-hidden className="h-1.5 w-1.5 rounded-full" style={{ background: STATE_COLOR[c.state] }} />
                    <span className="tnum font-mono text-ink-2">{c.n}</span> {c.state}
                  </span>
                ))}
              {running === 0 && <span>No sessions</span>}
            </div>
            {perTool.size > 0 && (
              <ul className="flex flex-col gap-0.5">
                {[...perTool.entries()].slice(0, 3).map(([id, t]) => (
                  <li key={id} className="flex items-center gap-1.5 text-fine">
                    <VendorDot agent={id} />
                    <span className="min-w-0 flex-1 truncate text-ink-3">{t.label}</span>
                    <span className="tnum shrink-0 font-mono text-ink-2">{t.n}</span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )
      }
    />
  );
}

/** Today's tokens per agent: a thin bar in vendor colours and the largest three by name. */
export function TokenSplit({ parts }: { parts: UsagePart[] }) {
  const total = parts.reduce((a, p) => a + p.tokens, 0);
  if (total === 0) return <span className="text-fine text-ink-3">None yet today</span>;
  const named = [...parts].sort((a, b) => b.tokens - a.tokens).slice(0, 3);
  return (
    <div className="flex flex-col gap-1.5">
      <div
        className="flex h-1.5 gap-[2px] overflow-hidden rounded-full"
        role="img"
        aria-label={parts.map((p) => `${p.label} ${p.value}`).join(", ")}
      >
        {parts
          .filter((p) => p.tokens > 0)
          .map((p) => (
            <div
              key={p.key}
              className="h-full"
              style={{ flexGrow: p.tokens, flexBasis: 0, minWidth: 2, background: vendorColor(agentKey(p.agent)) }}
            />
          ))}
      </div>
      <ul className="flex flex-wrap gap-x-3 gap-y-0.5">
        {named.map((p) => (
          <li key={p.key} className="flex items-center gap-1.5 text-fine">
            <VendorDot agent={agentKey(p.agent)} />
            <span className="text-ink-3" title={p.label}>
              {p.label}
            </span>
            <span className="tnum font-mono text-ink-2">{p.value}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/**
 * The week's bars stacked by agent, as Rust sent them. No legend: `TokenSplit` beside it
 * names the agents in the same colours, and a narrow card has no room for both.
 */
export function MiniTokenChart({ usage, height = 56 }: { usage: UsagePayload; height?: number }) {
  return (
    <BarChart
      height={height}
      legend={false}
      label={`Tokens ${usage.chart_title.toLowerCase()}, by agent`}
      series={usage.chart_agents.map((p) => ({
        key: p.key,
        label: p.label,
        color: vendorColor(agentKey(p.agent)),
      }))}
      bars={usage.bars.map((b) => ({
        key: `${b.label}${b.sub}`,
        label: b.label,
        sub: b.sub,
        title: b.title,
        values: usage.chart_agents.map((l) => b.agents.find((p) => p.key === l.key)?.tokens ?? 0),
        valueLabels: usage.chart_agents.map((l) => b.agents.find((p) => p.key === l.key)?.value ?? "—"),
        ...(b.current ? { current: true } : {}),
      }))}
    />
  );
}

/** Today's figure: the current bar of the week, as Rust formatted it. */
export function todayValue(usage: UsagePayload | null): string {
  if (!usage) return "—";
  const bar = usage.bars.find((b) => b.current);
  return bar ? bar.value || "0" : "—";
}

/** Today's per-agent parts. */
export function todayParts(usage: UsagePayload | null): UsagePart[] {
  return usage?.bars.find((b) => b.current)?.agents ?? [];
}

export function TokensTile({ usage, onOpen }: { usage: UsagePayload | null; onOpen: () => void }) {
  return (
    <NowCard
      label="Tokens today"
      value={todayValue(usage)}
      detail={
        usage && (
          <span className="truncate" title={usage.untracked.join("\n") || undefined}>
            {usage.total} in 7 days
          </span>
        )
      }
      onOpen={onOpen}
      openTitle="Open Usage (⌘4)"
      graphic={
        usage && (
          <div className="flex flex-col gap-1.5">
            {usage.bars.length > 1 && usage.chart_agents.length > 0 && (
              <div className="-mx-2.5 -mt-1">
                <MiniTokenChart usage={usage} />
              </div>
            )}
            <TokenSplit parts={todayParts(usage)} />
          </div>
        )
      }
    />
  );
}

/** The vendor colour key for a Rust agent label (`Claude Code`), `other` for one without its own. */
function agentIdFor(label: string): string {
  return AGENTS.find((a) => a.label === label)?.value ?? "other";
}

/**
 * Agent data on disk: the total and session count, the three largest projects with a bar
 * each (the Reclaim row style), and the split by agent in vendor colours under them.
 */
export function DiskTile({ storage, onOpen }: { storage: Storage | null; onOpen: () => void }) {
  const agents = storage?.by_agent.filter((g) => g.bytes > 0) ?? [];
  return (
    <NowCard
      label="Agent data on disk"
      value={storage?.total ?? "—"}
      detail={
        storage ? (
          <span className="tnum">{`${storage.sessions} session${storage.sessions === 1 ? "" : "s"} · ${agents.length} agent${agents.length === 1 ? "" : "s"}`}</span>
        ) : undefined
      }
      onOpen={onOpen}
      openTitle="Open Reclaim (⌘2)"
      graphic={
        storage &&
        agents.length > 0 && (
          <div className="flex flex-col gap-2">
            {storage.by_project.length > 0 && (
              <ul className="flex flex-col gap-1.5" aria-label="Largest projects">
                {storage.by_project.slice(0, 3).map((g) => (
                  <li key={`${g.label}${g.detail ?? ""}`} className="flex flex-col gap-0.5">
                    <span className="flex items-baseline gap-2 text-fine">
                      <span className="min-w-0 flex-1 truncate text-ink-3" title={g.detail ?? g.label}>
                        {g.label}
                      </span>
                      <span className="tnum shrink-0 font-mono text-ink-2">{g.size}</span>
                    </span>
                    <span className="block h-1 rounded-[2px] bg-wash-2" aria-hidden>
                      <span
                        className="block h-full rounded-[2px] bg-accent/70"
                        style={{ width: `${Math.max(2, Math.min(100, g.percent))}%` }}
                      />
                    </span>
                  </li>
                ))}
              </ul>
            )}
            <div className="flex flex-col gap-1.5">
              <div
                className="flex h-1.5 gap-[2px] overflow-hidden rounded-full"
                role="img"
                aria-label={agents.map((g) => `${g.label} ${g.size}`).join(", ")}
              >
                {agents.map((g) => (
                  <div
                    key={g.label}
                    className="h-full"
                    style={{ flexGrow: g.bytes, flexBasis: 0, minWidth: 2, background: vendorColor(agentIdFor(g.label)) }}
                  />
                ))}
              </div>
              <ul className="flex flex-wrap gap-x-3 gap-y-0.5">
                {agents.slice(0, 3).map((g) => (
                  <li key={g.label} className="flex items-center gap-1.5 text-fine">
                    <VendorDot agent={agentIdFor(g.label)} />
                    <span className="text-ink-3">{g.label}</span>
                    <span className="tnum font-mono text-ink-2">{g.size}</span>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        )
      }
    />
  );
}
