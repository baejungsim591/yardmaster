import type { AppSettings } from "../types";

/** The sections of the popover's Now tab. A new one is one more line here and one more case in `NowPopover`. */
export type PopoverSectionId = "agents" | "limits" | "tokens" | "disk";

export interface PopoverSectionDef {
  id: PopoverSectionId;
  title: string;
}

/** Every section in default order. */
export const POPOVER_SECTIONS: readonly PopoverSectionDef[] = [
  { id: "agents", title: "Agents" },
  { id: "limits", title: "Limits" },
  { id: "tokens", title: "Tokens today" },
  { id: "disk", title: "Disk" },
];

export interface ArrangedSection {
  def: PopoverSectionDef;
  hidden: boolean;
  collapsed: boolean;
}

type Layout = Pick<AppSettings, "popover_sections" | "popover_sections_hidden" | "popover_sections_collapsed">;

/**
 * Every section in the user's order: the saved ids that exist (once each), then the rest
 * in default order. Unknown ids are ignored.
 */
export function arrangeSections(settings: Layout): ArrangedSection[] {
  const known = new Map(POPOVER_SECTIONS.map((s) => [s.id as string, s]));
  const ids: string[] = [];
  for (const id of settings.popover_sections) if (known.has(id) && !ids.includes(id)) ids.push(id);
  for (const s of POPOVER_SECTIONS) if (!ids.includes(s.id)) ids.push(s.id);
  return ids.flatMap((id) => {
    const def = known.get(id);
    return def
      ? [
          {
            def,
            hidden: settings.popover_sections_hidden.includes(id),
            collapsed: settings.popover_sections_collapsed.includes(id),
          },
        ]
      : [];
  });
}

/** `list` without `id` when `on`, with it (once, at the end) when not. */
export function toggled(list: string[], id: string, on: boolean): string[] {
  const rest = list.filter((x) => x !== id);
  return on ? rest : [...rest, id];
}
