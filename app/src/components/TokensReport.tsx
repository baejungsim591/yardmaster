import { useState } from "react";
import { EmptyState } from "./EmptyState";
import { BarChart, SectionLabel, Segmented, VendorDot, vendorColor } from "./ui";
import type { Agent, UsagePart, UsagePayload, UsageRequest, UsageShare } from "../types";

export type Period = "1" | "7" | "30" | "0";
export type AgentChoice = "all" | NonNullable<UsageRequest["agent"]>;
type Split = "agent" | "kind";

const SPLITS: { value: Split; label: string; title: string }[] = [
  { value: "agent", label: "Agent", title: "Colour each bar by the agent that used the tokens" },
  { value: "kind", label: "Kind", title: "Input and output apart from cache reads and writes" },
];

const KIND_COLOR: Record<string, string> = { fresh: "var(--series-1)", cache: "var(--series-2)" };

export const PERIODS: { value: Period; label: string; title: string }[] = [
  { value: "1", label: "Today", title: "Since midnight" },
  { value: "7", label: "7 d", title: "Today and the six days before" },
  { value: "30", label: "30 d", title: "Today and the 29 days before" },
  { value: "0", label: "All", title: "Everything the agents still keep on disk" },
];

export const AGENTS: { value: AgentChoice; label: string }[] = [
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

/** The request a period and agent choice stand for. */
export function usageRequest(period: Period, agent: AgentChoice): UsageRequest {
  return { days: Number(period), ...(agent === "all" ? {} : { agent }) };
}

/**
 * Tokens the agents used over a period: the period and agent controls, the total and its
 * split, the per-day bars, and the agent, project, model, and session lists. Every
 * number and label comes from Rust (`usage_view.rs`); this only lays them out.
 */
export function TokensReport({
  usage,
  period,
  onPeriod,
  agent,
  onAgent,
  stale,
}: {
  usage: UsagePayload;
  period: Period;
  onPeriod: (p: Period) => void;
  agent: AgentChoice;
  onAgent: (a: AgentChoice) => void;
  /** True while a newer request loads: the numbers dim. */
  stale: boolean;
}) {
  const [split, setSplit] = useState<Split>("agent");
  return (
    <section aria-label="Tokens" className="mx-1">
      <SectionLabel
        trailing={
          <span className="flex items-center gap-2">
            <Segmented size="sm" label="Period" value={period} options={PERIODS} onChange={onPeriod} />
            <Segmented size="sm" label="Agent" value={agent} options={AGENTS} onChange={onAgent} />
          </span>
        }
      >
        Tokens
      </SectionLabel>
      <div className={`transition-opacity duration-150 ${stale ? "opacity-60" : ""}`}>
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
      </div>
    </section>
  );
}

export function Totals({ usage, compact = false }: { usage: UsagePayload; compact?: boolean }) {
  return (
    <section className="flex flex-wrap items-end gap-x-5 gap-y-2 px-2.5 pt-2 pb-1">
      <div className="min-w-0">
        <div
          className={`tnum font-mono font-semibold tracking-[-0.02em] text-ink ${compact ? "text-title" : "text-port"}`}
        >
          {usage.total}
        </div>
        <div className="text-meta text-ink-3">{usage.summary}</div>
        {usage.untracked.map((line) => (
          <div key={line} className="text-meta text-ink-3">
            {line}
          </div>
        ))}
      </div>
      <dl className={`flex flex-wrap gap-y-1 pb-0.5 ${compact ? "gap-x-4" : "gap-x-5"}`}>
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
export function agentKey(agent: Agent | null): string {
  return typeof agent === "string" ? agent : "other";
}

/**
 * Per-day (or per-month) bars, stacked by agent in vendor colours or by kind (input +
 * output under cache). The split control shows only when more than one agent used tokens.
 */
export function Chart({
  usage,
  split,
  onSplit,
  height,
  compact = false,
}: {
  usage: UsagePayload;
  split: Split;
  onSplit: (next: Split) => void;
  height?: number;
  /** The popover's form: no section label, the split switch on its own right-aligned line. */
  compact?: boolean;
}) {
  const legend = split === "agent" ? usage.chart_agents : usage.chart_kinds;
  const series = legend.map((p) => ({
    key: p.key,
    label: p.label,
    color: split === "agent" ? vendorColor(agentKey(p.agent)) : (KIND_COLOR[p.key] ?? "var(--ink-3)"),
  }));
  const switcher = usage.chart_agents.length > 1 && (
    <Segmented size={compact ? "sm" : "md"} label="Split bars by" value={split} options={SPLITS} onChange={onSplit} />
  );
  return (
    <>
      {compact ? (
        <div className="flex items-center justify-between gap-2 px-2.5 pt-1">
          <span className="text-fine text-ink-3">{usage.chart_title}</span>
          {switcher}
        </div>
      ) : (
        <SectionLabel trailing={switcher}>{usage.chart_title}</SectionLabel>
      )}
      <BarChart
        {...(height === undefined ? {} : { height })}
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
export function ShareBar({ row }: { row: UsageShare }) {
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

/** One row of the popover's distribution lists: dot, label, a narrow bar, value, percent. */
export function CompactShareRow({ row }: { row: UsageShare }) {
  return (
    <li className="grid grid-cols-[minmax(0,1fr)_44px_auto_32px] items-center gap-2 rounded-row px-2.5 py-1 hover:bg-wash">
      <div className="flex min-w-0 items-center gap-2">
        {row.agent !== null && <VendorDot agent={agentKey(row.agent)} />}
        <span className="truncate text-body text-ink" title={row.detail ? `${row.label}\n${row.detail}` : row.label}>
          {row.label}
        </span>
      </div>
      <ShareBar row={row} />
      <span className="tnum text-right font-mono text-meta text-ink-2">{row.value}</span>
      <span className="tnum text-right text-meta text-ink-3">{row.percent}%</span>
    </li>
  );
}
