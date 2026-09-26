interface Props {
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
  return (
    <header className="flex flex-col gap-2 px-3 pt-3 pb-2">
      <div className="flex items-center gap-2">
        <span className="text-sm font-semibold tracking-tight">PortKit</span>
        <span className="rounded-full bg-sky-100 px-1.5 py-0.5 text-[11px] font-medium text-sky-700 dark:bg-sky-900/50 dark:text-sky-300">
          {p.count}
        </span>
        <div className="flex-1" />
        <IconButton
          label={p.showAll ? "Hide system and editor ports" : `Show ${p.hiddenCount} hidden`}
          active={p.showAll}
          onClick={p.onToggleShowAll}
        >
          <EyeIcon off={!p.showAll} />
        </IconButton>
        <IconButton label="Rescan" onClick={p.onRescan}>
          <RefreshIcon />
        </IconButton>
        <IconButton label={p.pinned ? "Unpin" : "Keep open"} active={p.pinned} onClick={p.onTogglePin}>
          <PinIcon />
        </IconButton>
        <IconButton label="Settings (⌘,)" active={p.settingsOpen} onClick={p.onToggleSettings}>
          <GearIcon />
        </IconButton>
      </div>
      <input
        type="search"
        value={p.query}
        onChange={(e) => p.onQuery(e.target.value)}
        placeholder="Filter by port, project, branch, agent…"
        autoFocus
        spellCheck={false}
        className="w-full rounded-md border border-black/10 bg-black/5 px-2.5 py-1.5 text-xs outline-none placeholder:text-slate-400 focus:border-sky-400 focus:bg-white dark:border-white/10 dark:bg-white/5 dark:focus:bg-slate-800"
      />
    </header>
  );
}

interface IconButtonProps {
  label: string;
  active?: boolean;
  onClick: () => void;
  children: React.ReactNode;
}

export function IconButton({ label, active = false, onClick, children }: IconButtonProps) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={active}
      onClick={onClick}
      className={`grid h-7 w-7 place-items-center rounded-md transition-colors hover:bg-black/5 dark:hover:bg-white/10 ${
        active ? "text-sky-600 dark:text-sky-400" : "text-slate-500 dark:text-slate-400"
      }`}
    >
      {children}
    </button>
  );
}

const stroke = {
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round",
  strokeLinejoin: "round",
} as const;

function EyeIcon({ off }: { off: boolean }) {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" {...stroke}>
      <path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6S2 12 2 12Z" />
      <circle cx="12" cy="12" r="3" />
      {off && <path d="M4 4l16 16" />}
    </svg>
  );
}

function RefreshIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" {...stroke}>
      <path d="M20 12a8 8 0 1 1-2.3-5.7" />
      <path d="M20 4v5h-5" />
    </svg>
  );
}

function PinIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" {...stroke}>
      <path d="M9 4h6l-1 6 3 3v2H7v-2l3-3-1-6Z" />
      <path d="M12 15v6" />
    </svg>
  );
}

function GearIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" {...stroke}>
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z" />
    </svg>
  );
}
