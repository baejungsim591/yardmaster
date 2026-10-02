import { useCallback, useEffect, useState } from "react";
import { listSessions } from "../lib/ipc";
import type { SessionsPayload } from "../types";

interface State {
  data: SessionsPayload | null;
  loading: boolean;
  error: string | null;
}

/**
 * Agent sessions as scanned by the Rust side (read-only). Scans once on mount and on
 * `refresh`; the scan reads every transcript, so it is not polled.
 */
export function useSessions() {
  const [state, setState] = useState<State>({ data: null, loading: true, error: null });

  const refresh = useCallback(() => {
    setState((s) => ({ ...s, loading: true, error: null }));
    listSessions()
      .then((data) => setState({ data, loading: false, error: null }))
      .catch((e: unknown) => setState((s) => ({ ...s, loading: false, error: String(e) })));
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  return { ...state, refresh };
}

export type SessionsState = ReturnType<typeof useSessions>;
