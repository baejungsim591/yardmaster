import { useEffect, useState, type ReactNode } from "react";
import { getUsage, listSessions } from "../lib/ipc";
import { useSpace } from "../hooks/useSpace";
import type { AgentsPayload, AppSettings, UsageLimits, UsageMeter, UsagePayload } from "../types";
import { nowLimits } from "./NowLimits";
import { MiniTokenChart, TokenSplit, todayParts, todayValue } from "./NowStats";
import { Meter } from "./ui";

/** A fresh scan when the popover is opened again after this long (it reads every transcript). */
const RESCAN_MS = 60_000;

/**
 * The week's tokens for the Now summary. `get_usage` reads the session cache that
 * `list_sessions` fills, and the popover has no scan of its own, so this scans when it
 * mounts and again when the popover is opened (its window takes focus) after a minute.
 */
function usePopoverUsage(): UsagePayload | null {
  const [usage, setUsage] = useState<UsagePayload | null>(null);
  useEffect(() => {
    let alive = true;
    let scannedAt = 0;
    const load = (scan: boolean) =>
      (scan
        ? listSessions().then(() => {
            scannedAt = Date.now();
          })
        : Promise.resolve()
      )
        .then(() => getUsage({ days: 7 }))
        .then((u) => {
          if (alive) setUsage(u);
        })
        .catch(() => undefined);
    const onFocus = () => void load(Date.now() - scannedAt >= RESCAN_MS);
    void load(true);
    window.addEventListener("focus", onFocus);
    return () => {
      alive = false;
      window.removeEventListener("focus", onFocus);
    };
  }, []);
  return usage;
}

/**
 * The window a summary shows for a tool: the one nearest its limit (the highest fill; a
 * window that reset since its reading counts last), so one line per tool says the most.
 */
function tightest(l: UsageLimits): UsageMeter | undefined {
  const rank = (w: UsageMeter) => (w.reset_since ? -1 : w.fill);
  return l.windows.reduce<UsageMeter | undefined>((best, w) => (!best || rank(w) > rank(best) ? w : best), undefined);
}

export type NowTarget = "limits" | "sessions" | "tokens" | "disk";

function Block({ title, onClick, children }: { title: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className="flex w-full min-w-0 flex-col gap-1.5 rounded-row px-2.5 py-2 text-left transition-colors duration-150 ease-out-quick hover:bg-wash"
    >
      {children}
    </button>
  );
}

/**
 * The popover's Now tab: agents, the limits of the tools shown on Now, tokens today, and
 * free disk space with what is safe to clean (from Reclaim), one block each. A block leads to the popover tab behind it
 * (the disk line to Disk). Every figure and label comes from Rust.
 */
export function NowPopover({
  agents,
  limits,
  settings,
  onTab,
}: {
  agents: AgentsPayload | null;
  limits: UsageLimits[] | null;
  settings: AppSettings;
  onTab: (tab: NowTarget) => void;
}) {
  const usage = usePopoverUsage();
  const { data: space } = useSpace();
  const disk = space?.disk ?? null;
  const running = agents?.rows.length ?? 0;
  const waiting = agents?.waiting ?? 0;
  const finished = agents?.ended.length ?? 0;
  const shown = nowLimits(limits, settings).filter((l) => l.windows.length > 0);
  return (
    <div className="flex flex-col pb-1">
      <Block title="Agent sessions" onClick={() => onTab("sessions")}>
        <span className="flex items-baseline gap-2">
          <span className="tnum font-mono text-figure font-semibold tracking-[-0.02em] text-ink">
            {agents ? running : "—"}
          </span>
          <span className="text-meta text-ink-3">running</span>
          {waiting > 0 && <span className="tnum text-meta text-accent-ink">· {waiting} waiting for you</span>}
          {finished > 0 && <span className="tnum text-meta text-ink-3">· {finished} finished</span>}
        </span>
      </Block>

      {shown.length > 0 && (
        <Block title="Plan limits per tool: every window in Limits" onClick={() => onTab("limits")}>
          <span className="flex items-baseline justify-between gap-2">
            <span className="text-meta text-ink-3">Limits</span>
            <span className="text-fine text-ink-3">Closest to its limit, per tool</span>
          </span>
          <div className="flex flex-col gap-2">
            {shown.map((l) => {
              const w = tightest(l);
              if (!w) return null;
              return (
                <Meter
                  key={l.title}
                  label={`${l.title.split(" · ")[0]} · ${w.label}`}
                  value={w.used}
                  percent={w.fill}
                  note={w.reset}
                  level={w.level}
                  levelLabel={w.level_label}
                  dim={w.reset_since}
                  marker={w.pace?.marker}
                />
              );
            })}
          </div>
        </Block>
      )}

      <Block title="Tokens your agents used" onClick={() => onTab("tokens")}>
        <span className="text-meta text-ink-3">Tokens today</span>
        <span className="tnum font-mono text-figure font-semibold tracking-[-0.02em] text-ink">{todayValue(usage)}</span>
        {usage && (
          <>
            <TokenSplit parts={todayParts(usage)} />
            {usage.bars.length > 1 && usage.chart_agents.length > 0 && (
              <div className="-mx-2.5">
                <MiniTokenChart usage={usage} height={48} />
              </div>
            )}
          </>
        )}
      </Block>

      <button
        type="button"
        title={disk ? `Free on ${disk.name}: open Disk` : "Free space and cleanup"}
        onClick={() => onTab("disk")}
        className="flex w-full items-baseline gap-2 rounded-row px-2.5 py-1.5 text-left text-meta transition-colors duration-150 ease-out-quick hover:bg-wash"
      >
        <span className="min-w-0 flex-1 truncate text-ink-3">{disk ? "Free space" : "Disk"}</span>
        <span className={`tnum font-mono ${disk?.low ? "text-accent-ink" : "text-ink"}`}>
          {disk ? disk.free : (space?.total_label ?? "—")}
        </span>
        {space && <span className="tnum shrink-0 text-ink-3">{`· ${space.safe_label} safe to clean`}</span>}
      </button>
    </div>
  );
}
