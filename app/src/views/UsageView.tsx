import { useEffect, useState } from "react";
import { EmptyState } from "../components/EmptyState";
import { Icon } from "../components/icons";
import { IconButton, SectionLabel, Segmented, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { getUsage } from "../lib/ipc";
import type { UsageBar, UsageLimits, UsagePayload, UsageRequest, UsageShare } from "../types";
import { ViewHeader } from "./ViewHeader";
import { Footnotes } from "./ReclaimView";

type Period = "1" | "7" | "30" | "0";
type AgentChoice = "all" | "claude-code" | "codex" | "gemini-cli" | "open-code";

const PERIODS: { value: Period; label: string; title: string }[] = [
  { value: "1", label: "Today", title: "Since midnight" },
  { value: "7", label: "7 d", title: "Today and the six days before" },
  { value: "30", label: "30 d", title: "Today and the 29 days before" },
  { value: "0", label: "All", title: "Everything the agents still keep on disk" },
];

const AGENTS: { value: AgentChoice; label: string }[] = [
  { value: "all", label: "All agents" },
  { value: "claude-code", label: "Claude Code" },
  { value: "codex", label: "Codex" },
  { value: "gemini-cli", label: "Gemini CLI" },
  { value: "open-code", label: "OpenCode" },
];

/**
 * Tokens agents used, per day, agent, project, model, and session, plus each tool's last
 * reported plan limits (a tool that keeps none on disk says so). Computed in Rust (`usage_view.rs`) from the sessions of the
 * window's one scan, so a rescan refreshes it. Token counts only: no prices.
 */
export function UsageView({ sessions }: { sessions: SessionsState }) {
  const { data, loading, error, refresh } = sessions;
  const [period, setPeriod] = useState<Period>("7");
  const [agent, setAgent] = useState<AgentChoice>("all");
  const [usage, setUsage] = useState<UsagePayload | null>(null);
  /** The request `usage` answers; while it differs from the controls, a new one is loading. */
  const [shownFor, setShownFor] = useState("");
  const wanted = `${period}:${agent}`;
  const [usageError, setUsageError] = useState<string | null>(null);

  useEffect(() => {
    if (!data) return;
    let cancelled = false;
    const request: UsageRequest = { days: Number(period), ...(agent === "all" ? {} : { agent }) };
    getUsage(request)
      .then((u) => {
        if (cancelled) return;
        setUsage(u);
        setShownFor(`${period}:${agent}`);
        setUsageError(null);
      })
      .catch((err: unknown) => {
        if (!cancelled) setUsageError(String(err));
      });
    return () => {
      cancelled = true;
    };
  }, [data, period, agent]);

  return (
    <div className="flex h-full flex-col">
      <ViewHeader title="Usage" subtitle="Tokens your agents used, read from the files they keep on this machine.">
        <IconButton label="Scan again" onClick={refresh}>
          <span className={loading ? "shimmer" : ""}>
            <Icon.Refresh />
          </span>
        </IconButton>
      </ViewHeader>

      <div className="flex flex-wrap items-center gap-2 px-5 pb-2">
        <Segmented label="Period" value={period} options={PERIODS} onChange={setPeriod} />
        <Segmented label="Agent" value={agent} options={AGENTS} onChange={setAgent} />
      </div>

      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {(error ?? usageError) && (
          <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error ?? usageError}</p>
        )}
        {!data || !usage ? (
          <SkeletonRows count={5} />
        ) : (
          <div className={`transition-opacity duration-150 ${shownFor === wanted ? "" : "opacity-60"}`}>
            <Totals usage={usage} />
            {usage.limits.length > 0 && (
              <div className="mx-1 mt-3 grid gap-2 lg:grid-cols-2">
                {usage.limits.map((l) => (
                  <Limits key={l.title} limits={l} />
                ))}
              </div>
            )}
            {usage.agents.length === 0 ? (
              <div className="h-48">
                <EmptyState
                  title="No token use in this period"
                  hint="Agents record tokens in their session files; pick a longer period or another agent."
                />
              </div>
            ) : (
              <>
                {usage.bars.length > 0 && (
                  <>
                    <SectionLabel>{usage.chart_title}</SectionLabel>
                    <Bars bars={usage.bars} />
                  </>
                )}
                {usage.agents.length > 1 && (
                  <>
                    <SectionLabel>By agent</SectionLabel>
                    <Shares rows={usage.agents} />
                  </>
                )}
                <SectionLabel>Projects</SectionLabel>
                <Shares rows={usage.projects} />
                <SectionLabel>Models</SectionLabel>
                <Shares rows={usage.models} />
                <SectionLabel>Largest sessions</SectionLabel>
                <Shares rows={usage.sessions} />
              </>
            )}
            <Footnotes
              durationMs={data.duration_ms}
              lead="Token counts as the agents recorded them; no prices."
              notes={data.notes}
            />
          </div>
        )}
      </main>
    </div>
  );
}

function Totals({ usage }: { usage: UsagePayload }) {
  return (
    <section className="flex flex-wrap items-end gap-x-6 gap-y-2 px-2.5 pt-2 pb-1">
      <div className="min-w-0">
        <div className="tnum font-mono text-port font-semibold tracking-[-0.02em] text-ink">{usage.total}</div>
        <div className="text-meta text-ink-3">{usage.summary}</div>
      </div>
      <dl className="flex flex-wrap gap-x-5 gap-y-1 pb-0.5">
        {usage.split.map((s) => (
          <div key={s.label} title={s.title}>
            <dt className="text-fine text-ink-3">{s.label}</dt>
            <dd className="tnum font-mono text-meta text-ink-2">{s.value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** Labels under every bar up to this many; beyond it only every fifth, ending today. */
const LABEL_ALL = 12;

function Bars({ bars }: { bars: UsageBar[] }) {
  const dense = bars.length > LABEL_ALL;
  return (
    <div className="px-2.5 pt-1">
      <div className="flex h-28 items-end gap-1" role="list">
        {bars.map((b) => (
          <div key={`${b.label}${b.sub}`} role="listitem" title={b.title} className="flex h-full min-w-0 flex-1 flex-col justify-end">
            {!dense && <span className="tnum mb-0.5 truncate text-center font-mono text-fine text-ink-3">{b.value}</span>}
            <div
              className={`w-full rounded-t-[3px] ${b.current ? "bg-accent" : "bg-accent/55"} ${b.percent === 0 ? "opacity-0" : ""}`}
              style={{ height: `${Math.max(b.percent, 2)}%` }}
            />
          </div>
        ))}
      </div>
      <div className="flex gap-1 border-t border-line pt-1">
        {bars.map((b, i) => {
          const shown = !dense || (bars.length - 1 - i) % 5 === 0;
          // Dense labels sit under every fifth bar and may spill into the empty
          // neighbours, so they are not truncated to one narrow column.
          return (
            <span key={`${b.label}${b.sub}`} className="relative h-4 min-w-0 flex-1">
              {shown && (
                <span
                  className={`absolute left-1/2 -translate-x-1/2 whitespace-nowrap text-fine ${b.current ? "font-medium text-ink-2" : "text-ink-3"}`}
                >
                  {dense ? b.sub : b.label}
                </span>
              )}
            </span>
          );
        })}
      </div>
    </div>
  );
}

function Limits({ limits }: { limits: UsageLimits }) {
  return (
    <section className="rounded-control bg-wash px-2.5 py-2">
      <div className="flex items-baseline gap-2">
        <span className="text-ui font-medium text-ink">{limits.title}</span>
        <span className="text-fine text-ink-3">{limits.as_of}</span>
      </div>
      {limits.missing && <p className="mt-1 text-meta text-ink-3">{limits.missing}</p>}
      {limits.windows.length > 0 && (
      <ul className="mt-1.5 flex flex-col gap-1">
        {limits.windows.map((w) => (
          <li key={w.label} className="grid grid-cols-[56px_minmax(0,1fr)_64px_112px] items-center gap-3">
            <span className="text-meta text-ink-2">{w.label}</span>
            <div className="h-1.5 overflow-hidden rounded-full bg-wash-2" title={w.reset_since ? "This window has reset since the last snapshot and is unused" : w.used}>
              <div
                className={`h-full rounded-full ${w.reset_since ? "bg-ink-3/40" : "bg-accent/70"}`}
                style={{ width: `${Math.max(w.percent, 1)}%` }}
              />
            </div>
            <span className={`tnum text-right font-mono text-meta ${w.reset_since ? "text-ink-3" : "text-ink-2"}`}>
              {w.used}
            </span>
            <span className="truncate text-meta text-ink-3">{w.reset}</span>
          </li>
        ))}
      </ul>
      )}
      {limits.stale && <p className="mt-1 text-fine text-ink-3">{limits.stale}</p>}
    </section>
  );
}

function Shares({ rows }: { rows: UsageShare[] }) {
  return (
    <ul className="flex flex-col gap-px">
      {rows.map((r) => (
        <li key={r.key} className="grid grid-cols-[minmax(0,1fr)_120px_64px_88px] items-center gap-3 rounded-row px-2.5 py-1.5 hover:bg-wash">
          <div className="min-w-0">
            <div className="truncate text-title font-title text-ink" title={r.label}>
              {r.label}
            </div>
            {r.detail && (
              <div className="truncate text-meta text-ink-3" title={r.detail}>
                {r.detail}
              </div>
            )}
          </div>
          <div className="h-1.5 overflow-hidden rounded-full bg-wash-2" title={`${r.percent}% of the period`}>
            <div className="h-full rounded-full bg-accent/70" style={{ width: `${Math.max(r.percent, 1)}%` }} />
          </div>
          <span className="tnum text-right font-mono text-meta text-ink-2">{r.value}</span>
          <span className="truncate text-right text-meta text-ink-3">{r.note}</span>
        </li>
      ))}
    </ul>
  );
}
