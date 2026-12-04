import { useCallback, useEffect, useMemo, useState } from "react";
import { Icon } from "../components/icons";
import { Button, SectionLabel, SkeletonRows } from "../components/ui";
import { spaceTarget } from "../lib/ipc";
import type { ItemRow, ReclaimResult, TargetDetail } from "../types";
import { CleanSheet, ClassTag, ResultNote } from "./ReclaimClean";

/**
 * One Reclaim target opened up: what it is, what happens when it goes, its items
 * (pick some, move them to the Trash through the dry-run sheet), or, for targets owned
 * by another tool, where to clean them. All words and sizes come from Rust.
 */
export function ReclaimTarget({
  id,
  onBack,
  onChanged,
}: {
  id: string;
  onBack: () => void;
  onChanged: () => void;
}) {
  const [detail, setDetail] = useState<TargetDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [cleaning, setCleaning] = useState(false);
  const [result, setResult] = useState<ReclaimResult | null>(null);
  const [copied, setCopied] = useState(false);

  const load = useCallback(() => {
    setError(null);
    return spaceTarget(id)
      .then((d) => setDetail(d))
      .catch((e: unknown) => setError(String(e)));
  }, [id]);

  useEffect(() => {
    setDetail(null);
    setPicked(new Set());
    setCleaning(false);
    setResult(null);
    let alive = true;
    spaceTarget(id)
      .then((d) => {
        if (alive) {
          setDetail(d);
          setError(null);
        }
      })
      .catch((e: unknown) => {
        if (alive) setError(String(e));
      });
    return () => {
      alive = false;
    };
  }, [id]);

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(t);
  }, [copied]);

  const chosen: ItemRow[] = useMemo(
    () => (detail ? detail.items.filter((i) => i.movable && picked.has(i.path)) : []),
    [detail, picked],
  );

  const toggle = (path: string) =>
    setPicked((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });

  const back = (
    <Button size="sm" icon={<span className="inline-flex rotate-180"><Icon.Chevron open={false} /></span>} onClick={onBack}>
      Overview
    </Button>
  );

  if (error && !detail) {
    return (
      <div className="flex flex-col items-start gap-2 px-3 py-2">
        {back}
        <p className="text-meta text-danger [text-wrap:pretty]">{error}</p>
        <Button size="sm" onClick={() => void load()}>
          Retry
        </Button>
      </div>
    );
  }
  if (!detail) {
    return (
      <div className="px-3 py-2">
        {back}
        <SkeletonRows count={5} />
      </div>
    );
  }

  const { row, handoff } = detail;
  const movable = detail.items.filter((i) => i.movable);
  const safeMovable = movable.filter((i) => i.class === "safe");
  const selectable = movable.length > 0;

  return (
    <div className="flex flex-col gap-3 px-3 py-2">
      <div className="flex flex-col gap-1.5">
        <div>{back}</div>
        <div className="flex items-baseline gap-2">
          <h2 className="min-w-0 truncate text-title font-semibold text-ink" title={row.name}>
            {row.name}
          </h2>
          <ClassTag cls={row.class} label={row.class_label} />
          <span className="tnum ml-auto shrink-0 font-mono text-ui text-ink">{row.size}</span>
        </div>
        <p className="text-meta text-ink-3 [text-wrap:pretty]">{row.meta}</p>
      </div>

      <div className="flex flex-col gap-1.5 text-meta text-ink-2 [text-wrap:pretty]">
        <p>{detail.about}</p>
        <p>
          <span className="text-ink-3">When it goes. </span>
          {detail.after}
        </p>
      </div>

      {detail.busy && (
        <p className="flex items-start gap-1.5 text-meta text-accent-ink [text-wrap:pretty]">
          <span className="mt-px shrink-0">
            <Icon.Clock />
          </span>
          {detail.busy}
        </p>
      )}

      {handoff && (
        <div className="flex flex-col gap-1.5">
          <p className="text-meta text-ink-2 [text-wrap:pretty]">{handoff.how}</p>
          {handoff.command && (
            <div className="flex items-center gap-2 rounded-control bg-wash px-2 py-1">
              <code className="min-w-0 flex-1 truncate font-mono text-meta text-ink" title={handoff.command}>
                {handoff.command}
              </code>
              <Button
                size="sm"
                icon={copied ? <Icon.Check /> : <Icon.Copy />}
                onClick={() => {
                  const command = handoff.command;
                  if (command) void navigator.clipboard.writeText(command).then(() => setCopied(true));
                }}
              >
                {copied ? "Copied" : "Copy"}
              </Button>
            </div>
          )}
          {handoff.app && <p className="text-fine text-ink-3">Managed by {handoff.app}</p>}
        </div>
      )}

      {result && (
        <ResultNote result={result} onDismiss={() => setResult(null)} />
      )}

      {detail.items.length > 0 && (
        <section>
          <div className="-mx-2.5">
            <SectionLabel
              trailing={
                movable.length > 0 ? (
                  <span className="tnum font-mono text-fine text-ink-3">{chosen.length} selected</span>
                ) : undefined
              }
            >
              Items
            </SectionLabel>
          </div>
          {movable.length > 0 && (
            <div className="flex items-center gap-1 pb-1">
              {/* A review target has no safe items: the user picks each, or all of them on purpose. */}
              {safeMovable.length > 0 ? (
                <Button size="sm" onClick={() => setPicked(new Set(safeMovable.map((i) => i.path)))}>
                  Select all safe
                </Button>
              ) : (
                <Button size="sm" onClick={() => setPicked(new Set(movable.map((i) => i.path)))}>
                  Select all
                </Button>
              )}
              <Button size="sm" disabled={picked.size === 0} onClick={() => setPicked(new Set())}>
                Select none
              </Button>
            </div>
          )}
          <ul className="flex flex-col">
            {detail.items.map((item) => (
              <li key={item.path}>
                <label
                  className={`flex items-center gap-2 rounded-control px-1 py-1 focus-within:bg-wash hover:bg-wash ${
                    item.movable ? "cursor-pointer" : ""
                  }`}
                >
                  {selectable && (
                    <span className="flex w-4 shrink-0 items-center">
                      {item.movable && (
                        <input
                          type="checkbox"
                          className="size-3.5 accent-[var(--accent)]"
                          checked={picked.has(item.path)}
                          onChange={() => toggle(item.path)}
                        />
                      )}
                    </span>
                  )}
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate text-ui text-ink" title={item.label}>
                      {item.label}
                    </span>
                    <span className="truncate text-fine text-ink-3" title={item.detail}>
                      {item.detail}
                    </span>
                    {item.keep && <span className="truncate text-fine text-accent-ink">{item.keep}</span>}
                  </span>
                  <span className="shrink-0 text-right text-fine text-ink-3">
                    {item.age}
                    {item.frees && <span className="block">{item.frees}</span>}
                  </span>
                  <span className="tnum w-16 shrink-0 text-right font-mono text-meta text-ink">{item.size}</span>
                </label>
              </li>
            ))}
          </ul>
          {detail.more > 0 && (
            <p className="px-1 pt-1 text-fine text-ink-3">and {detail.more} more not shown</p>
          )}
        </section>
      )}

      {detail.roots.length > 0 && (
        <p className="text-fine text-ink-3 [text-wrap:pretty]">
          In {detail.roots.join(", ")}
        </p>
      )}

      {movable.length > 0 && (
        <div className="sticky bottom-0 -mx-3 border-t border-line bg-surface px-3 py-2">
          {cleaning ? (
            <CleanSheet
              selection={{
                kind: "items",
                items: chosen.map((p) => ({ target: p.target, path: p.path })),
              }}
              onClose={() => setCleaning(false)}
              onDone={(r) => {
                setCleaning(false);
                setResult(r);
                setPicked(new Set());
                void load();
                onChanged();
              }}
            />
          ) : (
            <div className="flex justify-end">
              <Button variant="accent" disabled={chosen.length === 0} onClick={() => setCleaning(true)}>
                Move {chosen.length} {chosen.length === 1 ? "item" : "items"} to the Trash
              </Button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
