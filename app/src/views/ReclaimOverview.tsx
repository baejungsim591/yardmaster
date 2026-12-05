import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { GroupIcon } from "../components/groups";
import { Icon } from "../components/icons";
import { Button, IconButton, SectionLabel, Segmented, StatCard } from "../components/ui";
import type { DrillRow, GroupView, ReclaimResult, SpaceClass, SpacePayload, Suggestion, TargetRow } from "../types";
import { classFill, CleanSheet, ResultNote } from "./ReclaimClean";
import { ReclaimMakeRoom } from "./ReclaimMakeRoom";
import { TargetLine } from "./ReclaimRows";
import type { ReclaimPage } from "./ReclaimView";
import { ReclaimGrowth, ReclaimMap } from "./ReclaimGrowth";
import { ViewHeader } from "./ViewHeader";

type Order = "group" | "size";
type ClassFilter = "all" | SpaceClass;
type DrillKind = "free" | "safe" | "review";
/** Where a clean preview is open: Quick clean, or one target's safe items from a suggestion or a drill row. */
type Sheet = { kind: "quick" } | { kind: "one"; id: string; from: "suggest" | "drill" } | null;

/** Reclaim's first page: the disk, what can go, suggestions, growth, the map, and every target. */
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
  const [cls, setCls] = useState<ClassFilter>("all");
  const [query, setQuery] = useState("");
  const [sheet, setSheet] = useState<Sheet>(null);
  const [drill, setDrill] = useState<DrillKind | null>(null);
  const [result, setResult] = useState<ReclaimResult | null>(null);

  const done = (r: ReclaimResult) => {
    setSheet(null);
    setResult(r);
    reload(false);
  };
  const open = (id: string) => onPage({ kind: "target", id });
  const openGroup = (id: string) => onPage({ kind: "group", id });
  const cleanOne = (id: string, from: "suggest" | "drill") =>
    setSheet(sheet?.kind === "one" && sheet.id === id && sheet.from === from ? null : { kind: "one", id, from });
  const sheetFor = (from: "suggest" | "drill") =>
    sheet?.kind === "one" && sheet.from === from ? (
      <CleanSheet selection={{ kind: "safe", targets: [sheet.id] }} onClose={() => setSheet(null)} onDone={done} />
    ) : null;
  const toggleDrill = (k: DrillKind) => setDrill(drill === k ? null : k);

  const all = space.groups.flatMap((g) => g.targets);
  const needle = query.trim().toLowerCase();
  const shows = (t: TargetRow) => (cls === "all" || t.class === cls) && (needle === "" || t.name.toLowerCase().includes(needle));
  const count = (c: ClassFilter) => all.filter((t) => c === "all" || t.class === c).length;
  const shownGroups = space.groups
    .map((g) => ({ ...g, targets: g.targets.filter(shows) }))
    .filter((g) => g.targets.length > 0);
  const bySize = all.filter(shows).sort((a, b) => b.bytes - a.bytes);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ViewHeader title="Reclaim" subtitle={busy ? "Measuring…" : space.measured}>
        <IconButton label={busy ? "Measuring…" : "Measure again"} busy={busy} onClick={() => reload(true)}>
          <span className={busy ? "spin" : "inline-flex"}>
            <Icon.Refresh />
          </span>
        </IconButton>
        {space.quick_clean && (
          <Button variant="accent" onClick={() => setSheet(sheet?.kind === "quick" ? null : { kind: "quick" })}>
            {space.quick_clean}
          </Button>
        )}
      </ViewHeader>
      <main className="scroll flex-1 overflow-y-auto px-5 pb-5">
        {sheet?.kind === "quick" && (
          <div className="pb-3">
            <CleanSheet selection={{ kind: "safe", targets: null }} onClose={() => setSheet(null)} onDone={done} />
          </div>
        )}
        {result && (
          <div className="pb-3">
            <ResultNote result={result} onDismiss={() => setResult(null)} />
          </div>
        )}

        <DiskBar space={space} />
        <p className={`pt-2 text-body text-ink-2 [text-wrap:pretty] ${space.trash_note ? "" : "pb-3"}`}>{space.summary}</p>
        {space.trash_note && <p className="pt-0.5 text-meta text-ink-3 [text-wrap:pretty]">{space.trash_note}</p>}
        <p className="tnum pt-0.5 pb-3 text-meta text-ink-3">{space.freed.line}</p>

        <div className="grid grid-cols-4 gap-2">
          <StatCard
            label="Free now"
            value={space.disk?.free ?? "–"}
            detail={drill === "free" ? "Hide what fills the disk" : "What fills the disk"}
            onOpen={() => toggleDrill("free")}
            className={drill === "free" ? "ring-1 ring-accent/50" : ""}
          />
          <StatCard
            label="Safe to clean"
            value={space.safe_label}
            detail={plural(space.drill.safe.length, "place", "places")}
            onOpen={() => toggleDrill("safe")}
            className={drill === "safe" ? "ring-1 ring-accent/50" : ""}
          />
          <StatCard
            label="Worth reviewing"
            value={space.review_label}
            detail={plural(space.drill.review.length, "place", "places")}
            onOpen={() => toggleDrill("review")}
            className={drill === "review" ? "ring-1 ring-accent/50" : ""}
          />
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

        {drill && (
          <DrillPanel
            kind={drill}
            space={space}
            sheet={sheetFor("drill")}
            sheetId={sheet?.kind === "one" && sheet.from === "drill" ? sheet.id : null}
            onOpen={open}
            onTrash={() => onPage({ kind: "trash" })}
            onClean={(id) => cleanOne(id, "drill")}
            onCleanAll={() => setSheet({ kind: "quick" })}
            onClose={() => setDrill(null)}
          />
        )}

        <ReclaimMakeRoom onDone={done} />

        <Suggestions space={space} onOpen={open} onClean={(id) => cleanOne(id, "suggest")} active={sheet?.kind === "one" && sheet.from === "suggest" ? sheet.id : null}>
          {sheetFor("suggest")}
        </Suggestions>

        <ReclaimGrowth version={space.measured_at_ms} onOpen={open} />
        <ReclaimMap groups={space.groups} onOpen={open} onGroup={openGroup} />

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
        <div className="flex items-center gap-2 pb-1">
          <Segmented
            label="Show"
            value={cls}
            options={[
              { value: "all", label: `All ${count("all")}` },
              { value: "safe", label: `Safe ${count("safe")}` },
              { value: "review", label: `Review ${count("review")}` },
              { value: "elsewhere", label: `Elsewhere ${count("elsewhere")}` },
            ]}
            onChange={(v) => setCls(v)}
          />
          <input
            type="search"
            aria-label="Filter places by name"
            placeholder="Filter by name"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className="h-7 min-w-0 flex-1 rounded-control bg-wash px-2 text-meta text-ink outline-none placeholder:text-ink-3 focus-visible:ring-1 focus-visible:ring-accent/60"
          />
        </div>
        {shownGroups.length === 0 ? (
          <p className="py-2 text-meta text-ink-3">No place matches this filter.</p>
        ) : order === "group" ? (
          shownGroups.map((g) => <GroupBlock key={g.id} g={g} version={space.measured_at_ms} onOpen={open} onGroup={openGroup} />)
        ) : (
          <ul className="flex flex-col">
            {bySize.map((t) => (
              <TargetLine key={t.id} t={t} version={space.measured_at_ms} onOpen={open} />
            ))}
          </ul>
        )}
      </main>
    </div>
  );
}

function plural(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** One group in Everything: a header that folds its targets, and the targets as rows that open. */
function GroupBlock({
  g,
  version,
  onOpen,
  onGroup,
}: {
  g: GroupView;
  version: number;
  onOpen: (id: string) => void;
  onGroup: (id: string) => void;
}) {
  const [open, setOpen] = useState(true);
  return (
    <section className="pb-1">
      <div className="flex items-center gap-1.5 pt-2 pb-0.5">
        <button
          type="button"
          aria-expanded={open}
          aria-label={`${open ? "Fold" : "Unfold"} ${g.label}`}
          onClick={() => setOpen(!open)}
          className="grid h-6 w-6 shrink-0 place-items-center rounded-control text-ink-3 hover:bg-wash hover:text-ink"
        >
          <span className={`inline-flex transition-transform duration-150 ease-out-quick ${open ? "" : "-rotate-90"}`}>
            <Icon.Chevron open />
          </span>
        </button>
        <GroupIcon id={g.id} />
        <button type="button" onClick={() => onGroup(g.id)} className="min-w-0 truncate rounded-control text-meta font-medium text-ink-2 hover:text-ink hover:underline">
          {g.label}
        </button>
        <span className="flex-1" />
        {!open && <span className="text-fine text-ink-3">{plural(g.targets.length, "place", "places")}</span>}
        <span className="tnum pr-2.5 font-mono text-fine text-ink-3">{g.size}</span>
      </div>
      {open && (
        <ul className="flex flex-col">
          {g.targets.map((t) => (
            <TargetLine key={t.id} t={t} version={version} onOpen={onOpen} />
          ))}
        </ul>
      )}
    </section>
  );
}

const SUGGEST_CARD_W = 272;

/**
 * Suggestions, ranked in Rust: a row of cards that scrolls sideways (arrows, trackpad,
 * or keyboard focus). A safe one opens the clean preview of that target's safe items; a
 * review or owner one opens the target's page, where the user picks or previews.
 */
function Suggestions({
  space,
  active,
  onOpen,
  onClean,
  children,
}: {
  space: SpacePayload;
  active: string | null;
  onOpen: (id: string) => void;
  onClean: (id: string) => void;
  children: ReactNode;
}) {
  const row = useRef<HTMLUListElement>(null);
  const [edge, setEdge] = useState({ start: true, end: true });
  const list = space.suggestions;

  const measure = useCallback(() => {
    const el = row.current;
    if (!el) return;
    setEdge({ start: el.scrollLeft <= 1, end: el.scrollLeft + el.clientWidth >= el.scrollWidth - 1 });
  }, []);
  useEffect(() => {
    measure();
    const el = row.current;
    if (!el) return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [measure, list.length]);

  if (list.length === 0) return null;
  const step = (dir: 1 | -1) => row.current?.scrollBy({ left: dir * (SUGGEST_CARD_W + 8), behavior: "smooth" });
  return (
    <section className="pt-1">
      <SectionLabel
        trailing={
          list.length > 1 ? (
            <span className="flex items-center gap-0.5">
              <IconButton label="Previous suggestions" disabled={edge.start} onClick={() => step(-1)}>
                <Icon.ChevronLeft />
              </IconButton>
              <IconButton label="Next suggestions" disabled={edge.end} onClick={() => step(1)}>
                <Icon.ChevronRight />
              </IconButton>
            </span>
          ) : undefined
        }
      >
        Suggestions
      </SectionLabel>
      <ul
        ref={row}
        onScroll={measure}
        aria-label="Suggestions"
        className="scroll -mx-0.5 flex snap-x snap-mandatory gap-2 overflow-x-auto px-0.5 pb-1"
      >
        {list.map((s) => (
          <li key={s.target.id} className="snap-start" style={{ flex: `0 0 ${SUGGEST_CARD_W}px` }}>
            <SuggestionCard s={s} active={active === s.target.id} onOpen={onOpen} onClean={onClean} />
          </li>
        ))}
      </ul>
      {children && <div className="pt-1">{children}</div>}
    </section>
  );
}

function SuggestionCard({
  s,
  active,
  onOpen,
  onClean,
}: {
  s: Suggestion;
  active: boolean;
  onOpen: (id: string) => void;
  onClean: (id: string) => void;
}) {
  const t = s.target;
  return (
    <div className={`flex h-full flex-col gap-1 rounded-row bg-wash px-3 py-2.5 ${active ? "ring-1 ring-accent/50" : ""}`}>
      <div className="flex items-center gap-1.5">
        <GroupIcon id={t.group} />
        <span className="min-w-0 flex-1 truncate text-meta font-medium text-ink" title={t.name}>
          {t.name}
        </span>
      </div>
      <span className="tnum truncate font-mono text-meta text-ink" title={s.headline}>
        {s.headline}
      </span>
      <div className="flex flex-1 flex-col gap-0.5 text-fine text-ink-3 [text-wrap:pretty]">
        {s.action !== "clean" && (
          <p className="line-clamp-2" title={s.why}>
            {s.why}
          </p>
        )}
        {s.after && (
          <p className="line-clamp-2" title={s.after}>
            <span className="text-ink-2">When it goes: </span>
            {s.after}
          </p>
        )}
      </div>
      <div className="flex items-center gap-1.5 pt-0.5">
        {s.action === "clean" ? (
          <>
            <Button size="sm" variant="tint" onClick={() => onClean(t.id)}>
              Move to the Trash
            </Button>
            <Button size="sm" onClick={() => onOpen(t.id)}>
              Show
            </Button>
          </>
        ) : (
          <Button size="sm" onClick={() => onOpen(t.id)}>
            {s.action === "review" ? "Review items" : "Show the command"}
          </Button>
        )}
      </div>
    </div>
  );
}

const DRILL_TITLE: Record<DrillKind, string> = {
  free: "What fills the disk",
  safe: "Safe to clean",
  review: "Worth reviewing",
};

/**
 * What stands behind one overview number, from `space.drill`. Safe rows clean through
 * the usual preview (that target's safe items); review rows open the target's page,
 * where the user picks items; the Trash row opens the Trash.
 */
function DrillPanel({
  kind,
  space,
  sheet,
  sheetId,
  onOpen,
  onTrash,
  onClean,
  onCleanAll,
  onClose,
}: {
  kind: DrillKind;
  space: SpacePayload;
  sheet: ReactNode;
  sheetId: string | null;
  onOpen: (id: string) => void;
  onTrash: () => void;
  onClean: (id: string) => void;
  onCleanAll: () => void;
  onClose: () => void;
}) {
  const rows = space.drill[kind];
  const note: Record<DrillKind, string> = {
    free: "The disk as Yardmaster sees it. Only the measured dev data can be cleaned here.",
    safe: "Caches and build data that come back on their own. Each row previews before anything moves.",
    review: "Items that may hold work or downloads you want. Open one to pick what goes.",
  };
  return (
    <section className="rise mt-2 rounded-row border border-line px-3 py-2.5" aria-label={DRILL_TITLE[kind]}>
      <div className="flex items-center gap-2 pb-1">
        <h3 className="text-meta font-medium text-ink">{DRILL_TITLE[kind]}</h3>
        <span className="flex-1" />
        {kind === "safe" && space.quick_clean && (
          <Button size="sm" variant="tint" onClick={onCleanAll}>
            {space.quick_clean}
          </Button>
        )}
        <IconButton label="Close" onClick={onClose}>
          <Icon.Close />
        </IconButton>
      </div>
      <p className="pb-1.5 text-fine text-ink-3 [text-wrap:pretty]">{note[kind]}</p>
      {rows.length === 0 ? (
        <p className="py-1 text-meta text-ink-3">Nothing here right now.</p>
      ) : (
        <ul className="-mx-1 flex flex-col">
          {rows.map((r) => (
            <li key={r.target ?? r.label}>
              <DrillLine r={r} kind={kind} onOpen={onOpen} onTrash={onTrash} onClean={onClean} />
              {r.target !== null && sheetId === r.target && <div className="px-1 pb-1.5">{sheet}</div>}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function DrillLine({
  r,
  kind,
  onOpen,
  onTrash,
  onClean,
}: {
  r: DrillRow;
  kind: DrillKind;
  onOpen: (id: string) => void;
  onTrash: () => void;
  onClean: (id: string) => void;
}) {
  const target = r.target;
  const go = target !== null ? () => onOpen(target) : r.trash ? onTrash : null;
  const fill = kind === "free" ? "bg-ink-3/50" : classFill(kind);
  const body = (
    <>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-meta font-medium text-ink" title={r.label}>
          {r.label}
        </span>
        <span className="block truncate text-fine text-ink-3" title={r.meta}>
          {r.meta}
        </span>
      </span>
      <span className="h-1.5 w-24 shrink-0 overflow-hidden rounded-full bg-wash" aria-hidden>
        <span className={`block h-full rounded-full ${fill}`} style={{ width: `${Math.max(r.share, 0.01) * 100}%` }} />
      </span>
      <span className="tnum w-16 shrink-0 text-right font-mono text-meta text-ink">{r.size}</span>
    </>
  );
  return (
    <div className="flex items-center gap-1.5">
      {go ? (
        <button
          type="button"
          onClick={go}
          className="flex min-w-0 flex-1 items-center gap-3 rounded-control px-1.5 py-1.5 text-left transition-colors duration-150 ease-out-quick hover:bg-wash"
        >
          {body}
        </button>
      ) : (
        <div className="flex min-w-0 flex-1 items-center gap-3 px-1.5 py-1.5">{body}</div>
      )}
      {r.cleanable && target !== null && (
        <Button size="sm" onClick={() => onClean(target)}>
          Clean
        </Button>
      )}
      {kind === "review" && target !== null && (
        <Button size="sm" onClick={() => onOpen(target)}>
          Review
        </Button>
      )}
    </div>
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
