import { useState } from "react";
import { ClassTag } from "../views/ReclaimClean";
import { openReclaimTarget, revealTrash } from "../lib/ipc";
import type { GrowthPayload, StartHere, TrashBatchRow } from "../types";
import { fastestGrowing, stripBars } from "./diskMath";
import { Button } from "./ui";

/** What the last clean did: the sentence Rust gave, and the Trash batch it made when it could be found (Undo puts that batch back). */
export interface CleanDone {
  text: string;
  batch: TrashBatchRow | null;
  /** The clean ended in an error or moved nothing: no check mark, no Undo. */
  plain: boolean;
}

/** `4.2 GB moved to the Trash · Undo`, until dismissed. */
export function CleanDoneLine({
  done,
  busy,
  onUndo,
  onDismiss,
}: {
  done: CleanDone;
  busy: boolean;
  onUndo: () => void;
  onDismiss: () => void;
}) {
  return (
    <div className="rise flex items-center gap-1 rounded-control bg-wash py-0.5 pr-0.5 pl-2 text-meta">
      <span className={`mr-auto min-w-0 [text-wrap:pretty] ${done.plain ? "text-ink-2" : "text-live"}`}>{done.text}</span>
      {done.batch?.restorable && !done.plain && (
        <Button size="sm" onClick={onUndo} disabled={busy} title="Put everything from this clean back where it was">
          Undo
        </Button>
      )}
      <Button size="sm" onClick={onDismiss}>
        Dismiss
      </Button>
    </div>
  );
}

/** The last 7 days of dev data as thin bars, and the one or two targets that grew most. Nothing without history. */
export function GrowthStrip({ growth }: { growth: GrowthPayload | null }) {
  if (!growth) return null;
  const bars = stripBars(growth.bars);
  if (bars.length === 0) return null;
  const rows = fastestGrowing(growth.fastest);
  return (
    <section aria-label="What grew" className="flex flex-col gap-1 px-1.5">
      <div className="flex items-baseline justify-between gap-2">
        <h3 className="text-meta font-semibold text-ink">What grew</h3>
        <span className="text-fine text-ink-3">last 7 days</span>
      </div>
      <div className="flex items-stretch gap-3">
        <div
          role="img"
          aria-label={growth.summary ?? "Dev data size over the last 7 days"}
          className="flex h-7 w-24 shrink-0 items-end gap-[3px]"
        >
          {bars.map((b) => (
            <span
              key={b.key}
              title={b.title}
              className={`block min-w-0 flex-1 rounded-[1px] ${b.height === null ? "bg-track" : b.current ? "bg-accent" : "bg-ink-3/60"}`}
              style={{ height: `${b.height ?? 18}%` }}
            />
          ))}
        </div>
        {rows.length > 0 && (
          <ul className="flex min-w-0 flex-1 flex-col justify-center gap-0.5">
            {rows.map((r) => (
              <li key={r.id} className="flex items-baseline gap-2 text-meta">
                <span className="min-w-0 flex-1 truncate text-ink-2" title={r.name}>
                  {r.name}
                </span>
                <span className="tnum shrink-0 font-mono text-ink">{r.delta}</span>
              </li>
            ))}
          </ul>
        )}
      </div>
      {rows.length > 0 && growth.summary && <p className="text-fine text-ink-3">{growth.summary}</p>}
    </section>
  );
}

/** `18.0 GB in the Trash · frees when emptied`, with a button that shows the Trash in the file manager. Yardmaster never empties it. */
export function TrashLine({ label }: { label: string }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="flex flex-col gap-0.5 px-1.5">
      <div className="flex items-center gap-2">
        <span className="min-w-0 flex-1 text-meta text-ink-2">
          <span className="tnum font-mono text-ink">{label}</span> in the Trash · frees when emptied
        </span>
        <Button
          size="sm"
          title="Show the Trash in the file manager; Yardmaster never empties it"
          onClick={() => {
            setError(null);
            revealTrash().catch((e: unknown) => setError(String(e)));
          }}
        >
          Show Trash
        </Button>
      </div>
      {error && <span className="text-fine text-ink-3">{error}</span>}
    </div>
  );
}

/** The biggest safe win in one card: what it is, how big, why it is safe, and two ways on. Moving goes through the preview sheet. */
export function StartHereCard({ start, onMove }: { start: StartHere; onMove: () => void }) {
  const t = start.target;
  return (
    <section aria-label="Start here" className="mx-1.5 flex flex-col gap-1 rounded-row bg-wash px-2 py-1.5">
      <div className="flex items-baseline gap-2">
        <span className="shrink-0 text-fine text-ink-3">Start here</span>
        <span className="min-w-0 flex-1 truncate text-ui font-medium text-ink" title={t.name}>
          {t.name}
        </span>
        <ClassTag cls={t.class} label={t.class_label} />
        <span className="tnum shrink-0 font-mono text-meta text-ink">{t.size}</span>
      </div>
      {start.why && <p className="text-fine leading-snug text-ink-3 [text-wrap:pretty]">{start.why}</p>}
      <div className="flex items-center gap-1">
        <Button size="sm" onClick={() => void openReclaimTarget(t.id)} title="Open this target in the main window">
          Show
        </Button>
        <Button size="sm" variant="accent" onClick={onMove} title="Preview first; nothing moves until you confirm">
          Move to Trash…
        </Button>
      </div>
    </section>
  );
}
