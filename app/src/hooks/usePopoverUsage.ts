import { useEffect, useState } from "react";
import { getUsage, listSessions } from "../lib/ipc";
import type { UsagePayload } from "../types";

/** A fresh scan when the popover is opened again after this long (it reads every transcript). */
const RESCAN_MS = 60_000;

let cached: UsagePayload | null = null;
let scannedAt = 0;
let inflight: Promise<void> | null = null;
const listeners = new Set<(u: UsagePayload) => void>();

function read(): Promise<void> {
  if (inflight) return inflight;
  const rescan = cached !== null && Date.now() - scannedAt >= RESCAN_MS;
  if (cached !== null && !rescan) return Promise.resolve();
  const started = Date.now();
  inflight = (rescan ? listSessions().then(() => getUsage({ days: 7 })) : getUsage({ days: 7 }))
    .then((u) => {
      cached = u;
      scannedAt = started;
      for (const l of listeners) l(u);
    })
    .catch(() => undefined)
    .finally(() => {
      inflight = null;
    });
  return inflight;
}

/** Start the first read before the Now tab is shown (the popover window lives from launch). */
export function prefetchPopoverUsage(): void {
  void read();
}

/**
 * The week's tokens for the popover's Now tab, kept for the life of the popover window so
 * the figure is there whenever the tab mounts: the tab unmounts on every switch, and a
 * scan per mount showed "—" until it finished.
 *
 * The first read asks `get_usage` directly (it scans once when Rust has no sessions
 * cached); later reads rescan with `list_sessions` first, at most once a minute, when
 * the popover is opened. The last figures stay on screen while a read runs.
 */
export function usePopoverUsage(): UsagePayload | null {
  const [usage, setUsage] = useState<UsagePayload | null>(cached);
  useEffect(() => {
    listeners.add(setUsage);
    if (cached) setUsage(cached);
    void read();
    const onFocus = () => void read();
    window.addEventListener("focus", onFocus);
    return () => {
      listeners.delete(setUsage);
      window.removeEventListener("focus", onFocus);
    };
  }, []);
  return usage;
}
