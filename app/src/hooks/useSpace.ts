import { useCallback, useEffect, useRef, useState } from "react";
import { onReclaimChanged, onReclaimMeasured, spaceOverview } from "../lib/ipc";
import type { SpacePayload } from "../types";

/**
 * Calls `reload` when Reclaim changed the disk (`reclaim://changed`: a clean, a restore,
 * an owner command, an auto clean) or a scan ended (`reclaim://measured`, also the
 * background one, so a payload that said `scanning` is replaced once it is done).
 */
export function useReclaimEvents(reload: () => void): void {
  useEffect(() => {
    const offs: (() => void)[] = [];
    let gone = false;
    for (const on of [onReclaimChanged, onReclaimMeasured]) {
      void on(reload).then((un) => {
        if (gone) un();
        else offs.push(un);
      });
    }
    return () => {
      gone = true;
      for (const off of offs) off();
    };
  }, [reload]);
}

/**
 * The Reclaim overview (`space_overview`): Rust keeps its scan for an hour, so mounting
 * this is cheap after the first measure. It reloads when Reclaim changes something (a
 * clean, a restore, an owner command) or a scan ends, and `reload(true)` measures again. A stale answer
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

  const again = useCallback(() => void reload(false), [reload]);
  useReclaimEvents(again);

  return { data, error, reload };
}
