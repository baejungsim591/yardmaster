import { useCallback, useEffect, useRef, useState } from "react";
import { Button, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { useReclaimEvents } from "../hooks/useSpace";
import { useT } from "../i18n";
import { spaceOverview } from "../lib/ipc";
import type { ReclaimFocus, SpacePayload } from "../types";
import { ReclaimAgents } from "./ReclaimAgents";
import { ReclaimGroup } from "./ReclaimGroup";
import { ReclaimList } from "./ReclaimList";
import { ReclaimOverview } from "./ReclaimOverview";
import { ReclaimTarget } from "./ReclaimTarget";
import { ReclaimTrash } from "./ReclaimTrash";

// Other views import Footnotes from here; it lives with the agent data page.

export type ReclaimPage =
  | { kind: "overview" }
  | { kind: "agents" }
  | { kind: "trash" }
  | { kind: "group"; id: string; clean?: boolean }
  | { kind: "target"; id: string };

/**
 * Reclaim: a list of what takes disk space on the left, the chosen page on the right.
 * The shell loads the space payload once, keeps it while pages change, and hands
 * `reload` to the pages; every size and sentence comes from Rust.
 */
export function ReclaimView({ sessions, focus = null }: { sessions: SessionsState; focus?: ReclaimFocus | null }) {
  const { t } = useT();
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

  // `busy` is a Measure again the user asked for; a plain reload is quick (Rust keeps
  // the scan) and must not flash "Measuring…". A scan running anyway shows through
  // `space.scanning`, and its end reloads through `useReclaimEvents`.
  const reload = useCallback((rescan: boolean) => {
    const mine = ++seq.current;
    setBusy(rescan);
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

  // Something moved in the background (Rust already dropped its cache), or a scan
  // ended: without this a payload that said `scanning` would stay "Measuring…".
  const again = useCallback(() => reload(false), [reload]);
  useReclaimEvents(again);

  if (!space) {
    return (
      <div className="flex h-full min-h-0">
        <div className="w-[248px] shrink-0 border-r border-line px-2 pt-3">
          <SkeletonRows count={8} />
        </div>
        <div className="min-w-0 flex-1 px-5 pt-4">
          {error ? (
            <div className="flex items-center gap-2">
              <p className="text-meta text-danger">{error}</p>
              <Button onClick={() => reload(false)}>{t("reclaim.view.retry")}</Button>
            </div>
          ) : (
            <>
              <p className="text-meta text-ink-3">{t("reclaim.view.measuring")}</p>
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
            <Button onClick={() => reload(false)}>{t("reclaim.view.retry")}</Button>
          </div>
        )}
        {page.kind === "overview" && (
          <ReclaimOverview space={space} busy={busy || space.scanning} reload={reload} onPage={setPage} />
        )}
        {page.kind === "agents" && <ReclaimAgents sessions={sessions} />}
        {page.kind === "trash" && <ReclaimTrash space={space} reload={reload} />}
        {page.kind === "group" && (
          <main className="scroll min-h-0 flex-1 overflow-y-auto">
            <ReclaimGroup
              key={`${page.id}:${page.clean ? "clean" : ""}`}
              space={space}
              id={page.id}
              clean={page.clean ?? false}
              onBack={back}
              onOpen={(id) => setPage({ kind: "target", id })}
              onChanged={() => reload(false)}
            />
          </main>
        )}
        {page.kind === "target" && (
          <main className="scroll min-h-0 flex-1 overflow-y-auto">
            <ReclaimTarget key={page.id} id={page.id} onBack={back} onChanged={() => reload(false)} />
          </main>
        )}
      </div>
    </div>
  );
}
