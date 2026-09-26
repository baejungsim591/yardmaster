import { Icon, OpenerIcon } from "../components/icons";
import type { MenuItem } from "../components/ContextMenu";
import {
  copyText,
  explainOpen,
  explainPrompt,
  openIn,
  openInBrowser,
  revealCwd,
  toggleHidden,
  togglePin,
} from "./ipc";
import { ASSISTANT_NAMES, SEARCH_ENGINE_NAMES, type AppSettings, type Opener, type PortRow } from "../types";

/**
 * Every non-destructive action a row offers, in display order. Shared by the detail
 * panel and the context menu so the two never drift apart. Stop is handled separately
 * because it has a confirmation flow.
 */
export function rowActions(
  row: PortRow,
  openers: Opener[],
  settings: AppSettings,
  onFlash: (text: string) => void,
): MenuItem[] {
  const { display: d, entry: e, key } = row;
  const items: MenuItem[] = [];

  if (d.url) {
    const url = d.url;
    items.push({
      id: "open",
      label: "Open in browser",
      icon: <Icon.External />,
      shortcut: "⌘O",
      onSelect: () => void openInBrowser(url),
    });
    items.push({
      id: "copy-url",
      label: "Copy URL",
      icon: <Icon.Copy />,
      onSelect: () => void copyText(url).then(() => onFlash("Copied URL")),
    });
  }
  if (d.lan_url) {
    const lan = d.lan_url;
    items.push({
      id: "copy-lan",
      label: "Copy LAN URL",
      icon: <Icon.Globe />,
      onSelect: () => void copyText(lan).then(() => onFlash(`Copied ${lan}`)),
    });
  }
  items.push({
    id: "copy-port",
    label: "Copy port",
    icon: <Icon.Copy />,
    shortcut: "⌘⇧C",
    onSelect: () => void copyText(String(key.port)).then(() => onFlash(`Copied ${key.port}`)),
  });

  const hasFolder = Boolean(e.cwd) && e.cwd_exists;
  if (hasFolder) {
    items.push("separator");
    items.push({
      id: "reveal",
      label: "Reveal folder",
      icon: <Icon.Folder />,
      onSelect: () => void revealCwd(key).catch((err: unknown) => onFlash(String(err))),
    });
    for (const o of openers) {
      items.push({
        id: `open-${o.id}`,
        label: `Open in ${o.name}`,
        icon: <OpenerIcon {...o} />,
        onSelect: () => void openIn(key, o.id).catch((err: unknown) => onFlash(String(err))),
      });
    }
  }

  // "What is this?": a prompt for the clipboard, the configured assistant, or a search.
  items.push("separator");
  items.push({
    id: "explain-copy",
    label: "Copy a prompt about this",
    icon: <Icon.Sparkle />,
    onSelect: () =>
      void explainPrompt(key)
        .then((text) => copyText(text))
        .then(() => onFlash("Prompt copied"))
        .catch((err: unknown) => onFlash(String(err))),
  });
  items.push({
    id: "explain-ask",
    label: `Ask ${ASSISTANT_NAMES[settings.assistant]}`,
    icon: <Icon.Chat />,
    onSelect: () => void explainOpen(key, "assistant").catch((err: unknown) => onFlash(String(err))),
  });
  items.push({
    id: "explain-search",
    label: `Search with ${SEARCH_ENGINE_NAMES[settings.search_engine]}`,
    icon: <Icon.Search />,
    onSelect: () => void explainOpen(key, "search").catch((err: unknown) => onFlash(String(err))),
  });

  items.push("separator");
  items.push({
    id: "pin",
    label: d.pinned ? "Unpin" : "Pin to top",
    icon: <Icon.Star filled={d.pinned} />,
    shortcut: "⌘P",
    onSelect: () => void togglePin(key),
  });
  items.push({
    id: "hide",
    label: d.user_hidden ? "Unhide" : "Hide this port",
    icon: <Icon.Eye off={!d.user_hidden} />,
    onSelect: () => void toggleHidden(key),
  });

  return items;
}

/** Whether Stop may be offered at all (protected rows show a note instead). */
export function canStop(row: PortRow): boolean {
  return !row.entry.classification.protected_by_default && row.entry.same_user;
}
