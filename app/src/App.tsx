import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Header } from "./components/Header";
import { EmptyState } from "./components/EmptyState";
import { PortRowItem } from "./components/PortRow";
import { Settings } from "./components/Settings";
import { useConfig } from "./hooks/useConfig";
import { usePorts } from "./hooks/usePorts";
import { copyText, hideWindow, openInBrowser, rescan, setPinned, togglePin } from "./lib/ipc";
import { rowId, type PortRow } from "./types";

function matches(row: PortRow, query: string): boolean {
  if (!query) return true;
  const q = query.toLowerCase();
  const d = row.display;
  return [
    String(row.key.port),
    d.title,
    d.label ?? "",
    d.project ?? "",
    d.framework ?? "",
    d.branch ?? "",
    d.agent ?? "",
    row.entry.process_name,
    String(row.key.pid),
  ].some((s) => s.toLowerCase().includes(q));
}

function isShown(row: PortRow): boolean {
  return !row.entry.classification.hidden_by_default && !row.display.user_hidden;
}

export function App() {
  const { rows, takenAtMs, error, ready, config: liveConfig } = usePorts();
  const config = useConfig(liveConfig);
  const [query, setQuery] = useState("");
  const [showAllOverride, setShowAllOverride] = useState<boolean | null>(null);
  const [pinned, setPinnedState] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [view, setView] = useState<"list" | "settings">("list");
  const listRef = useRef<HTMLUListElement>(null);

  const showAll = showAllOverride ?? config.config.app.show_hidden;

  const visible = useMemo(
    () => rows.filter((r) => (showAll || isShown(r)) && matches(r, query)),
    [rows, showAll, query],
  );
  const hiddenCount = rows.length - rows.filter(isShown).length;
  const pinnedCount = visible.filter((r) => r.display.pinned).length;

  // Keep the selection on an existing row.
  useEffect(() => {
    if (selected && !visible.some((r) => rowId(r.key) === selected)) {
      setSelected(visible[0] ? rowId(visible[0].key) : null);
    }
  }, [visible, selected]);

  useEffect(() => {
    if (!selected) return;
    listRef.current
      ?.querySelector(`[data-row="${selected}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [selected]);

  const togglePinWindow = useCallback(() => {
    const next = !pinned;
    setPinnedState(next);
    void setPinned(next);
  }, [pinned]);

  const move = useCallback(
    (delta: number) => {
      if (visible.length === 0) return;
      const idx = visible.findIndex((r) => rowId(r.key) === selected);
      const next = idx === -1 ? (delta > 0 ? 0 : visible.length - 1) : (idx + delta + visible.length) % visible.length;
      const row = visible[next];
      if (row) setSelected(rowId(row.key));
    },
    [visible, selected],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      const current = visible.find((r) => rowId(r.key) === selected);

      if (e.key === "Escape") {
        e.preventDefault();
        if (view === "settings") setView("list");
        else if (expanded) setExpanded(null);
        else if (query) setQuery("");
        else void hideWindow();
        return;
      }
      if (mod && e.key === ",") {
        e.preventDefault();
        setView((v) => (v === "settings" ? "list" : "settings"));
        return;
      }
      if (view !== "list") return;

      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        move(e.key === "ArrowDown" ? 1 : -1);
      } else if (e.key === "Enter" && current) {
        e.preventDefault();
        const id = rowId(current.key);
        setExpanded((x) => (x === id ? null : id));
      } else if (mod && e.key.toLowerCase() === "o" && current?.display.url) {
        e.preventDefault();
        void openInBrowser(current.display.url);
      } else if (mod && e.shiftKey && e.key.toLowerCase() === "c" && current) {
        e.preventDefault();
        void copyText(String(current.key.port));
      } else if (mod && e.key.toLowerCase() === "p" && current) {
        e.preventDefault();
        void togglePin(current.key);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [query, selected, expanded, view, visible, move]);

  let pinnedHeaderShown = false;
  let restHeaderShown = false;

  return (
    <div className="flex h-full flex-col overflow-hidden rounded-xl border border-black/10 bg-white/95 text-slate-900 shadow-2xl backdrop-blur-xl dark:border-white/10 dark:bg-slate-900/95 dark:text-slate-100">
      <Header
        count={visible.length}
        query={query}
        onQuery={(q) => {
          setQuery(q);
          setView("list");
        }}
        showAll={showAll}
        hiddenCount={hiddenCount}
        onToggleShowAll={() => setShowAllOverride(!showAll)}
        pinned={pinned}
        onTogglePin={togglePinWindow}
        onRescan={() => void rescan()}
        settingsOpen={view === "settings"}
        onToggleSettings={() => setView((v) => (v === "settings" ? "list" : "settings"))}
      />

      {view === "settings" ? (
        <Settings payload={config} onClose={() => setView("list")} />
      ) : (
        <>
          {error && (
            <div className="mx-3 mt-2 rounded-md bg-red-50 px-3 py-2 text-xs text-red-700 dark:bg-red-950/60 dark:text-red-300">
              {error}
            </div>
          )}
          {config.error && (
            <div className="mx-3 mt-2 rounded-md bg-amber-50 px-3 py-2 text-xs text-amber-800 dark:bg-amber-950/60 dark:text-amber-300">
              Config not saved: {config.error}
            </div>
          )}

          <main className="scroll flex-1 overflow-y-auto px-2 pb-2">
            {!ready ? (
              <EmptyState title="Scanning…" hint="Reading the socket table." />
            ) : visible.length === 0 ? (
              <EmptyState
                title={query ? "No matches" : "Nothing listening"}
                hint={
                  query
                    ? "Try a port number, project, or branch."
                    : hiddenCount > 0
                      ? `${hiddenCount} hidden port${hiddenCount === 1 ? "" : "s"}.`
                      : "Start a dev server and it shows up here."
                }
              />
            ) : (
              <ul ref={listRef} className="flex flex-col gap-1 pt-1">
                {visible.map((row) => {
                  const id = rowId(row.key);
                  let header: string | null = null;
                  if (pinnedCount > 0 && row.display.pinned && !pinnedHeaderShown) {
                    pinnedHeaderShown = true;
                    header = "Pinned";
                  } else if (pinnedCount > 0 && !row.display.pinned && !restHeaderShown) {
                    restHeaderShown = true;
                    header = "Listening";
                  }
                  return (
                    <PortRowItem
                      key={id}
                      row={row}
                      header={header}
                      selected={selected === id}
                      expanded={expanded === id}
                      onSelect={() => setSelected(id)}
                      onToggle={() => {
                        setSelected(id);
                        setExpanded((x) => (x === id ? null : id));
                      }}
                    />
                  );
                })}
              </ul>
            )}
          </main>

          <footer className="flex items-center justify-between border-t border-black/5 px-3 py-1.5 text-[11px] text-slate-500 dark:border-white/10 dark:text-slate-400">
            <span>
              {rows.length} listening{hiddenCount > 0 && !showAll ? ` · ${hiddenCount} hidden` : ""}
            </span>
            <UpdatedAgo at={takenAtMs} />
          </footer>
        </>
      )}
    </div>
  );
}

function UpdatedAgo({ at }: { at: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  if (!at) return <span />;
  const s = Math.max(0, Math.round((now - at) / 1000));
  return <span>{s < 2 ? "just now" : `${s}s ago`}</span>;
}
