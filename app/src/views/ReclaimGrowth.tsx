import { useEffect, useMemo, useState } from "react";
import { BarChart, SectionLabel, Segmented, type ChartBar, type ChartSeries } from "../components/ui";
import { GroupSwatch, groupColor } from "../components/groups";
import { Treemap, type TreemapItem } from "../components/Treemap";
import { spaceGrowth } from "../lib/ipc";
import type { GroupView, GrowthPayload, GrowthRow, GrowthSpan } from "../types";
import { ClassTag } from "./ReclaimClean";

const SERIES: ChartSeries[] = [
  { key: "safe", label: "Safe to clean", color: "var(--live)" },
  { key: "review", label: "Review first", color: "var(--accent)" },
  { key: "elsewhere", label: "Clean up elsewhere", color: "var(--level-ok)" },
];

const SPANS: { value: GrowthSpan; label: string }[] = [
  { value: "30d", label: "30 d" },
  { value: "90d", label: "90 d" },
  { value: "1y", label: "1 y" },
];

/**
 * Growth: dev data over time, stacked by class, with what grew fastest. `version`
 * changes when the overview reloads, so the chart follows a new scan or a clean.
 */
export function ReclaimGrowth({ version, onOpen }: { version: number; onOpen: (id: string) => void }) {
  const [span, setSpan] = useState<GrowthSpan>("30d");
  const [growth, setGrowth] = useState<GrowthPayload | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    spaceGrowth(span)
      .then((g) => {
        if (cancelled) return;
        setGrowth(g);
        setError(null);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [span, version]);

  const bars = useMemo<ChartBar[]>(
    () =>
      (growth?.bars ?? []).map((b) => ({
        key: b.key,
        label: b.label,
        sub: b.sub,
        title: b.title,
        values: [b.safe, b.review, b.elsewhere],
        valueLabels: b.value_labels,
        ...(b.value ? { value: b.value } : {}),
        current: b.current,
      })),
    [growth],
  );

  return (
    <section>
      <SectionLabel
        trailing={
          <Segmented label="Span" value={span} options={SPANS} onChange={(v) => setSpan(v)} />
        }
      >
        Growth
      </SectionLabel>
      {error ? (
        <p className="px-2.5 text-meta text-ink-3">{error}</p>
      ) : !growth ? (
        <div className="mx-2.5 h-[132px] rounded-row bg-wash" aria-hidden />
      ) : (
        <>
          <BarChart bars={bars} series={SERIES} label="Dev data over time" slots={growth.slots} lead={growth.starts} />
          {growth.summary ? (
            <p className="px-2.5 pt-2 text-meta text-ink-2 [text-wrap:pretty]">{growth.summary}</p>
          ) : null}
          {growth.note ? <p className="px-2.5 pt-1 text-fine text-ink-3 [text-wrap:pretty]">{growth.note}</p> : null}
          {growth.fastest.length > 0 && (
            <div className="pt-2">
              <h4 className="px-2.5 pb-0.5 text-fine font-medium text-ink-3">Growing fastest</h4>
              <ul className="flex flex-col">
                {growth.fastest.map((r) => (
                  <FastRow key={r.id} row={r} onOpen={onOpen} />
                ))}
              </ul>
            </div>
          )}
        </>
      )}
    </section>
  );
}

function FastRow({ row, onOpen }: { row: GrowthRow; onOpen: (id: string) => void }) {
  const body = (
    <>
      <span className="flex min-w-0 flex-1 items-baseline gap-2">
        <span className="truncate text-meta font-medium text-ink" title={row.name}>
          {row.name}
        </span>
        <ClassTag cls={row.class} label={row.class_label} />
      </span>
      <span className={`tnum shrink-0 font-mono text-meta ${row.grew ? "text-ink" : "text-live"}`}>{row.delta}</span>
      <span className="tnum w-20 shrink-0 text-right font-mono text-fine text-ink-3">now {row.size}</span>
    </>
  );
  return (
    <li>
      {row.on_disk ? (
        <button
          type="button"
          onClick={() => onOpen(row.id)}
          className="flex w-full items-baseline gap-3 rounded-control px-2.5 py-1.5 text-left transition-colors duration-150 ease-out-quick hover:bg-wash"
        >
          {body}
        </button>
      ) : (
        <div className="flex w-full items-baseline gap-3 px-2.5 py-1.5">{body}</div>
      )}
    </li>
  );
}

/** Map: every target as a block sized by bytes and tinted by its group; the legend opens a group. */
export function ReclaimMap({
  groups,
  onOpen,
  onGroup,
}: {
  groups: GroupView[];
  onOpen: (id: string) => void;
  onGroup: (id: string) => void;
}) {
  const items = useMemo<TreemapItem[]>(
    () =>
      groups.flatMap((g) =>
        g.targets
          .filter((t) => t.bytes > 0)
          .map((t) => ({
            id: t.id,
            weight: t.bytes,
            fill: groupColor(g.id),
            name: t.name,
            size: t.size,
            title: `${t.name} · ${t.size} · ${g.label} · ${t.class_label}`,
          })),
      ),
    [groups],
  );
  if (items.length === 0) return null;
  return (
    <section>
      <SectionLabel>Map</SectionLabel>
      <div className="px-2.5">
        <Treemap items={items} onOpen={onOpen} label="Dev data by size and group" />
        <ul className="flex flex-wrap gap-x-3 gap-y-0.5 pt-1.5">
          {groups.map((g) => (
            <li key={g.id}>
              <button
                type="button"
                onClick={() => onGroup(g.id)}
                className="flex items-center gap-1.5 rounded-control text-fine text-ink-3 transition-colors duration-150 ease-out-quick hover:text-ink"
              >
                <GroupSwatch id={g.id} />
                {g.label}
                <span className="tnum font-mono text-ink-2">{g.size}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}
