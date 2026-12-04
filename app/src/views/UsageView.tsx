import { useEffect, useState } from "react";
import { EmptyState } from "../components/EmptyState";
import { Icon } from "../components/icons";
import { CardMenu, HiddenDrawer, SortableCards, limitKey, useLimitsLayout } from "../components/LimitsOrder";
import { BarChart, IconButton, Ring, SectionLabel, Segmented, SkeletonRows, VendorDot, vendorColor } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { getUsage } from "../lib/ipc";
import type { Agent, AppSettings, UsageLimits, UsagePart, UsagePayload, UsageRequest, UsageShare } from "../types";
import { ViewHeader } from "./ViewHeader";
import { Footnotes } from "./ReclaimAgents";

type Period = "1" | "7" | "30" | "0";
type AgentChoice = "all" | NonNullable<UsageRequest["agent"]>;
type Split = "agent" | "kind";

const SPLITS: { value: Split; label: string; title: string }[] = [
  { value: "agent", label: "Agent", title: "Colour each bar by the agent that used the tokens" },
  { value: "kind", label: "Kind", title: "Input and output apart from cache reads and writes" },
];

const KIND_COLOR: Record<string, string> = { fresh: "var(--series-1)", cache: "var(--series-2)" };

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
  { value: "opencode", label: "OpenCode" },
  { value: "antigravity", label: "Antigravity" },
  { value: "pi", label: "Pi" },
  { value: "qwen-code", label: "Qwen Code" },
  { value: "kimi-code", label: "Kimi Code" },
];

/**
 * Tokens agents used, per day, agent, project, model, and session, plus each tool's last
 * reported plan limits (a tool that keeps none on disk says so). Computed in Rust (`usage_view.rs`) from the sessions of the
 * window's one scan, so a rescan refreshes it. Token counts only: no prices.
 */
export function UsageView({ sessions, settings }: { sessions: SessionsState; settings: AppSettings }) {
  const { data, loading, error, refresh } = sessions;
  const [period, setPeriod] = useState<Period>("7");
  const [agent, setAgent] = useState<AgentChoice>("all");
  const [split, setSplit] = useState<Split>("agent");
  const [usage, setUsage] = useState<UsagePayload | null>(null);
  /** The request `usage` answers; while it differs from the controls, a new one is loading. */
  const [shownFor, setShownFor] = useState("");
  const wanted = `${period}:${agent}`;
  const layout = useLimitsLayout(usage?.limits ?? null, settings);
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
            {usage.limits.length > 0 && (
              <div className="mx-1 mt-1 mb-2">
                <SortableCards
                  className="grid gap-2 md:grid-cols-2 xl:grid-cols-3"
                  items={layout.shown.map((l) => ({ key: limitKey(l), node: <Limits limits={l} /> }))}
                  onReorder={layout.reorder}
                  onHide={layout.hide}
                />
                <HiddenDrawer hidden={layout.hidden} onShow={layout.show} />
                {layout.error && <p className="px-2.5 text-fine text-danger">{layout.error}</p>}
              </div>
            )}
            <Totals usage={usage} />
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
                  <Chart usage={usage} split={usage.chart_agents.length > 1 ? split : "kind"} onSplit={setSplit} />
                )}
                <div className="grid gap-x-4 lg:grid-cols-2">
                  {usage.agents.length > 1 && (
                    <div>
                      <SectionLabel>By agent</SectionLabel>
                      <Shares rows={usage.agents} />
                    </div>
                  )}
                  <div>
                    <SectionLabel>Projects</SectionLabel>
                    <Shares rows={usage.projects} />
                  </div>
                  <div>
                    <SectionLabel>Models</SectionLabel>
                    <Shares rows={usage.models} />
                  </div>
                  {usage.providers.length > 0 && (
                    <div>
                      <SectionLabel>Providers</SectionLabel>
                      <Shares rows={usage.providers} />
                    </div>
                  )}
                  <div>
                    <SectionLabel>Largest sessions</SectionLabel>
                    <Shares rows={usage.sessions} />
                  </div>
                </div>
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
        {usage.untracked.map((line) => (
          <div key={line} className="text-meta text-ink-3">
            {line}
          </div>
        ))}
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

/** The agent id a colour is looked up by; agents without their own colour get the neutral. */
function agentKey(agent: Agent | null): string {
  return typeof agent === "string" ? agent : "other";
}

/**
 * Per-day (or per-month) bars, stacked by agent in vendor colours or by kind (input +
 * output under cache). The split control shows only when more than one agent used tokens.
 */
function Chart({ usage, split, onSplit }: { usage: UsagePayload; split: Split; onSplit: (next: Split) => void }) {
  const legend = split === "agent" ? usage.chart_agents : usage.chart_kinds;
  const series = legend.map((p) => ({
    key: p.key,
    label: p.label,
    color: split === "agent" ? vendorColor(agentKey(p.agent)) : (KIND_COLOR[p.key] ?? "var(--ink-3)"),
  }));
  return (
    <>
      <SectionLabel
        trailing={
          usage.chart_agents.length > 1 && <Segmented label="Split bars by" value={split} options={SPLITS} onChange={onSplit} />
        }
      >
        {usage.chart_title}
      </SectionLabel>
      <BarChart
        label={`Tokens ${usage.chart_title.toLowerCase()}, by ${split}`}
        series={series}
        bars={usage.bars.map((b) => {
          const parts = split === "agent" ? b.agents : b.kinds;
          const part = (key: string): UsagePart | undefined => parts.find((p) => p.key === key);
          return {
            key: `${b.label}${b.sub}`,
            label: b.label,
            sub: b.sub,
            title: b.title,
            values: legend.map((l) => part(l.key)?.tokens ?? 0),
            valueLabels: legend.map((l) => part(l.key)?.value ?? "—"),
            value: b.value,
            current: b.current,
          };
        })}
      />
    </>
  );
}

function Limits({ limits }: { limits: UsageLimits }) {
  const agent = typeof limits.agent === "string" ? limits.agent : "other";
  return (
    <section className="rounded-row bg-wash px-3 py-2.5">
      <div className="flex items-center gap-2">
        <VendorDot agent={agent} />
        <span className="text-ui font-medium text-ink">{limits.title}</span>
        <span className="ml-auto text-fine text-ink-3">{limits.as_of}</span>
        <CardMenu title={limits.title} />
      </div>
      {limits.missing && <p className="mt-1 text-meta text-ink-3">{limits.missing}</p>}
      {limits.windows.length > 0 && (
        <div className="mt-2.5 flex flex-wrap gap-x-4 gap-y-3">
          {limits.windows.map((w) => (
            <Ring
              key={w.label}
              label={`${limits.title} ${w.label} limit`}
              percent={w.fill}
              value={`${w.fill}%`}
              caption={w.label}
              detail={w.reset}
              level={w.level}
              levelLabel={w.level_label}
              dim={w.reset_since}
            />
          ))}
        </div>
      )}
      {limits.stale && <p className="mt-2 text-fine text-ink-3">{limits.stale}</p>}
    </section>
  );
}

function Shares({ rows }: { rows: UsageShare[] }) {
  return (
    <ul className="flex flex-col gap-px">
      {rows.map((r) => (
        <li
          key={r.key}
          className="grid grid-cols-[minmax(0,1fr)_120px_64px_80px] items-center gap-3 rounded-row px-2.5 py-1.5 hover:bg-wash lg:grid-cols-[minmax(0,1fr)_56px_56px_84px] lg:gap-2.5 xl:grid-cols-[minmax(0,1fr)_96px_64px_80px]"
        >
          <div className="flex min-w-0 items-center gap-2">
            {r.agent !== null && <VendorDot agent={agentKey(r.agent)} />}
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
          </div>
          <ShareBar row={r} />
          <span className="tnum text-right font-mono text-meta text-ink-2">{r.value}</span>
          <span className="truncate text-right text-meta text-ink-3">{r.note}</span>
        </li>
      ))}
    </ul>
  );
}

/** The row's share of the period on a track, split by agent in vendor colours. */
function ShareBar({ row }: { row: UsageShare }) {
  const split = row.parts.length > 1 ? ` (${row.parts.map((p) => `${p.label} ${p.value}`).join(", ")})` : "";
  return (
    <div className="h-1.5 overflow-hidden rounded-full bg-track" title={`${row.percent}% of the period${split}`}>
      <div className="flex h-full gap-[2px]" style={{ width: `${Math.max(row.percent, 1)}%` }}>
        {row.parts.length === 0 ? (
          <div className="h-full flex-1 bg-series-1" />
        ) : (
          row.parts.map((p) => (
            <div key={p.key} className="h-full" style={{ flexGrow: p.tokens, flexBasis: 0, minWidth: 2, background: vendorColor(agentKey(p.agent)) }} />
          ))
        )}
      </div>
    </div>
  );
}
