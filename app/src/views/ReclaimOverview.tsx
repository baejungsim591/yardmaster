import { useState } from "react";
import { Icon } from "../components/icons";
import { Button, IconButton, SectionLabel, Segmented, StatCard } from "../components/ui";
import type { CleanSelection, ReclaimResult, SpacePayload, TargetRow } from "../types";
import { classFill, ClassTag, CleanSheet, ResultNote } from "./ReclaimClean";
import type { ReclaimPage } from "./ReclaimView";
import { ReclaimGrowth, ReclaimMap } from "./ReclaimGrowth";
import { ViewHeader } from "./ViewHeader";

type Order = "group" | "size";

/** Reclaim's first page: the disk, what can go, where to start, and every target. */
export function ReclaimOverview({
  space,
  busy,
  reload,
  onPage,
}: {
  space: SpacePayload;
  busy: boolean;
  reload: (rescan: boolean) => void;
  onPage: (page: ReclaimPage) => void;
}) {
  const [order, setOrder] = useState<Order>("group");
  const [sheet, setSheet] = useState<"quick" | "start" | null>(null);
  const [result, setResult] = useState<ReclaimResult | null>(null);

  const done = (r: ReclaimResult) => {
    setSheet(null);
    setResult(r);
    reload(false);
  };
  const open = (id: string) => onPage({ kind: "target", id });
  const startId = space.start_here?.target.id;
  const selection: CleanSelection =
    sheet === "start" && startId ? { kind: "safe", targets: [startId] } : { kind: "safe", targets: null };

  const all = space.groups.flatMap((g) => g.targets);
  const bySize = [...all].sort((a, b) => b.bytes - a.bytes);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ViewHeader title="Reclaim" subtitle={busy ? "Measuring…" : space.measured}>
        <IconButton label={busy ? "Measuring…" : "Measure again"} busy={busy} onClick={() => reload(true)}>
          <span className={busy ? "spin" : "inline-flex"}>
            <Icon.Refresh />
          </span>
        </IconButton>
        {space.quick_clean && (
          <Button variant="accent" onClick={() => setSheet("quick")}>
            {space.quick_clean}
          </Button>
        )}
      </ViewHeader>
      <main className="scroll flex-1 overflow-y-auto px-5 pb-5">
        {sheet === "quick" && (
          <div className="pb-3">
            <CleanSheet selection={selection} onClose={() => setSheet(null)} onDone={done} />
          </div>
        )}
        {result && (
          <div className="pb-3">
            <ResultNote result={result} onDismiss={() => setResult(null)} />
          </div>
        )}

        <DiskBar space={space} />
        <p className="pt-2 pb-3 text-body text-ink-2 [text-wrap:pretty]">{space.summary}</p>

        <div className="grid grid-cols-4 gap-2">
          <StatCard label="Free now" value={space.disk?.free ?? "–"} />
          <StatCard label="Safe to clean" value={space.safe_label} />
          <StatCard label="Worth reviewing" value={space.review_label} />
          <StatCard
            label="In the Trash"
            value={space.trash_label}
            detail={
              <button
                type="button"
                onClick={() => onPage({ kind: "trash" })}
                className="rounded-control text-accent-ink hover:underline"
              >
                Show
              </button>
            }
          />
        </div>

        {space.start_here && (
          <section className="pt-1">
            <SectionLabel>Start here</SectionLabel>
            <div className="flex flex-col gap-1.5 rounded-row bg-wash px-3 py-2.5">
              <div className="flex items-baseline gap-2">
                <span className="min-w-0 flex-1 truncate text-title font-medium text-ink" title={space.start_here.target.name}>
                  {space.start_here.target.name}
                </span>
                <span className="tnum shrink-0 font-mono text-meta text-ink-2">{space.start_here.target.size}</span>
              </div>
              <p className="text-meta text-ink-2 [text-wrap:pretty]">{space.start_here.why}</p>
              <div className="flex items-center gap-1.5 pt-0.5">
                <Button size="sm" onClick={() => open(space.start_here?.target.id ?? "")}>
                  Show
                </Button>
                <Button size="sm" variant="tint" onClick={() => setSheet(sheet === "start" ? null : "start")}>
                  Move to the Trash
                </Button>
              </div>
              {sheet === "start" && (
                <div className="pt-1">
                  <CleanSheet selection={selection} onClose={() => setSheet(null)} onDone={done} />
                </div>
              )}
            </div>
          </section>
        )}

        <ReclaimGrowth version={space.measured_at_ms} onOpen={open} />
        <ReclaimMap targets={all} onOpen={open} />

        <SectionLabel
          trailing={
            <Segmented
              label="Order"
              value={order}
              options={[
                { value: "group", label: "By group" },
                { value: "size", label: "By size" },
              ]}
              onChange={(v) => setOrder(v)}
            />
          }
        >
          Everything
        </SectionLabel>
        {order === "group" ? (
          space.groups.map((g) => (
            <section key={g.id} className="pb-2">
              <div className="flex items-baseline justify-between px-2.5 pt-2 pb-0.5">
                <h4 className="text-fine font-medium text-ink-3">{g.label}</h4>
                <span className="tnum font-mono text-fine text-ink-3">{g.size}</span>
              </div>
              <ul className="flex flex-col">
                {g.targets.map((t) => (
                  <TargetLine key={t.id} t={t} onOpen={open} />
                ))}
              </ul>
            </section>
          ))
        ) : (
          <ul className="flex flex-col">
            {bySize.map((t) => (
              <TargetLine key={t.id} t={t} onOpen={open} />
            ))}
          </ul>
        )}
      </main>
    </div>
  );
}

function TargetLine({ t, onOpen }: { t: TargetRow; onOpen: (id: string) => void }) {
  return (
    <li>
      <button
        type="button"
        onClick={() => onOpen(t.id)}
        className="flex w-full items-center gap-3 rounded-control px-2.5 py-1.5 text-left transition-colors duration-150 ease-out-quick hover:bg-wash"
      >
        <span className="min-w-0 flex-1">
          <span className="flex items-baseline gap-2">
            <span className="truncate text-meta font-medium text-ink" title={t.name}>
              {t.name}
            </span>
            <ClassTag cls={t.class} label={t.class_label} />
          </span>
          <span className="block truncate text-fine text-ink-3" title={t.meta}>
            {t.meta}
          </span>
        </span>
        <span className="h-1.5 w-24 shrink-0 overflow-hidden rounded-full bg-wash" aria-hidden>
          <span className={`block h-full rounded-full ${classFill(t.class)}`} style={{ width: `${Math.max(t.share, 0.01) * 100}%` }} />
        </span>
        <span className="tnum w-16 shrink-0 text-right font-mono text-meta text-ink">{t.size}</span>
      </button>
    </li>
  );
}

function DiskBar({ space }: { space: SpacePayload }) {
  const d = space.disk;
  if (!d) return null;
  const pct = (bytes: number) => `${Math.max(0, Math.min(1, bytes / d.total)) * 100}%`;
  const used = d.total - d.available;
  const rest = Math.max(0, used - space.safe - space.review - space.elsewhere);
  const legend: { label: string; value?: string; swatch: string }[] = [
    { label: "Everything else", swatch: "bg-ink-3/40" },
    { label: "Clean up elsewhere", value: space.elsewhere_label, swatch: classFill("elsewhere") },
    { label: "Review first", value: space.review_label, swatch: classFill("review") },
    { label: "Safe to remove", value: space.safe_label, swatch: classFill("safe") },
    { label: "Free", value: d.free, swatch: "bg-wash-2" },
  ];
  return (
    <section className="pt-1">
      <div className="flex items-baseline gap-2">
        <span className="min-w-0 truncate text-meta text-ink-3" title={d.name}>
          {d.name}
        </span>
        <span className="flex-1" />
        <span className={`tnum font-mono text-figure font-semibold tracking-[-0.02em] ${d.low ? "text-level-warn" : "text-ink"}`}>
          {d.free_label}
        </span>
        <span className="tnum font-mono text-meta text-ink-3">{d.total_label}</span>
      </div>
      <div className="mt-1.5 flex h-2.5 overflow-hidden rounded-full bg-wash" role="img" aria-label={`${d.free_label} of ${d.total_label}`}>
        <span className="h-full bg-ink-3/40" style={{ width: pct(rest) }} />
        <span className={`h-full ${classFill("elsewhere")}`} style={{ width: pct(space.elsewhere) }} />
        <span className={`h-full ${classFill("review")}`} style={{ width: pct(space.review) }} />
        <span className={`h-full ${classFill("safe")}`} style={{ width: pct(space.safe) }} />
      </div>
      <ul className="flex flex-wrap gap-x-4 gap-y-0.5 pt-1.5">
        {legend.map((l) => (
          <li key={l.label} className="flex items-center gap-1.5 text-fine text-ink-3">
            <span aria-hidden className={`size-1.5 rounded-[1px] ${l.swatch}`} />
            {l.label}
            {l.value && <span className="tnum font-mono text-ink-2">{l.value}</span>}
          </li>
        ))}
      </ul>
    </section>
  );
}
