import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { AgentsSection, agentsMatching, EndedSection, endedMatching } from "./components/AgentsSection";
import { ContextMenu } from "./components/ContextMenu";
import { DiskTab } from "./components/DiskTab";
import { EmptyState } from "./components/EmptyState";
import { Header } from "./components/Header";
import { LimitsPanel } from "./components/LimitsPanel";
import { Icon } from "./components/icons";
import { TokensPanel } from "./components/TokensPanel";
import { PortRowItem } from "./components/PortRow";
import { Settings } from "./components/Settings";
import { Button, SectionLabel, SkeletonRows, TabBar } from "./components/ui";
import { useAppearance } from "./hooks/useAppearance";
import { useConfig } from "./hooks/useConfig";
import { usePorts } from "./hooks/usePorts";
import { canStop, rowActions } from "./lib/actions";
import {
  copyText,
  hideWindow,
  listOpeners,
  openDashboard,
  openInBrowser,
  quitApp,
  rescan,
  setPinned,
  stopAllDev,
  stopPort,
  toggleHidden,
  togglePin,
} from "./lib/ipc";
import { rowId, type ConfigPayload, type Opener, type PortRow } from "./types";
import { keys } from "./lib/keys";

/** Placeholder brand name; one place to change before launch. */
export const APP_NAME = "Yardmaster";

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

/** Shown by default: not a system/editor port and not hidden by the user. */
export function isShown(row: PortRow): boolean {
  return !row.entry.classification.hidden_by_default && !row.display.user_hidden;
}

/** `kill 3000`, `open 5173`, `copy 8080`, `pin 3000`, `hide 5000` typed into the filter. */
const COMMAND = /^(kill|stop|open|copy|pin|hide)\s+(\d{1,5})$/i;

/** The popover's tabs, in ⌘1 to ⌘5 order. */
type PopoverTab = "limits" | "sessions" | "ports" | "tokens" | "disk";
const POPOVER_TABS: PopoverTab[] = ["limits", "sessions", "ports", "tokens", "disk"];
/** Tabs with no list to filter: the search field is hidden there. */
const NO_SEARCH: PopoverTab[] = ["limits", "tokens", "disk"];

interface Menu {
  x: number;
  y: number;
  row: PortRow;
}

/** The tray popover: owns the port subscription and the appearance for its window. */
export function App() {
  const ports = usePorts();
  const config = useConfig(ports.config);
  useAppearance(config.config.app);
  return <PortsView ports={ports} config={config} mode="popover" />;
}

interface PortsViewProps {
  ports: ReturnType<typeof usePorts>;
  config: ConfigPayload;
  /**
   * `popover`: translucent panel with arrow, pin, settings, quit; Escape hides it.
   * `window`: the main window's Now tab; chrome, settings, and quit belong to the window.
   */
  mode: "popover" | "window";
  /** Window mode: open the window's Settings tab (gear button, ⌘,). */
  onOpenSettings?: () => void;
  /** Window mode: the summary row above the sessions and ports columns. */
  summary?: ReactNode;
}

/** Port list, filter, detail, and footer. Shared by the popover and the main window. */
export function PortsView({ ports, config, mode, onOpenSettings, summary }: PortsViewProps) {
  const { rows, takenAtMs, error, ready, anchor, navigate, clearNavigate, agents, limits } = ports;
  const settings = config.config.app;
  const popover = mode === "popover";
  const [query, setQuery] = useState("");
  const [showAllOverride, setShowAllOverride] = useState<boolean | null>(null);
  const [pinned, setPinnedState] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [view, setView] = useState<"list" | "settings">("list");
  // Popover only; kept while the app runs, not saved.
  const [tab, setTab] = useState<PopoverTab>("limits");
  const onPorts = !popover || tab === "ports";
  const [flash, setFlash] = useState<string | null>(null);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [openers, setOpeners] = useState<Opener[]>([]);
  const [stopAll, setStopAll] = useState<"idle" | "confirm" | "working">("idle");
  const listRef = useRef<HTMLUListElement>(null);

  const showAll = showAllOverride ?? settings.show_hidden;
  const command = query.match(COMMAND);

  const visible = useMemo(() => {
    if (command?.[2]) {
      const port = Number(command[2]);
      return rows.filter((r) => r.key.port === port);
    }
    return rows.filter((r) => (showAll || isShown(r)) && matches(r, query));
  }, [rows, showAll, query, command]);
  const hiddenCount = rows.length - rows.filter(isShown).length;
  const pinnedCount = visible.filter((r) => r.display.pinned).length;
  const sessionsShown = agentsMatching(agents, query) + endedMatching(agents, query);
  const live = agents?.rows.length ?? 0;
  const waiting = agents?.waiting ?? 0;
  const stoppable = rows.filter((r) => isShown(r) && canStop(r));

  useEffect(() => {
    listOpeners()
      .then(setOpeners)
      .catch(() => setOpeners([]));
  }, []);

  // Tray "Settings…" targets the popover; the main window has its own Settings tab.
  useEffect(() => {
    if (navigate && popover) {
      setView(navigate.view);
      clearNavigate();
    }
  }, [navigate, clearNavigate, popover]);

  const toggleSettings = useCallback(() => {
    if (onOpenSettings) onOpenSettings();
    else setView((v) => (v === "settings" ? "list" : "settings"));
  }, [onOpenSettings]);

  useEffect(() => {
    if (selected && !visible.some((r) => rowId(r.key) === selected)) {
      setSelected(visible[0] ? rowId(visible[0].key) : null);
    }
  }, [visible, selected]);

  useEffect(() => {
    if (!selected) return;
    listRef.current?.querySelector(`[data-row="${selected}"]`)?.scrollIntoView({ block: "nearest" });
  }, [selected]);

  useEffect(() => {
    if (!flash) return;
    const t = setTimeout(() => setFlash(null), 2200);
    return () => clearTimeout(t);
  }, [flash]);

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

  const runCommand = useCallback(
    (verb: string, port: number) => {
      const target = rows.find((r) => r.key.port === port);
      if (!target) {
        setFlash(`Nothing on ${port}`);
        return;
      }
      const v = verb.toLowerCase();
      if (v === "kill" || v === "stop") {
        if (!canStop(target)) {
          setFlash(`${target.entry.process_name} is protected`);
        } else {
          stopPort(target.key, false)
            .then((r) => setFlash(`${target.entry.process_name}: ${r.outcome.state.replace("_", " ")}`))
            .catch((e: unknown) => setFlash(String(e)));
        }
      } else if (v === "open" && target.display.url) {
        void openInBrowser(target.display.url);
      } else if (v === "copy") {
        void copyText(String(port)).then(() => setFlash(`Copied ${port}`));
      } else if (v === "pin") {
        void togglePin(target.key);
      } else if (v === "hide") {
        void toggleHidden(target.key);
      }
      setQuery("");
    },
    [rows],
  );

  const runStopAll = useCallback(() => {
    setStopAll("working");
    stopAllDev(false)
      .then((reports) => {
        const ok = reports.filter((r) => ["terminated", "forced", "already_gone"].includes(r.outcome.state)).length;
        setFlash(`Stopped ${ok} of ${reports.length}`);
      })
      .catch((e: unknown) => setFlash(String(e)))
      .finally(() => setStopAll("idle"));
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (menu) return; // the menu owns Escape while open
      const mod = e.metaKey || e.ctrlKey;
      const current = visible.find((r) => rowId(r.key) === selected);
      const inField = (e.target as HTMLElement | null)?.tagName === "INPUT";

      if (e.key === "Escape") {
        e.preventDefault();
        if (stopAll === "confirm") setStopAll("idle");
        else if (view === "settings") setView("list");
        else if (expanded) setExpanded(null);
        else if (query) setQuery("");
        else if (popover) void hideWindow();
        return;
      }
      if (mod && e.key === ",") {
        e.preventDefault();
        toggleSettings();
        return;
      }
      if (mod && e.key.toLowerCase() === "r") {
        e.preventDefault();
        void rescan();
        return;
      }
      if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        if (popover && NO_SEARCH.includes(tab)) setTab("ports");
        requestAnimationFrame(() =>
          (document.querySelector('input[type="search"]') as HTMLInputElement | null)?.focus(),
        );
        return;
      }
      const tabIndex = popover && mod && !e.shiftKey ? ["1", "2", "3", "4", "5"].indexOf(e.key) : -1;
      const nextTab = POPOVER_TABS[tabIndex];
      if (nextTab) {
        e.preventDefault();
        setTab(nextTab);
        setView("list");
        return;
      }
      if (view !== "list" || !onPorts) return;

      if (mod && e.shiftKey && e.key.toLowerCase() === "k" && stoppable.length > 0) {
        e.preventDefault();
        setStopAll("confirm");
        return;
      }
      if (e.key === "Enter" && command?.[1] && command[2]) {
        e.preventDefault();
        runCommand(command[1], Number(command[2]));
        return;
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        move(e.key === "ArrowDown" ? 1 : -1);
      } else if (e.key === "Enter" && current && !(inField && query && !command)) {
        e.preventDefault();
        const id = rowId(current.key);
        setExpanded((x) => (x === id ? null : id));
      } else if (mod && e.key.toLowerCase() === "o" && current?.display.url) {
        e.preventDefault();
        void openInBrowser(current.display.url);
      } else if (mod && e.shiftKey && e.key.toLowerCase() === "c" && current) {
        e.preventDefault();
        void copyText(String(current.key.port)).then(() => setFlash(`Copied ${current.key.port}`));
      } else if (mod && e.key.toLowerCase() === "p" && current) {
        e.preventDefault();
        void togglePin(current.key);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [query, selected, expanded, view, visible, move, command, runCommand, menu, stopAll, stoppable.length, popover, toggleSettings, tab, onPorts]);

  let pinnedHeaderShown = false;
  let restHeaderShown = false;
  const arrowX = popover ? anchor.arrow_x : null;
  const emptyHint = query
    ? "Try a port number, project, branch, or agent name."
    : hiddenCount > 0
      ? `${hiddenCount} system or hidden port${hiddenCount === 1 ? " is" : "s are"} tucked away. Use the eye to show them.`
      : "Start a dev server and it shows up here within a couple of seconds.";

  const portsList = !ready ? (
    <SkeletonRows />
  ) : visible.length === 0 && !popover ? (
    // The window's ports column sits beside the sessions: a quiet line, not a hero.
    <>
      <SectionLabel>Listening</SectionLabel>
      <p className="px-2.5 pt-1 text-meta text-ink-3 [text-wrap:pretty]">
        {query ? "No ports match." : `Nothing listening. ${emptyHint}`}
      </p>
    </>
  ) : visible.length === 0 ? (
    <EmptyState title={query ? "No matches" : "Nothing listening"} hint={emptyHint} />
  ) : (
    <ul ref={listRef} className="flex flex-col gap-px pt-0.5">
      {visible.map((row) => {
        const id = rowId(row.key);
        let header: string | null = null;
        if (pinnedCount > 0 && row.display.pinned && !pinnedHeaderShown) {
          pinnedHeaderShown = true;
          header = "Pinned";
        } else if ((pinnedCount > 0 || !popover) && !row.display.pinned && !restHeaderShown) {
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
            openers={openers}
            settings={settings}
            onSelect={() => setSelected(id)}
            onToggle={() => {
              setSelected(id);
              setExpanded((x) => (x === id ? null : id));
            }}
            onContextMenu={(x, y) => setMenu({ x, y, row })}
            onFlash={setFlash}
          />
        );
      })}
    </ul>
  );

  return (
    <div className={`relative h-full ${popover ? "pt-2" : ""}`}>
      {arrowX !== null && (
        <span className="panel-arrow" style={{ "--arrow-x": `${arrowX}px` } as React.CSSProperties} aria-hidden />
      )}
      <div className={`flex h-full flex-col overflow-hidden text-ink ${popover ? "panel rounded-panel" : ""}`}>
        <Header
          name={popover ? APP_NAME : "Now"}
          brand={popover}
          count={popover ? undefined : visible.length}
          tabs={
            popover && view === "list" ? (
              <TabBar
                label="Show"
                value={tab}
                onChange={setTab}
                tabs={[
                  { value: "limits", label: "Limits", title: keys("Plan limits per tool (⌘1)") },
                  { value: "sessions", label: "Sessions", count: live, title: keys("Agent sessions (⌘2)") },
                  { value: "ports", label: "Ports", count: rows.filter((r) => showAll || isShown(r)).length, title: keys("Listening ports (⌘3)") },
                  { value: "tokens", label: "Tokens", title: keys("Tokens used today (⌘4)") },
                  { value: "disk", label: "Disk", title: keys("Free space and cleanup (⌘5)") },
                ]}
              />
            ) : undefined
          }
          search={!popover || !NO_SEARCH.includes(tab) || view === "settings"}
          placeholder={popover && tab === "sessions" ? "Filter sessions, or type  kill 3000" : undefined}
          query={query}
          onQuery={(q) => {
            setQuery(q);
            setView("list");
            if (popover && COMMAND.test(q)) setTab("ports");
          }}
          showAll={showAll}
          hiddenCount={hiddenCount}
          onToggleShowAll={onPorts ? () => setShowAllOverride(!showAll) : undefined}
          pinned={pinned}
          onTogglePin={popover ? togglePinWindow : undefined}
          onRescan={() => void rescan()}
          onOpenWindow={popover ? () => void openDashboard() : undefined}
          settingsOpen={view === "settings"}
          onToggleSettings={popover ? toggleSettings : undefined}
        />

        {view === "settings" ? (
          <Settings payload={config} onClose={() => setView("list")} />
        ) : (
          <>
            {error && <Notice tone="danger">{error}</Notice>}
            {config.error && <Notice tone="warn">Config not saved: {config.error}</Notice>}
            {command && onPorts && (
              <Notice tone="accent">
                <span className="tnum font-mono">↩</span> {command[1]?.toLowerCase()} port{" "}
                <span className="tnum font-mono">{command[2]}</span>
              </Notice>
            )}

            {popover ? (
              <main className="scroll flex-1 overflow-y-auto px-1.5 pb-1.5">
                {!onPorts ? (
                  tab === "limits" ? (
                    <LimitsPanel limits={limits} settings={settings} />
                  ) : tab === "tokens" ? (
                    <TokensPanel />
                  ) : tab === "disk" ? (
                    <DiskTab />
                  ) : !agents ? (
                    <SkeletonRows />
                  ) : sessionsShown === 0 ? (
                    <EmptyState
                      title={query ? "No matches" : "No agent sessions"}
                      hint={
                        query
                          ? "Try a title, project, or agent name."
                          : "Start a coding agent and it shows up here."
                      }
                    />
                  ) : (
                    <>
                      <AgentsSection agents={agents} query={query} />
                      <EndedSection agents={agents} query={query} />
                    </>
                  )
                ) : (
                  portsList
                )}
              </main>
            ) : (
              // Window: the summary row, then sessions and ports side by side from
              // `lg` (each column scrolls on its own), stacked in one scroll below it.
              <main className="scroll flex-1 overflow-y-auto px-3 pb-1.5 lg:flex lg:flex-col lg:overflow-hidden">
                {summary && <div className="pt-0.5 pb-2 lg:shrink-0">{summary}</div>}
                <div className="lg:grid lg:min-h-0 lg:flex-1 lg:grid-cols-2 lg:gap-4">
                  <div className="scroll lg:min-h-0 lg:overflow-y-auto" aria-label="Agent sessions" role="region">
                    {!agents ? (
                      <SkeletonRows count={2} />
                    ) : sessionsShown === 0 ? (
                      <>
                        <SectionLabel>Agents</SectionLabel>
                        <p className="px-2.5 pt-1 pb-3 text-meta text-ink-3">
                          {query
                            ? "No sessions match."
                            : "No agent running. Start a coding agent and it shows up here."}
                        </p>
                      </>
                    ) : (
                      <>
                        <AgentsSection agents={agents} query={query} />
                        <EndedSection agents={agents} query={query} />
                      </>
                    )}
                  </div>
                  <div className="scroll lg:min-h-0 lg:overflow-y-auto" aria-label="Listening ports" role="region">
                    {portsList}
                  </div>
                </div>
              </main>
            )}

            <footer className="flex h-8 items-center gap-2 border-t border-line px-3 text-fine text-ink-3">
              {!onPorts ? (
                <>
                  <span className="tnum">
                    {live} running{waiting > 0 ? ` · ${waiting} waiting` : ""}
                    {(agents?.ended.length ?? 0) > 0 ? ` · ${agents?.ended.length ?? 0} finished` : ""}
                  </span>
                  {flash && (
                    <>
                      <span aria-hidden>·</span>
                      <span className="rise text-accent-ink">{flash}</span>
                    </>
                  )}
                  <div className="flex-1" />
                  {tab === "limits" && (
                    <Button variant="ghost" title={keys("Read the limits again (⌘R)")} onClick={() => void rescan()}>
                      Refresh
                    </Button>
                  )}
                  <Button onClick={() => void quitApp()} title={keys("Quit (⌘Q)")}>
                    Quit
                  </Button>
                </>
              ) : stopAll === "idle" ? (
                <>
                  <span className="tnum">
                    {rows.length} listening
                    {hiddenCount > 0 && !showAll ? ` · ${hiddenCount} hidden` : ""}
                  </span>
                  <span aria-hidden>·</span>
                  {flash ? <span className="rise text-accent-ink">{flash}</span> : <UpdatedAgo at={takenAtMs} />}
                  <div className="flex-1" />
                  {stoppable.length > 1 && (
                    <Button variant="ghost" title={keys("Stop all dev servers (⌘⇧K)")} onClick={() => setStopAll("confirm")}>
                      Stop all
                    </Button>
                  )}
                  {popover && (
                    <Button onClick={() => void quitApp()} title={keys("Quit (⌘Q)")}>
                      Quit
                    </Button>
                  )}
                </>
              ) : (
                <div className="rise flex w-full items-center gap-2">
                  <span
                    className="flex-1 truncate text-ink-2"
                    title="Protected and hidden ports are left alone."
                  >
                    {stopAll === "working"
                      ? "Stopping…"
                      : `Stop ${stoppable.length} dev server${stoppable.length === 1 ? "" : "s"}?`}
                  </span>
                  {stopAll === "confirm" && (
                    <>
                      <Button onClick={() => setStopAll("idle")}>Cancel</Button>
                      <Button variant="danger" icon={<Icon.Stop />} onClick={runStopAll} autoFocus>
                        Stop all
                      </Button>
                    </>
                  )}
                </div>
              )}
            </footer>
          </>
        )}
      </div>

      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(null)}
          items={[
            ...rowActions(menu.row, openers, settings, setFlash),
            "separator",
            {
              id: "stop",
              label: canStop(menu.row) ? "Stop…" : "Protected",
              icon: <Icon.Stop />,
              danger: true,
              disabled: !canStop(menu.row),
              onSelect: () => {
                setSelected(rowId(menu.row.key));
                setExpanded(rowId(menu.row.key));
              },
            },
          ]}
        />
      )}
    </div>
  );
}

function Notice({ tone, children }: { tone: "danger" | "warn" | "accent"; children: React.ReactNode }) {
  const tones = {
    danger: "bg-danger/10 text-danger",
    warn: "bg-accent/12 text-accent-ink",
    accent: "bg-accent/10 text-accent-ink",
  };
  return <div className={`rise mx-3 mb-1 rounded-control px-2.5 py-1.5 text-meta ${tones[tone]}`}>{children}</div>;
}

function UpdatedAgo({ at }: { at: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  if (!at) return <span />;
  const s = Math.max(0, Math.round((now - at) / 1000));
  return (
    <span className="tnum inline-flex items-center gap-1">
      <span className="h-1.5 w-1.5 rounded-full bg-live/80" aria-hidden />
      {s < 2 ? "live" : `${s}s ago`}
    </span>
  );
}
