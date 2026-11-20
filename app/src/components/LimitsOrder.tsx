import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { updateSettings } from "../lib/ipc";
import type { AppSettings, UsageLimits } from "../types";

/** The stable id the settings use for a tool: the agent id string the limits rows carry. */
export function limitKey(l: UsageLimits): string {
  return typeof l.agent === "string" ? l.agent : l.agent.other;
}

/**
 * The user's arrangement of the limits cards, shared by the popover and the window:
 * which tools show (in the order Rust already applied) and which are hidden. Changes go
 * through the one settings update; Rust re-sends the limits in the new order.
 */
export function useLimitsLayout(limits: UsageLimits[] | null, settings: AppSettings) {
  const [error, setError] = useState<string | null>(null);
  const hiddenKeys = settings.limits_hidden;
  const { shown, hidden } = useMemo(() => {
    const all = limits ?? [];
    return {
      shown: all.filter((l) => !hiddenKeys.includes(limitKey(l))),
      hidden: all.filter((l) => hiddenKeys.includes(limitKey(l))),
    };
  }, [limits, hiddenKeys]);

  const save = useCallback(
    (order: string[], hide: string[]) => {
      setError(null);
      updateSettings({ ...settings, limits_order: order, limits_hidden: hide }).catch((e: unknown) =>
        setError(String(e)),
      );
    },
    [settings],
  );

  /** Move the shown card at `from` to `to`; hidden tools keep their slots. */
  const reorder = useCallback(
    (from: number, to: number) => {
      if (from === to || from < 0 || to < 0 || from >= shown.length || to >= shown.length) return;
      const next = shown.map(limitKey);
      const [moved] = next.splice(from, 1);
      if (moved === undefined) return;
      next.splice(to, 0, moved);
      let i = 0;
      const order = (limits ?? []).map((l) =>
        hiddenKeys.includes(limitKey(l)) ? limitKey(l) : (next[i++] ?? limitKey(l)),
      );
      save(order, hiddenKeys);
    },
    [shown, limits, hiddenKeys, save],
  );
  const hide = useCallback(
    (key: string) => save((limits ?? []).map(limitKey), [...hiddenKeys.filter((k) => k !== key), key]),
    [limits, hiddenKeys, save],
  );
  const show = useCallback(
    (key: string) => save((limits ?? []).map(limitKey), hiddenKeys.filter((k) => k !== key)),
    [limits, hiddenKeys, save],
  );
  return { shown, hidden, reorder, hide, show, error };
}

interface CardControls {
  index: number;
  count: number;
  dragging: boolean;
  onHandleDown: (e: React.PointerEvent<HTMLElement>) => void;
  move: (delta: -1 | 1) => void;
  hide: () => void;
}
const ControlsContext = createContext<CardControls | null>(null);

const SVG = {
  width: 12,
  height: 12,
  viewBox: "0 0 16 16",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.6,
  strokeLinecap: "round",
  strokeLinejoin: "round",
  "aria-hidden": true,
} as const;

/**
 * Drag handle, move up / down, and hide for the card it sits in. Shows on hover or
 * keyboard focus; renders nothing outside a [`SortableCards`].
 */
export function CardMenu({ title }: { title: string }) {
  const c = useContext(ControlsContext);
  if (!c) return null;
  const btn =
    "grid h-5 w-5 place-items-center rounded-control text-ink-3 transition-colors hover:bg-wash hover:text-ink disabled:opacity-30 disabled:hover:bg-transparent";
  return (
    <span
      role="group"
      aria-label={`${title} card`}
      className="inline-flex items-center opacity-0 transition-opacity duration-150 group-hover/card:opacity-100 group-focus-within/card:opacity-100"
    >
      <button
        type="button"
        title="Drag to reorder"
        aria-label={`Drag ${title} to reorder`}
        onPointerDown={c.onHandleDown}
        className={`${btn} touch-none ${c.dragging ? "cursor-grabbing" : "cursor-grab"}`}
      >
        <svg {...SVG}>
          <path d="M6 4h.01M10 4h.01M6 8h.01M10 8h.01M6 12h.01M10 12h.01" strokeWidth={2.4} />
        </svg>
      </button>
      <button
        type="button"
        title="Move up"
        aria-label={`Move ${title} up`}
        disabled={c.index === 0}
        onClick={() => c.move(-1)}
        className={btn}
      >
        <svg {...SVG}>
          <path d="M4 10l4-4 4 4" />
        </svg>
      </button>
      <button
        type="button"
        title="Move down"
        aria-label={`Move ${title} down`}
        disabled={c.index === c.count - 1}
        onClick={() => c.move(1)}
        className={btn}
      >
        <svg {...SVG}>
          <path d="M4 6l4 4 4-4" />
        </svg>
      </button>
      <button type="button" title="Hide this tool" aria-label={`Hide ${title}`} onClick={c.hide} className={btn}>
        <svg {...SVG}>
          <path d="M4 4l8 8M12 4l-8 8" />
        </svg>
      </button>
    </span>
  );
}

/**
 * A list of cards the user can reorder by dragging a handle (pointer events, not HTML
 * drag and drop: the Tauri window intercepts that) or with each card's Move up / down.
 * While dragging, the card under the pointer shows a bar where the dragged one will land.
 */
export function SortableCards({
  items,
  onReorder,
  onHide,
  className,
}: {
  items: { key: string; node: ReactNode }[];
  onReorder: (from: number, to: number) => void;
  onHide: (key: string) => void;
  className?: string;
}) {
  const refs = useRef<(HTMLDivElement | null)[]>([]);
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const dragRef = useRef<{ from: number; over: number } | null>(null);

  /** The card the pointer is over, else the one whose centre is nearest. */
  const nearest = (x: number, y: number): number => {
    let best = 0;
    let bestScore = Infinity;
    refs.current.forEach((el, i) => {
      if (!el || i >= items.length) return;
      const r = el.getBoundingClientRect();
      const inside = x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
      const score = inside ? -1 : Math.hypot(x - (r.left + r.width / 2), y - (r.top + r.height / 2));
      if (score < bestScore) {
        bestScore = score;
        best = i;
      }
    });
    return best;
  };

  const startDrag = (from: number) => (e: React.PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);
    const set = (v: { from: number; over: number } | null) => {
      dragRef.current = v;
      setDrag(v);
    };
    set({ from, over: from });
    const move = (ev: PointerEvent) => {
      const over = nearest(ev.clientX, ev.clientY);
      if (dragRef.current && dragRef.current.over !== over) set({ from, over });
    };
    const end = (commit: boolean) => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", cancel);
      handle.removeEventListener("keydown", key);
      const d = dragRef.current;
      set(null);
      if (commit && d && d.over !== d.from) onReorder(d.from, d.over);
    };
    const up = () => end(true);
    const cancel = () => end(false);
    const key = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") end(false);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", cancel);
    handle.addEventListener("keydown", key);
  };

  return (
    <div className={className}>
      {items.map((item, i) => {
        const controls: CardControls = {
          index: i,
          count: items.length,
          dragging: drag?.from === i,
          onHandleDown: startDrag(i),
          move: (d) => onReorder(i, i + d),
          hide: () => onHide(item.key),
        };
        const target = drag !== null && drag.over === i && drag.from !== i;
        return (
          <div
            key={item.key}
            ref={(el) => {
              refs.current[i] = el;
            }}
            className={`group/card relative min-w-0 ${drag?.from === i ? "opacity-50" : ""}`}
          >
            {target && drag && (
              <span
                aria-hidden
                className={`pointer-events-none absolute inset-x-0 z-10 h-0.5 rounded bg-accent ${drag.over < drag.from ? "-top-0.5" : "-bottom-0.5"}`}
              />
            )}
            <ControlsContext.Provider value={controls}>{item.node}</ControlsContext.Provider>
          </div>
        );
      })}
    </div>
  );
}

/** "Hidden: Cursor, Gemini CLI": one quiet line; a click on a name shows that tool again. */
export function HiddenDrawer({ hidden, onShow }: { hidden: UsageLimits[]; onShow: (key: string) => void }) {
  if (hidden.length === 0) return null;
  return (
    <p className="px-2.5 py-1.5 text-fine text-ink-3">
      Hidden:{" "}
      {hidden.map((l, i) => (
        <span key={limitKey(l)}>
          {i > 0 && ", "}
          <button
            type="button"
            title={`Show ${l.title}`}
            onClick={() => onShow(limitKey(l))}
            className="rounded-control text-ink-2 underline-offset-2 hover:text-ink hover:underline"
          >
            {l.title}
          </button>
        </span>
      ))}
    </p>
  );
}
