import { useRef, useState } from "react";
import { updateSettings } from "../lib/ipc";
import type { AppSettings } from "../types";
import { Icon } from "./icons";
import { AnchoredMenu } from "./NowMenu";
import { arrangeTiles } from "./NowTiles";
import { Button, Switch } from "./ui";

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

/** The header's Customize button: which tiles show, in what order, and the popover's Now tab. */
export function NowCustomize({ settings }: { settings: AppSettings }) {
  const save = (patch: Partial<AppSettings>) => void updateSettings({ ...settings, ...patch }).catch(() => undefined);
  const tiles = arrangeTiles(settings);
  const ids = tiles.map((t) => t.def.id);
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const dragRef = useRef<{ from: number; over: number } | null>(null);
  const customised = settings.now_tiles.length > 0 || settings.now_tiles_hidden.length > 0;

  const moveTo = (from: number, to: number) => {
    if (from === to || to < 0 || to >= ids.length) return;
    const next = [...ids];
    const [moved] = next.splice(from, 1);
    if (moved === undefined) return;
    next.splice(to, 0, moved);
    save({ now_tiles: next });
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
      const row = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-tile-row]");
      const over = row ? ids.indexOf(row.dataset.tileRow ?? "") : -1;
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
    <AnchoredMenu label="Customize Now" icon={<Icon.Sliders />} width={320}>
      {() => (
        <div className="flex flex-col gap-1">
          <span className="px-1 text-fine text-ink-3">Tiles</span>
          <ul className="flex flex-col gap-px">
            {tiles.map((t, i) => (
              <li
                key={t.def.id}
                data-tile-row={t.def.id}
                className={`flex items-center gap-0.5 rounded-control px-1 ${
                  drag && drag.over === i && drag.from !== i ? "bg-accent/15" : ""
                } ${drag?.from === i ? "opacity-50" : ""}`}
              >
                <button
                  type="button"
                  title="Drag to reorder"
                  aria-label={`Drag ${t.def.title} to reorder`}
                  onPointerDown={startDrag(i)}
                  className={`${BTN} touch-none ${drag?.from === i ? "cursor-grabbing" : "cursor-grab"}`}
                >
                  <svg {...SVG}>
                    <path d="M6 4h.01M10 4h.01M6 8h.01M10 8h.01M6 12h.01M10 12h.01" strokeWidth={2.4} />
                  </svg>
                </button>
                <button
                  type="button"
                  title="Move up"
                  aria-label={`Move ${t.def.title} up`}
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
                  title="Move down"
                  aria-label={`Move ${t.def.title} down`}
                  disabled={i === ids.length - 1}
                  onClick={() => moveTo(i, i + 1)}
                  className={BTN}
                >
                  <svg {...SVG}>
                    <path d="M4 6l4 4 4-4" />
                  </svg>
                </button>
                <div className="min-w-0 flex-1 pl-1">
                  <Switch
                    label={t.def.title}
                    checked={!t.hidden}
                    onChange={(on) =>
                      save({
                        now_tiles_hidden: on
                          ? settings.now_tiles_hidden.filter((x) => x !== t.def.id)
                          : [...settings.now_tiles_hidden.filter((x) => x !== t.def.id), t.def.id],
                      })
                    }
                  />
                </div>
              </li>
            ))}
          </ul>
          <div className="mt-1 border-t border-line pt-1.5">
            <Switch
              label="Pin a summary to the menu bar popover"
              hint="Adds a Now tab first in the popover."
              checked={settings.popover_now}
              onChange={(v) => save({ popover_now: v })}
            />
          </div>
          <div className="flex justify-end pt-1">
            <Button
              size="sm"
              variant="ghost"
              disabled={!customised}
              onClick={() => save({ now_tiles: [], now_tiles_hidden: [] })}
            >
              Reset layout
            </Button>
          </div>
        </div>
      )}
    </AnchoredMenu>
  );
}
