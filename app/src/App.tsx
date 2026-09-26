import { useCallback, useEffect, useMemo, useState } from "react";
import { Header } from "./components/Header";
import { EmptyState } from "./components/EmptyState";
import { PortRowItem } from "./components/PortRow";
import { usePorts } from "./hooks/usePorts";
import { hideWindow, rescan, setPinned } from "./lib/ipc";
import { rowId, type PortRow } from "./types";

function matches(row: PortRow, query: string): boolean {
  if (!query) return true;
  const q = query.toLowerCase();
  const d = row.display;
  return [
    String(row.key.port),
    d.title,
    d.project ?? "",
    d.framework ?? "",
    d.branch ?? "",
    d.agent ?? "",
    row.entry.process_name,
    String(row.key.pid),
  ].some((s) => s.toLowerCase().includes(q));
}

export function App() {
  const { rows, takenAtMs, error, ready } = usePorts();
  const [query, setQuery] = useState("");
  const [showAll, setShowAll] = useState(false);
  const [pinned, setPinnedState] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);

  const visible = useMemo(
    () =>
      rows.filter(
        (r) => (showAll || !r.entry.classification.hidden_by_default) && matches(r, query),
      ),
    [rows, showAll, query],
  );
  const hiddenCount = rows.length - rows.filter((r) => !r.entry.classification.hidden_by_default).length;

  const togglePin = useCallback(() => {
    const next = !pinned;
    setPinnedState(next);
    void setPinned(next);
  }, [pinned]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        if (selected) setSelected(null);
        else if (query) setQuery("");
        else void hideWindow();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [query, selected]);

  return (
    <div className="flex h-full flex-col overflow-hidden rounded-xl border border-black/10 bg-white/95 text-slate-900 shadow-2xl backdrop-blur-xl dark:border-white/10 dark:bg-slate-900/95 dark:text-slate-100">
      <Header
        count={visible.length}
        query={query}
        onQuery={setQuery}
        showAll={showAll}
        hiddenCount={hiddenCount}
        onToggleShowAll={() => setShowAll((v) => !v)}
        pinned={pinned}
        onTogglePin={togglePin}
        onRescan={() => void rescan()}
      />

      {error && (
        <div className="mx-3 mt-2 rounded-md bg-red-50 px-3 py-2 text-xs text-red-700 dark:bg-red-950/60 dark:text-red-300">
          {error}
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
                  ? `${hiddenCount} system or editor port${hiddenCount === 1 ? "" : "s"} hidden.`
                  : "Start a dev server and it shows up here."
            }
          />
        ) : (
          <ul className="flex flex-col gap-1 pt-1">
            {visible.map((row) => {
              const id = rowId(row.key);
              return (
                <PortRowItem
                  key={id}
                  row={row}
                  expanded={selected === id}
                  onToggle={() => setSelected((s) => (s === id ? null : id))}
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
