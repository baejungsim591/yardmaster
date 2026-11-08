import type { AgentsPayload, DashboardTab, Storage, UsageLimits, UsagePart, UsagePayload } from "../types";
import { Ring, StatCard, VendorDot, vendorColor } from "./ui";

/** The agent id a colour is looked up by (`other` for agents without their own). */
function agentKey(agent: UsageLimits["agent"] | UsagePart["agent"]): string {
  return typeof agent === "string" ? agent : "other";
}

/**
 * The main window's Now summary: one row of cards for the machine as a whole —
 * agents running and waiting, each tool's limit rings, tokens today, and the disk
 * the agents' data takes. Every figure comes from a Rust payload (the poller's
 * agents and limits, the window's one session scan); a card leads to the tab
 * behind its number. Missing data shows as a dash, never as zero.
 */
export function NowSummary({
  agents,
  limits,
  today,
  storage,
  onOpen,
}: {
  agents: AgentsPayload | null;
  limits: UsageLimits[] | null;
  /** `getUsage({ days: 1 })` over the window's scan; null until it arrives. */
  today: UsagePayload | null;
  storage: Storage | null;
  onOpen: (tab: DashboardTab) => void;
}) {
  return (
    <div className="grid grid-flow-row-dense grid-cols-3 gap-2 lg:grid-cols-[minmax(0,0.9fr)_minmax(0,3fr)_minmax(0,1fr)_minmax(0,1fr)]">
      <AgentsCard agents={agents} />
      <LimitsCard limits={limits} onOpen={() => onOpen("usage")} />
      <StatCard
        label="Tokens today"
        value={today?.total ?? "—"}
        onOpen={() => onOpen("usage")}
        openTitle="Open Usage (⌘4)"
      >
        {today && <AgentSplit parts={today.chart_agents} />}
      </StatCard>
      <StatCard
        label="Agent data on disk"
        value={storage?.total ?? "—"}
        detail={storage ? `${storage.sessions} session${storage.sessions === 1 ? "" : "s"}` : undefined}
        onOpen={() => onOpen("reclaim")}
        openTitle="Open Reclaim (⌘2)"
      >
        {storage && storage.by_agent.length > 1 && (
          <ul className="flex flex-col gap-0.5">
            {storage.by_agent.slice(0, 3).map((g) => (
              <li key={g.label} className="flex items-baseline gap-2 text-fine">
                <span className="min-w-0 flex-1 truncate text-ink-3" title={g.label}>
                  {g.label}
                </span>
                <span className="tnum shrink-0 font-mono text-ink-2">{g.size}</span>
              </li>
            ))}
          </ul>
        )}
      </StatCard>
    </div>
  );
}

function AgentsCard({ agents }: { agents: AgentsPayload | null }) {
  const running = agents?.rows.length ?? 0;
  const waiting = agents?.waiting ?? 0;
  const finished = agents?.ended.length ?? 0;
  return (
    <StatCard
      label="Agents running"
      value={agents ? String(running) : "—"}
      detail={
        agents && (
          <span className="flex flex-col gap-0.5">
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
          </span>
        )
      }
    />
  );
}

/**
 * Rings for every tool that has a reading (5-hour, weekly), side by side; tools that
 * keep no limits on disk share one line under them, so the card never shows 0 % for
 * them.
 */
function LimitsCard({ limits, onOpen }: { limits: UsageLimits[] | null; onOpen: () => void }) {
  const read = (limits ?? []).filter((l) => l.windows.length > 0);
  const unread = (limits ?? []).filter((l) => l.windows.length === 0);
  return (
    <StatCard label="Limits" onOpen={onOpen} openTitle="Open Usage (⌘4)" className="col-span-3 lg:col-span-1">
      {!limits ? (
        <span className="text-meta text-ink-3">Reading…</span>
      ) : read.length === 0 ? (
        <span className="text-meta text-ink-3">No tool has limit data on disk yet.</span>
      ) : (
        <div className="flex flex-wrap gap-x-5 gap-y-2">
          {read.map((l) => (
            <div key={l.title} className="flex min-w-0 flex-col gap-1.5">
              <span className="inline-flex items-center gap-1.5 text-meta text-ink-2">
                <VendorDot agent={agentKey(l.agent)} />
                {l.title}
              </span>
              <div className="flex gap-2">
                {l.windows.map((w) => (
                  <Ring
                    key={w.label}
                    label={`${l.title} ${w.label} limit`}
                    percent={w.percent}
                    value={`${w.percent}%`}
                    caption={w.label}
                    detail={w.reset}
                    level={w.level}
                    levelLabel={w.level_label}
                    dim={w.reset_since}
                  />
                ))}
              </div>
            </div>
          ))}
        </div>
      )}
      {unread.length > 0 && read.length > 0 && (
        <p className="mt-2 truncate text-fine text-ink-3" title={unread.map((l) => l.missing ?? l.title).join("\n")}>
          {unread.map((l) => l.title).join(", ")}: no local data
        </p>
      )}
    </StatCard>
  );
}

/** Today's tokens per agent: a thin bar in vendor colours and the two largest by name. */
function AgentSplit({ parts }: { parts: UsagePart[] }) {
  const total = parts.reduce((a, p) => a + p.tokens, 0);
  if (total === 0) return <span className="text-meta text-ink-3">None yet today</span>;
  const named = [...parts].sort((a, b) => b.tokens - a.tokens).slice(0, 3);
  return (
    <div className="flex flex-col gap-1.5">
      <div
        className="flex h-1.5 gap-[2px] overflow-hidden rounded-full"
        role="img"
        aria-label={parts.map((p) => `${p.label} ${p.value}`).join(", ")}
      >
        {parts.map((p) => (
          <div
            key={p.key}
            className="h-full"
            style={{ flexGrow: p.tokens, flexBasis: 0, minWidth: 2, background: vendorColor(agentKey(p.agent)) }}
          />
        ))}
      </div>
      <ul className="flex flex-col gap-0.5">
        {named.map((p) => (
          <li key={p.key} className="flex items-center gap-1.5 text-fine">
            <VendorDot agent={agentKey(p.agent)} />
            <span className="min-w-0 flex-1 truncate text-ink-3" title={p.label}>
              {p.label}
            </span>
            <span className="tnum shrink-0 font-mono text-ink-2">{p.value}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
