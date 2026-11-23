import { useEffect, useState } from "react";
import { getUsage, listSessions } from "../lib/ipc";
import type { UsagePayload, UsageShare } from "../types";
import { EmptyState } from "./EmptyState";
import { AgentTile } from "./icons";
import { SectionLabel, SkeletonRows } from "./ui";

/** Refresh at most this often while the tab is open. */
const REFRESH_MS = 60_000;
const TOP = 3;

/** A fresh scan when the popover is opened again after this long. */
const RESCAN_MS = 60_000;

/**
 * Today's usage, reloaded every minute while mounted (the popover shows it on open).
 * `get_usage` counts the sessions of the last scan, which only the dashboard used to
 * make, so this tab scans when it mounts and again when the popover is opened (its
 * window takes focus) after a minute or more; the minute ticks reuse that scan (it
 * reads every transcript, so it is not polled while the popover is hidden).
 */
function useToday(): { usage: UsagePayload | null; error: string | null } {
  const [usage, setUsage] = useState<UsagePayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    let scannedAt = 0;
    const load = (scan: boolean) =>
      (scan ? listSessions().then(() => void (scannedAt = Date.now())) : Promise.resolve())
        .then(() => getUsage({ days: 1 }))
        .then((u) => {
          if (alive) {
            setUsage(u);
            setError(null);
          }
        })
        .catch((e: unknown) => {
          if (alive) setError(String(e));
        });
    const onFocus = () => void load(Date.now() - scannedAt >= RESCAN_MS);
    void load(true);
    const t = setInterval(() => void load(false), REFRESH_MS);
    window.addEventListener("focus", onFocus);
    return () => {
      alive = false;
      clearInterval(t);
      window.removeEventListener("focus", onFocus);
    };
  }, []);
  return { usage, error };
}

/**
 * The popover's Tokens tab: today's total, the split per agent, and the top
 * projects and models. Tokens only. All numbers and labels come from Rust.
 */
export function TokensPanel() {
  const { usage, error } = useToday();
  if (error && !usage) return <EmptyState title="Usage unavailable" hint={error} />;
  if (!usage) return <SkeletonRows count={3} />;
  if (usage.agents.length === 0) {
    return <EmptyState title="No tokens today" hint="Use a coding agent and today's tokens show up here." />;
  }
  return (
    <div className="flex flex-col gap-1">
      <section aria-label="Tokens today">
        <SectionLabel trailing={<span className="text-fine text-ink-3">Today</span>}>Tokens</SectionLabel>
        <div className="px-2.5 pb-1">
          <p className="tnum text-title font-semibold text-ink">{usage.total}</p>
          {usage.summary && <p className="text-meta text-ink-3">{usage.summary}</p>}
        </div>
      </section>
      <Shares title="By agent" rows={usage.agents} icons />
      <Shares title="Projects" rows={usage.projects.slice(0, TOP)} />
      <Shares title="Models" rows={usage.models.slice(0, TOP)} />
    </div>
  );
}

function Shares({ title, rows, icons = false }: { title: string; rows: UsageShare[]; icons?: boolean }) {
  if (rows.length === 0) return null;
  return (
    <section aria-label={title}>
      <SectionLabel>{title}</SectionLabel>
      <ul className="flex flex-col gap-px">
        {rows.map((r) => (
          <li key={r.key} className="flex items-center gap-2.5 px-2.5 py-1">
            {icons && r.agent !== null && (
              <AgentTile agent={typeof r.agent === "string" ? r.agent : r.agent.other} label={r.label} />
            )}
            <span className="min-w-0 flex-1 truncate text-body text-ink" title={r.detail ?? r.label}>
              {r.label}
            </span>
            <span className="tnum text-meta text-ink-3">{r.percent}%</span>
            <span className="tnum w-14 text-right text-meta text-ink-2">{r.value}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
