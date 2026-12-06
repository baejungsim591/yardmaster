import { useRef, useState } from "react";
import { useT } from "../i18n";
import { Switch } from "./ui";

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

const BTN =
  "grid h-5 w-5 place-items-center rounded-control text-ink-3 transition-colors hover:bg-wash-2 hover:text-ink disabled:opacity-30 disabled:hover:bg-transparent";

/** One row of an `OrderList`. */
export interface OrderItem {
  id: string;
  title: string;
  shown: boolean;
}

/** Rows to reorder (drag handle, up, down) and show or hide (a switch). */
export function OrderList({
  items,
  onMove,
  onShow,
  label,
}: {
  items: OrderItem[];
  /** Move the row at `from` to `to` (both indexes into `items`). */
  onMove: (from: number, to: number) => void;
  onShow: (id: string, shown: boolean) => void;
  /** Spoken name of the list, e.g. "Tiles". */
  label: string;
}) {
  const { t: tr } = useT();
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const dragRef = useRef<{ from: number; over: number } | null>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const ids = items.map((t) => t.id);

  const moveTo = (from: number, to: number) => {
    if (from === to || to < 0 || to >= ids.length) return;
    onMove(from, to);
  };

  /** Pointer drag (not HTML drag and drop: the Tauri window intercepts that). */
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
      const row = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-order-row]");
      // Only rows of this list count: another list's rows are ignored.
      const over = row && listRef.current?.contains(row) ? ids.indexOf(row.dataset.orderRow ?? "") : -1;
      if (over >= 0 && dragRef.current && dragRef.current.over !== over) set({ from, over });
    };
    const end = (commit: boolean) => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", cancel);
      const d = dragRef.current;
      set(null);
      if (commit && d) moveTo(d.from, d.over);
    };
    const up = () => end(true);
    const cancel = () => end(false);
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", cancel);
  };

  return (
    <ul ref={listRef} aria-label={label} className="flex flex-col gap-px">
      {items.map((t, i) => (
        <li
          key={t.id}
          data-order-row={t.id}
          className={`flex items-center gap-0.5 rounded-control px-1 ${
            drag && drag.over === i && drag.from !== i ? "bg-accent/15" : ""
          } ${drag?.from === i ? "opacity-50" : ""}`}
        >
          <button
            type="button"
            title={tr("shell.orderList.drag")}
            aria-label={tr("shell.orderList.dragItem", { title: t.title })}
            onPointerDown={startDrag(i)}
            className={`${BTN} touch-none ${drag?.from === i ? "cursor-grabbing" : "cursor-grab"}`}
          >
            <svg {...SVG}>
              <path d="M6 4h.01M10 4h.01M6 8h.01M10 8h.01M6 12h.01M10 12h.01" strokeWidth={2.4} />
            </svg>
          </button>
          <button
            type="button"
            title={tr("shell.orderList.moveUp")}
            aria-label={tr("shell.orderList.moveUpItem", { title: t.title })}
            disabled={i === 0}
            onClick={() => moveTo(i, i - 1)}
            className={BTN}
          >
            <svg {...SVG}>
              <path d="M4 10l4-4 4 4" />
            </svg>
          </button>
          <button
            type="button"
            title={tr("shell.orderList.moveDown")}
            aria-label={tr("shell.orderList.moveDownItem", { title: t.title })}
            disabled={i === ids.length - 1}
            onClick={() => moveTo(i, i + 1)}
            className={BTN}
          >
            <svg {...SVG}>
              <path d="M4 6l4 4 4-4" />
            </svg>
          </button>
          <div className="min-w-0 flex-1 pl-1">
            <Switch label={t.title} checked={t.shown} onChange={(on) => onShow(t.id, on)} />
          </div>
        </li>
      ))}
    </ul>
  );
}
