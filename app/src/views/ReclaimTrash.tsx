import { useCallback, useEffect, useState } from "react";
import { EmptyState } from "../components/EmptyState";
import { Button, Hairline, SkeletonRows } from "../components/ui";
import { restoreTrash, trashList } from "../lib/ipc";
import type { ReclaimResult, SpacePayload, TrashPayload } from "../types";
import { ResultNote } from "./ReclaimClean";
import { ViewHeader } from "./ViewHeader";

/** What Yardmaster moved to the system Trash, with a way to put it back. Emptying is left to the user. */
export function ReclaimTrash({ reload }: { space: SpacePayload; reload: (rescan: boolean) => void }) {
  const [data, setData] = useState<TrashPayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ReclaimResult | null>(null);
  const [working, setWorking] = useState(false);

  const load = useCallback(() => {
    trashList()
      .then((p) => {
        setData(p);
        setError(null);
      })
      .catch((err: unknown) => setError(String(err)));
  }, []);

  useEffect(load, [load]);

  const restore = (batch: string, item: number | null) => {
    setWorking(true);
    restoreTrash(batch, item)
      .then((r) => {
        setResult(r);
        load();
        reload(false);
      })
      .catch((err: unknown) => setError(String(err)))
      .finally(() => setWorking(false));
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ViewHeader
        title="Moved to the Trash"
        subtitle={data ? `${data.total_label} in the Trash · ${data.bin}` : "What Yardmaster moved to the Trash."}
      />
      <main className="scroll flex-1 overflow-y-auto px-5 pb-4">
        {result && (
          <div className="pb-2">
            <ResultNote result={result} onDismiss={() => setResult(null)} />
          </div>
        )}
        {error && <p className="pb-2 text-meta text-danger">{error}</p>}
        {!data ? (
          error ? null : <SkeletonRows count={4} />
        ) : data.batches.length === 0 ? (
          <div className="h-64">
            <EmptyState title="The Trash is clear" hint="Nothing Yardmaster moved is in the Trash." />
          </div>
        ) : (
          <ul className="flex flex-col">
            {data.batches.map((b) => (
              <li key={b.id} className="pb-3">
                <div className="flex items-center gap-2 py-1.5">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-title font-medium text-ink" title={b.title}>
                      {b.title}
                    </p>
                    <p className="text-fine text-ink-3">{b.when}</p>
                  </div>
                  {b.restorable && (
                    <Button size="sm" variant="tint" disabled={working} onClick={() => restore(b.id, null)}>
                      Put back
                    </Button>
                  )}
                </div>
                <ul className="flex flex-col">
                  {b.items.map((it) => (
                    <li key={it.index} className="flex items-center gap-2.5 rounded-control px-2.5 py-1.5 hover:bg-wash">
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-meta text-ink" title={it.label}>
                          {it.label}
                        </p>
                        <p className="truncate text-fine text-ink-3" title={it.what}>
                          {it.what}
                        </p>
                      </div>
                      <span className="tnum shrink-0 font-mono text-fine text-ink-2">{it.size}</span>
                      <span className="w-36 shrink-0 truncate text-right text-fine text-ink-3" title={it.state_label}>
                        {it.state_label}
                      </span>
                      <span className="flex w-16 shrink-0 justify-end">
                        {it.restorable && (
                          <Button size="sm" disabled={working} onClick={() => restore(b.id, it.index)}>
                            Put back
                          </Button>
                        )}
                      </span>
                    </li>
                  ))}
                </ul>
                <Hairline />
              </li>
            ))}
          </ul>
        )}
        {data && data.notes.length > 0 && (
          <ul className="flex flex-col gap-0.5 pt-2">
            {data.notes.map((n, i) => (
              <li key={i} className="text-fine text-ink-3 [text-wrap:pretty]">
                {n}
              </li>
            ))}
          </ul>
        )}
      </main>
    </div>
  );
}
