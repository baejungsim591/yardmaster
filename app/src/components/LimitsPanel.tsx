import { useEffect, useState } from "react";
import { refreshClaudeLimits } from "../lib/ipc";
import type { UsageLimits } from "../types";
import { AgentTile } from "./icons";
import { StatusLineSetup } from "./StatusLineSetup";
import { Button, Meter, SectionLabel, SkeletonRows } from "./ui";

/** `just now`, `2m ago`, `3h ago`, `39d ago`. */
function ago(atMs: number, nowMs: number): string {
  const s = Math.max(0, Math.round((nowMs - atMs) / 1000));
  if (s < 60) return "just now";
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ago`;
  const h = Math.floor(m / 60);
  if (h < 48) return `${h}h ago`;
  return `${Math.floor(h / 24)}d ago`;
}

/** The current time, refreshed every 30 s for the "Updated …" lines. */
function useNow(): number {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(t);
  }, []);
  return now;
}

/**
 * The popover's Limits tab: one block per tool, a thin meter per window in the
 * Claude manner ("5-hour limit · 13% · Resets 16:00"), and how old the reading is.
 * A tool without a reading says so and why; it never shows a made-up 0 %. Rows come
 * from Rust (`usage_view::live_limits`); this only renders them.
 */
export function LimitsPanel({ limits }: { limits: UsageLimits[] | null }) {
  const now = useNow();
  if (!limits) return <SkeletonRows count={3} />;
  return (
    <div className="flex flex-col gap-1">
      {limits.map((l) => (
        <ToolLimits key={typeof l.agent === "string" ? l.agent : l.agent.other} limits={l} now={now} />
      ))}
    </div>
  );
}

function ToolLimits({ limits, now }: { limits: UsageLimits; now: number }) {
  const agent = typeof limits.agent === "string" ? limits.agent : limits.agent.other;
  const noReading = limits.at_ms === null && limits.windows.length === 0;
  const fetch = limits.fetch;
  const [error, setError] = useState<string | null>(null);
  const refresh = () => {
    setError(null);
    refreshClaudeLimits().catch((e: unknown) => setError(String(e)));
  };
  const via =
    limits.source !== null && limits.at_ms !== null ? `via ${limits.source} · updated ${ago(limits.at_ms, now)}` : null;
  return (
    <section aria-label={`${limits.title} limits`}>
      <SectionLabel
        trailing={
          fetch ? (
            <Button size="sm" onClick={refresh} disabled={fetch.refreshing}>
              {fetch.refreshing ? "Refreshing…" : fetch.needs_click ? "Read sign-in" : "Refresh"}
            </Button>
          ) : limits.at_ms !== null ? (
            <span className="tnum text-fine text-ink-3" title={limits.as_of}>
              Updated {ago(limits.at_ms, now)}
            </span>
          ) : (
            <span className="text-fine text-ink-3">No local data</span>
          )
        }
      >
        <span className="inline-flex items-center gap-1.5">
          <AgentTile agent={agent} label={limits.title} />
          {limits.title}
        </span>
      </SectionLabel>
      <div className="flex flex-col gap-2.5 px-2.5 pt-0.5 pb-1.5">
        {via && (
          <p className="tnum text-fine text-ink-3" title={limits.as_of}>
            {via}
          </p>
        )}
        {fetch?.needs_click && (
          <p className="text-meta leading-snug text-ink-3 [text-wrap:pretty]">
            Yardmaster reads Claude Code&rsquo;s sign-in from the Keychain only when you click. macOS may ask once.
          </p>
        )}
        {limits.detail && <p className="text-meta leading-snug text-ink-3 [text-wrap:pretty]">{limits.detail}</p>}
        {(fetch?.error ?? error) && (
          <p className="text-meta leading-snug text-danger [text-wrap:pretty]">{fetch?.error ?? error}</p>
        )}
        {limits.missing && <p className="text-meta leading-snug text-ink-3 [text-wrap:pretty]">{limits.missing}</p>}
        {noReading && agent === "claude-code" && (!fetch || fetch.source === "off") && <StatusLineSetup withCopy />}
        {limits.windows.map((w) => (
          <div key={w.label} className="flex flex-col gap-1">
            <Meter
              label={`${w.label} limit`}
              value={`${w.fill}%`}
              percent={w.fill}
              note={w.reset}
              level={w.level}
              levelLabel={w.level_label}
              dim={w.reset_since}
            />
            {w.pace && (
              <p className={`text-fine ${w.pace.deficit ? "text-level-warn" : "text-ink-3"}`}>
                {w.pace.label} · {w.pace.detail}
              </p>
            )}
          </div>
        ))}
        {limits.stale && <p className="text-fine text-ink-3">{limits.stale}</p>}
      </div>
    </section>
  );
}
