import { useRef, type ReactNode } from "react";
import { Icon, Mark } from "./icons";
import { IconButton, Kbd } from "./ui";

interface Props {
  /** Brand name in the popover, view title in the main window. */
  name: string;
  /** Show the brand mark before the name. */
  brand: boolean;
  /** Badge after the name; omitted when the tabs carry the counts. */
  count?: number | undefined;
  /** Under the brand row (popover tabs). */
  tabs?: ReactNode | undefined;
  /** The filter field; hidden on views with nothing to filter. */
  search?: boolean;
  placeholder?: string | undefined;
  query: string;
  onQuery: (q: string) => void;
  showAll: boolean;
  hiddenCount: number;
  /** The eye: only where ports are listed. */
  onToggleShowAll?: (() => void) | undefined;
  pinned: boolean;
  /** Popover only; the main window does not close on blur. */
  onTogglePin?: (() => void) | undefined;
  onRescan: () => void;
  /** Popover only: open the main window. */
  onOpenWindow?: (() => void) | undefined;
  settingsOpen: boolean;
  /** Popover only; the main window has a Settings tab. */
  onToggleSettings?: (() => void) | undefined;
  /** Popover only: open the command palette. */
  onOpenPalette?: (() => void) | undefined;
  /** Extra buttons before the rescan one (the Now tab's Customize menu). */
  actions?: ReactNode;
}

export function Header(p: Props) {
  const input = useRef<HTMLInputElement>(null);

  return (
    <header className="flex flex-col gap-2 px-3 pt-3.5 pb-2">
      <div className="flex items-center gap-2">
        <span className="flex items-center gap-1.5">
          {p.brand && (
            <span className="text-ink" aria-hidden>
              <Mark accent />
            </span>
          )}
          <span className="text-title font-semibold tracking-[-0.01em] text-ink">{p.name}</span>
        </span>
        {p.count !== undefined && (
          <span
            className="tnum rounded-badge bg-wash px-1.5 py-px font-mono text-fine font-medium text-ink-2"
            title={`${p.count} listening`}
          >
            {p.count}
          </span>
        )}
        <div className="flex-1" />
        {p.actions}
        {p.onOpenPalette && (
          <IconButton label="Commands (⌘K)" onClick={p.onOpenPalette}>
            <Icon.Search />
          </IconButton>
        )}
        {p.onToggleShowAll && (
          <IconButton
            label={p.showAll ? "Hide system and editor ports" : `Show ${p.hiddenCount} hidden`}
            active={p.showAll}
            onClick={p.onToggleShowAll}
          >
            <Icon.Eye off={!p.showAll} />
          </IconButton>
        )}
        <IconButton label="Rescan now (⌘R)" onClick={p.onRescan}>
          <Icon.Refresh />
        </IconButton>
        {p.onTogglePin && (
          <IconButton label={p.pinned ? "Let it close on blur" : "Keep open"} active={p.pinned} onClick={p.onTogglePin}>
            <Icon.Pin />
          </IconButton>
        )}
        {p.onOpenWindow && (
          <IconButton label="Open window: sessions and disk use" onClick={p.onOpenWindow}>
            <Icon.Window />
          </IconButton>
        )}
        {p.onToggleSettings && (
          <IconButton label="Settings (⌘,)" active={p.settingsOpen} onClick={p.onToggleSettings}>
            <Icon.Gear />
          </IconButton>
        )}
      </div>

      {p.tabs}

      {p.search !== false && (
        <label className="group relative block">
          <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-ink-3 transition-colors group-focus-within:text-ink-2">
            <Icon.Search />
          </span>
          <input
            ref={input}
            type="search"
            value={p.query}
            onChange={(e) => p.onQuery(e.target.value)}
            placeholder={p.placeholder ?? "Filter, or type  kill 3000 · open 5173"}
            autoFocus
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            className="h-8 w-full rounded-control bg-field pr-9 pl-8 text-body text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
          />
          <span className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 opacity-70 transition-opacity group-focus-within:opacity-0">
            <Kbd>⌘F</Kbd>
          </span>
        </label>
      )}
    </header>
  );
}
