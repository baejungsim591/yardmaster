import { useCallback, useEffect, useRef, useState } from "react";
import { Button, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { onReclaimChanged, spaceOverview } from "../lib/ipc";
import type { ReclaimFocus, SpacePayload } from "../types";
import { ReclaimAgents } from "./ReclaimAgents";
import { ReclaimList } from "./ReclaimList";
import { ReclaimOverview } from "./ReclaimOverview";
import { ReclaimTarget } from "./ReclaimTarget";
import { ReclaimTrash } from "./ReclaimTrash";

// Other views import Footnotes from here; it lives with the agent data page.

export type ReclaimPage =
  | { kind: "overview" }
  | { kind: "agents" }
  | { kind: "trash" }
  | { kind: "target"; id: string };

/**
 * Reclaim: a list of what takes disk space on the left, the chosen page on the right.
 * The shell loads the space payload once, keeps it while pages change, and hands
 * `reload` to the pages; every size and sentence comes from Rust.
 */
export function ReclaimView({ sessions, focus = null }: { sessions: SessionsState; focus?: ReclaimFocus | null }) {
  const [space, setSpace] = useState<SpacePayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [page, setPage] = useState<ReclaimPage>({ kind: "overview" });

  // A notification's click asks for a page: a target's (checked in Rust), or the overview.
  useEffect(() => {
    if (focus) setPage(focus.target ? { kind: "target", id: focus.target } : { kind: "overview" });
  }, [focus]);

  // Only the newest request may set state.
  const seq = useRef(0);

  const reload = useCallback((rescan: boolean) => {
    const mine = ++seq.current;
    setBusy(true);
    spaceOverview(rescan)
      .then((p) => {
        if (seq.current !== mine) return;
        setSpace(p);
        setError(null);
      })
      .catch((err: unknown) => {
        if (seq.current === mine) setError(String(err));
      })
      .finally(() => {
        if (seq.current === mine) setBusy(false);
      });
  }, []);

  useEffect(() => {
    reload(false);
  }, [reload]);

  // An auto clean moved things in the background; Rust already dropped its cache.
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void onReclaimChanged(() => reload(false)).then((un) => {
      if (gone) un();
      else off = un;
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [reload]);

  if (!space) {
    return (
      <div className="flex h-full min-h-0">
        <div className="w-[220px] shrink-0 border-r border-line px-2 pt-3">
          <SkeletonRows count={8} />
        </div>
        <div className="min-w-0 flex-1 px-5 pt-4">
          {error ? (
            <div className="flex items-center gap-2">
              <p className="text-meta text-danger">{error}</p>
              <Button onClick={() => reload(false)}>Retry</Button>
            </div>
          ) : (
            <>
              <p className="text-meta text-ink-3">Measuring dev data on this disk…</p>
              <SkeletonRows count={6} />
            </>
          )}
        </div>
      </div>
    );
  }

  const back = () => setPage({ kind: "overview" });
  return (
    <div className="flex h-full min-h-0">
      <ReclaimList space={space} sessions={sessions} page={page} onPage={setPage} />
      <div className="flex min-w-0 flex-1 flex-col">
        {error && (
          <div className="flex items-center gap-2 px-5 pt-3">
            <p className="text-meta text-danger">{error}</p>
            <Button onClick={() => reload(false)}>Retry</Button>
          </div>
        )}
        {page.kind === "overview" && (
          <ReclaimOverview space={space} busy={busy || space.scanning} reload={reload} onPage={setPage} />
        )}
        {page.kind === "agents" && <ReclaimAgents sessions={sessions} />}
        {page.kind === "trash" && <ReclaimTrash space={space} reload={reload} />}
        {page.kind === "target" && (
          <main className="scroll min-h-0 flex-1 overflow-y-auto">
            <ReclaimTarget key={page.id} id={page.id} onBack={back} onChanged={() => reload(false)} />
          </main>
        )}
      </div>
    </div>
  );
}
