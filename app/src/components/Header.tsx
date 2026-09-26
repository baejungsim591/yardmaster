import { useRef } from "react";
import { Icon } from "./icons";
import { IconButton, Kbd } from "./ui";

interface Props {
  name: string;
  count: number;
  query: string;
  onQuery: (q: string) => void;
  showAll: boolean;
  hiddenCount: number;
  onToggleShowAll: () => void;
  pinned: boolean;
  onTogglePin: () => void;
  onRescan: () => void;
  settingsOpen: boolean;
  onToggleSettings: () => void;
}

export function Header(p: Props) {
  const input = useRef<HTMLInputElement>(null);

  return (
    <header className="flex flex-col gap-2 px-3 pt-3.5 pb-2">
      <div className="flex items-center gap-2">
        <span className="flex items-center gap-1.5">
          <span className="text-accent" aria-hidden>
            <Icon.Power />
          </span>
          <span className="text-[13px] font-semibold tracking-[-0.01em] text-ink">{p.name}</span>
        </span>
        <span
          className="tnum rounded-badge bg-wash px-1.5 py-px font-mono text-[11px] font-medium text-ink-2"
          title={`${p.count} listening`}
        >
          {p.count}
        </span>
        <div className="flex-1" />
        <IconButton
          label={p.showAll ? "Hide system and editor ports" : `Show ${p.hiddenCount} hidden`}
          active={p.showAll}
          onClick={p.onToggleShowAll}
        >
          <Icon.Eye off={!p.showAll} />
        </IconButton>
        <IconButton label="Rescan now (⌘R)" onClick={p.onRescan}>
          <Icon.Refresh />
        </IconButton>
        <IconButton label={p.pinned ? "Let it close on blur" : "Keep open"} active={p.pinned} onClick={p.onTogglePin}>
          <Icon.Pin />
        </IconButton>
        <IconButton label="Settings (⌘,)" active={p.settingsOpen} onClick={p.onToggleSettings}>
          <Icon.Gear />
        </IconButton>
      </div>

      <label className="group relative block">
        <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-ink-3 transition-colors group-focus-within:text-ink-2">
          <Icon.Search />
        </span>
        <input
          ref={input}
          type="search"
          value={p.query}
          onChange={(e) => p.onQuery(e.target.value)}
          placeholder="Filter, or type  kill 3000 · open 5173"
          autoFocus
          spellCheck={false}
          autoCorrect="off"
          autoCapitalize="off"
          className="h-8 w-full rounded-control bg-field pr-9 pl-8 text-[12.5px] text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
        />
        <span className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 opacity-70 transition-opacity group-focus-within:opacity-0">
          <Kbd>⌘F</Kbd>
        </span>
      </label>
    </header>
  );
}
