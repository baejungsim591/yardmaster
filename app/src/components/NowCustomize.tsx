import { updateSettings } from "../lib/ipc";
import type { AppSettings } from "../types";
import { Icon } from "./icons";
import { AnchoredMenu } from "./NowMenu";
import { arrangeTiles } from "./NowTiles";
import { OrderList } from "./OrderList";
import { Button, Switch } from "./ui";

/** The header's Customize button: which tiles show, in what order, and the popover's Now tab. */
export function NowCustomize({ settings }: { settings: AppSettings }) {
  const save = (patch: Partial<AppSettings>) => void updateSettings({ ...settings, ...patch }).catch(() => undefined);
  const tiles = arrangeTiles(settings);
  const ids = tiles.map((t) => t.def.id);
  const customised = settings.now_tiles.length > 0 || settings.now_tiles_hidden.length > 0;

  const moveTo = (from: number, to: number) => {
    const next = [...ids];
    const [moved] = next.splice(from, 1);
    if (moved === undefined) return;
    next.splice(to, 0, moved);
    save({ now_tiles: next });
  };

  return (
    <AnchoredMenu label="Customize Now" icon={<Icon.Sliders />} width={320}>
      {() => (
        <div className="flex flex-col gap-1">
          <span className="px-1 text-fine text-ink-3">Tiles</span>
          <OrderList
            label="Tiles"
            items={tiles.map((t) => ({ id: t.def.id, title: t.def.title, shown: !t.hidden }))}
            onMove={moveTo}
            onShow={(id, on) =>
              save({
                now_tiles_hidden: on
                  ? settings.now_tiles_hidden.filter((x) => x !== id)
                  : [...settings.now_tiles_hidden.filter((x) => x !== id), id],
              })
            }
          />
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
