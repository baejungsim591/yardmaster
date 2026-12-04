import { useEffect, useState } from "react";
import { Icon } from "../components/icons";
import { TokensReport, usageRequest, type AgentChoice, type Period } from "../components/TokensReport";
import { UsageLimits } from "../components/UsageLimits";
import { IconButton, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { getUsage } from "../lib/ipc";
import type { AppSettings, UsagePayload } from "../types";
import { ViewHeader } from "./ViewHeader";
import { Footnotes } from "./ReclaimAgents";

/**
 * Usage: each tool's plan limits (Limits, which do not depend on the period) and the
 * tokens agents used per day, agent, project, model, and session (Tokens, with its own
 * period and agent controls). Computed in Rust (`usage_view.rs`) from the sessions of
 * the window's one scan, so a rescan refreshes it. Token counts only: no prices.
 */
export function UsageView({ sessions, settings }: { sessions: SessionsState; settings: AppSettings }) {
  const { data, loading, error, refresh } = sessions;
  const [period, setPeriod] = useState<Period>("7");
  const [agent, setAgent] = useState<AgentChoice>("all");
  const [usage, setUsage] = useState<UsagePayload | null>(null);
  /** The request `usage` answers; while it differs from the controls, a new one is loading. */
  const [shownFor, setShownFor] = useState("");
  const wanted = `${period}:${agent}`;
  const [usageError, setUsageError] = useState<string | null>(null);
  // Rust orders the limits cards and bars and words them (used or left, reset style,
  // pace); when any of those settings change, ask again so a move or hide shows at once.
  const arrangement = [
    settings.limits_order.join(","),
    settings.limits_hidden.join(","),
    settings.limits_windows_order.join(","),
    settings.limits_windows_hidden.join(","),
    settings.limits_show,
    settings.reset_style,
    String(settings.show_pace),
  ].join("|");

  useEffect(() => {
    if (!data) return;
    let cancelled = false;
    getUsage(usageRequest(period, agent))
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
  }, [data, period, agent, arrangement]);

  return (
    <div className="flex h-full flex-col">
      <ViewHeader title="Usage" subtitle="Plan limits and the tokens your agents used, read from the files they keep on this machine.">
        <IconButton label="Scan again" onClick={refresh}>
          <span className={loading ? "shimmer" : ""}>
            <Icon.Refresh />
          </span>
        </IconButton>
      </ViewHeader>

      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {(error ?? usageError) && (
          <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error ?? usageError}</p>
        )}
        {!data || !usage ? (
          <SkeletonRows count={5} />
        ) : (
          <>
            <UsageLimits limits={usage.limits} settings={settings} />
            <TokensReport
              usage={usage}
              period={period}
              onPeriod={setPeriod}
              agent={agent}
              onAgent={setAgent}
              stale={shownFor !== wanted}
            />
            <Footnotes
              durationMs={data.duration_ms}
              lead="Token counts as the agents recorded them, kept by Yardmaster after a transcript is deleted; no prices."
              notes={data.notes}
            />
          </>
        )}
      </main>
    </div>
  );
}
