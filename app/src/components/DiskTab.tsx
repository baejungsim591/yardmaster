import { useCallback, useEffect, useRef, useState } from "react";
import { ClassTag, CleanSheet, ResultNote } from "../views/ReclaimClean";
import { onReclaimChanged, openDashboard, spaceOverview } from "../lib/ipc";
import type { ReclaimResult, SpacePayload, TargetRow } from "../types";
import { EmptyState } from "./EmptyState";
import { Button, Meter, SectionLabel, SkeletonRows } from "./ui";

const TOP = 4;

/**
 * The popover's Disk tab: free space on the volume, what is safe to clean, a quick
 * clean through the dry-run sheet, and the biggest targets. Numbers and words come from
 * Rust (`space_overview`); the first measure can take several seconds.
 */
export function DiskTab() {
  const [data, setData] = useState<SpacePayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [cleaning, setCleaning] = useState(false);
  const [result, setResult] = useState<ReclaimResult | null>(null);

  const seq = useRef(0);

  const load = useCallback((rescan: boolean) => {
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
    void load(false);
  }, [load]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void onReclaimChanged(() => void load(false)).then((un) => {
      if (gone) un();
      else off = un;
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [load]);

  if (error && !data) return <EmptyState title="Disk unavailable" hint={error} />;
  if (!data) {
    return (
      <div className="px-2.5 pt-3">
        <p className="text-meta text-ink-3">Measuring…</p>
        <SkeletonRows count={3} />
      </div>
    );
  }

  const top: TargetRow[] = data.groups
    .flatMap((g) => g.targets)
    .sort((a, b) => b.bytes - a.bytes)
    .slice(0, TOP);
  const open = () => void openDashboard("reclaim");

  return (
    <div className="flex flex-col gap-3 px-1 pb-1">
      {data.disk && (
        <div className="px-1.5 pt-3">
          <Meter
            label={`Free on ${data.disk.name}`}
            value={data.disk.free}
            percent={data.disk.used_share * 100}
            note={`of ${data.disk.total_label}`}
            level={data.disk.low ? "near" : "ok"}
            levelLabel={data.disk.low ? "Running low" : null}
          />
        </div>
      )}

      <div className="flex items-center gap-2 px-1.5">
        <span className="min-w-0 flex-1 text-meta text-ink-2">
          Safe to clean <span className="tnum font-mono text-ink">{data.safe_label}</span>
          {data.scanning && <span className="text-ink-3"> · measuring…</span>}
        </span>
        {data.quick_clean && !cleaning && (
          <Button variant="accent" onClick={() => setCleaning(true)} title={data.quick_clean}>
            Quick clean
          </Button>
        )}
      </div>

      {cleaning && (
        <div className="px-1.5">
          <CleanSheet
            compact
            selection={{ kind: "safe", targets: null }}
            onClose={() => setCleaning(false)}
            onDone={(r) => {
              setCleaning(false);
              setResult(r);
              void load(true);
            }}
          />
        </div>
      )}
      {result && (
        <div className="px-1.5">
          <ResultNote result={result} onDismiss={() => setResult(null)} />
        </div>
      )}

      {top.length > 0 && (
        <section>
          <SectionLabel>Biggest</SectionLabel>
          <ul className="flex flex-col">
            {top.map((t) => (
              <li key={t.id}>
                <button
                  type="button"
                  onClick={open}
                  title={t.meta}
                  className="flex w-full items-center gap-2 rounded-control px-1.5 py-1 text-left hover:bg-wash focus-visible:bg-wash"
                >
                  <span className="min-w-0 flex-1 truncate text-ui text-ink">{t.name}</span>
                  <ClassTag cls={t.class} label={t.class_label} />
                  <span className="tnum w-16 shrink-0 text-right font-mono text-meta text-ink">{t.size}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <div className="px-1.5">
        <Button size="sm" onClick={open}>
          Open Reclaim
        </Button>
      </div>
    </div>
  );
}
