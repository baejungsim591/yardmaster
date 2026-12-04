import { useCallback, useEffect, useRef, useState } from "react";
import { onReclaimChanged, spaceOverview } from "../lib/ipc";
import type { SpacePayload } from "../types";

/**
 * The Reclaim overview (`space_overview`): Rust keeps its scan for an hour, so mounting
 * this is cheap after the first measure. It reloads when Reclaim changes something (a
 * clean, a restore, an owner command) and `reload(true)` measures again. A stale answer
 * (an older request finishing after a newer one) is dropped.
 */
export function useSpace(): {
  data: SpacePayload | null;
  error: string | null;
  reload: (rescan: boolean) => Promise<void>;
} {
  const [data, setData] = useState<SpacePayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  const seq = useRef(0);

  const reload = useCallback((rescan: boolean) => {
    const mine = ++seq.current;
    return spaceOverview(rescan)
      .then((d) => {
        if (seq.current !== mine) return;
        setData(d);
        setError(null);
      })
      .catch((e: unknown) => {
        if (seq.current === mine) setError(String(e));
      });
  }, []);

  useEffect(() => {
    void reload(false);
  }, [reload]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void onReclaimChanged(() => void reload(false)).then((un) => {
      if (gone) un();
      else off = un;
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [reload]);

  return { data, error, reload };
}
