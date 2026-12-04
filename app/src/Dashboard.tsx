import { useCallback, useEffect, useState, type ReactNode } from "react";
import { APP_NAME, isShown, PortsView } from "./App";
import { Icon, Mark } from "./components/icons";
import { Settings } from "./components/Settings";
import { useAppearance } from "./hooks/useAppearance";
import { useConfig } from "./hooks/useConfig";
import { usePorts } from "./hooks/usePorts";
import { useSessions } from "./hooks/useSessions";
import { NowCustomize } from "./components/NowCustomize";
import { NowBoard } from "./components/NowTiles";
import { getUsage, onDashboardTab, takeDashboardTab } from "./lib/ipc";
import type { DashboardTab, UsagePayload } from "./types";
import { ConfigView } from "./views/ConfigView";
import { HistoryView } from "./views/HistoryView";
import { HygieneView } from "./views/HygieneView";
import { ReclaimView } from "./views/ReclaimView";
import { UsageView } from "./views/UsageView";
import { keys } from "./lib/keys";

/** ⌘1 … ⌘6 in this order. */
const PILLARS: DashboardTab[] = ["now", "reclaim", "history", "usage", "config", "hygiene"];

/**
 * Views that stay mounted once opened, so a running apply, prune, or scan and its
 * result survive a switch to another tab. Now and Settings follow the live port
 * snapshot and keep no work of their own, so they mount only while shown.
 */
type KeptTab = "reclaim" | "history" | "usage" | "config" | "hygiene";
const KEPT: ReadonlySet<DashboardTab> = new Set<KeptTab>(["reclaim", "history", "usage", "config", "hygiene"]);

/**
 * The main window: a sidebar of pillars and the active view. Owns the single port
 * subscription and the single session scan for the window; views only render.
 */
export function Dashboard() {
  const ports = usePorts();
  const config = useConfig(ports.config);
  useAppearance(config.config.app);
  const sessions = useSessions();
  const [tab, setTab] = useState<DashboardTab>("now");
  /** Session key (`agent:id`) History should select when it opens; cleared once done. */
  const [historyFocus, setHistoryFocus] = useState<string | null>(null);
  /**
   * Warnings among the agents' config findings, for the nav badge. Reported by
   * ConfigView once it has opened: reading every project's rule and settings files can
   * raise a macOS folder-access prompt, so opening the window must not do it.
   */
  const [configWarnings, setConfigWarnings] = useState(0);
  /** The last week's tokens over the window's one scan, for the Now tiles (today is its current bar). */
  const [usage, setUsage] = useState<UsagePayload | null>(null);
  /** Kept views opened so far; the shown one counts from its first render. */
  const [opened, setOpened] = useState<ReadonlySet<DashboardTab>>(() => new Set());
  const mounted = (t: KeptTab) => t === tab || opened.has(t);

  useEffect(() => {
    if (KEPT.has(tab)) setOpened((prev) => (prev.has(tab) ? prev : new Set(prev).add(tab)));
  }, [tab]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    // Not guarded by `cancelled`: the pending tab can be taken only once, and in
    // StrictMode the first (discarded) effect run is the one that receives it.
    void takeDashboardTab().then((t) => {
      if (t) setTab(t);
    });
    void onDashboardTab(setTab).then((un) => {
      if (cancelled) un();
      else unlisten = un;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      const index = Number(e.key) - 1;
      const pillar = PILLARS[index];
      if (pillar) {
        e.preventDefault();
        setTab(pillar);
      } else if (e.key === "," && tab !== "now") {
        // On Now, PortsView handles ⌘, itself and calls back into this window.
        e.preventDefault();
        setTab("settings");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tab]);

  useEffect(() => {
    if (!sessions.data) return;
    let cancelled = false;
    getUsage({ days: 7 })
      .then((u) => {
        if (!cancelled) setUsage(u);
      })
      .catch(() => {
        if (!cancelled) setUsage(null);
      });
    return () => {
      cancelled = true;
    };
  }, [sessions.data]);

  const openSettings = useCallback(() => setTab("settings"), []);
  const shownPorts = ports.rows.filter(isShown).length;
  const storage = sessions.data?.storage;

  return (
    <div className="flex h-full bg-surface text-ink">
      <aside className="flex w-[188px] shrink-0 flex-col gap-0.5 border-r border-line bg-wash px-2 pt-3 pb-2">
        <div className="flex items-center gap-1.5 px-2 pb-3">
          <span className="text-ink" aria-hidden>
            <Mark accent />
          </span>
          <span className="text-title font-semibold tracking-[-0.01em]">{APP_NAME}</span>
        </div>
        <NavItem label="Now" hint={keys("⌘1")} icon={<Icon.Bolt />} active={tab === "now"} onClick={() => setTab("now")}>
          {ports.ready ? String(shownPorts) : null}
        </NavItem>
        <NavItem
          label="Reclaim"
          hint={keys("⌘2")}
          icon={<Icon.Disk />}
          active={tab === "reclaim"}
          onClick={() => setTab("reclaim")}
        >
          {storage ? storage.total : null}
        </NavItem>
        <NavItem
          label="History"
          hint={keys("⌘3")}
          icon={<Icon.Clock />}
          active={tab === "history"}
          onClick={() => setTab("history")}
        >
          {storage ? String(storage.sessions) : null}
        </NavItem>
        <NavItem label="Usage" hint={keys("⌘4")} icon={<Icon.Chart />} active={tab === "usage"} onClick={() => setTab("usage")} />
        <NavItem
          label="Config"
          hint={keys("⌘5")}
          icon={<Icon.Sliders />}
          active={tab === "config"}
          onClick={() => setTab("config")}
        >
          {configWarnings > 0 ? String(configWarnings) : null}
        </NavItem>
        <NavItem
          label="Hygiene"
          hint={keys("⌘6")}
          icon={<Icon.Shield />}
          active={tab === "hygiene"}
          onClick={() => setTab("hygiene")}
        />
        <div className="flex-1" />
        <NavItem
          label="Settings"
          hint={keys("⌘,")}
          icon={<Icon.Gear />}
          active={tab === "settings"}
          onClick={() => setTab("settings")}
        />
      </aside>

      <section className="flex min-w-0 flex-1 flex-col">
        {tab === "now" && (
          <PortsView
            ports={ports}
            config={config}
            mode="window"
            onOpenSettings={openSettings}
            headerActions={<NowCustomize settings={config.config.app} />}
            layout={(lists) => (
              <NowBoard
                settings={config.config.app}
                agents={ports.agents}
                limits={ports.limits}
                usage={usage}
                storage={storage ?? null}
                onOpen={setTab}
                lists={lists}
              />
            )}
          />
        )}
        {mounted("reclaim") && (
          <Kept shown={tab === "reclaim"}>
            <ReclaimView sessions={sessions} />
          </Kept>
        )}
        {mounted("history") && (
          <Kept shown={tab === "history"}>
            <HistoryView
              sessions={sessions}
              active={tab === "history"}
              focusKey={historyFocus}
              onFocused={() => setHistoryFocus(null)}
            />
          </Kept>
        )}
        {mounted("usage") && (
          <Kept shown={tab === "usage"}>
            <UsageView sessions={sessions} settings={config.config.app} />
          </Kept>
        )}
        {mounted("config") && (
          <Kept shown={tab === "config"}>
            <ConfigView sessions={sessions} onWarnings={setConfigWarnings} />
          </Kept>
        )}
        {mounted("hygiene") && (
          <Kept shown={tab === "hygiene"}>
            <HygieneView
              sessions={sessions}
              onOpenHistory={(key) => {
                setHistoryFocus(key);
                setTab("history");
              }}
            />
          </Kept>
        )}
        {tab === "settings" && (
          <div className="mx-auto flex h-full w-full max-w-[560px] flex-col pt-3">
            <Settings payload={config} />
          </div>
        )}
      </section>
    </div>
  );
}

/** A kept view: laid out while shown, `display: none` otherwise (state and DOM stay). */
function Kept({ shown, children }: { shown: boolean; children: ReactNode }) {
  return <div className={shown ? "h-full min-h-0" : "hidden"}>{children}</div>;
}

function NavItem({
  label,
  hint,
  icon,
  active,
  onClick,
  children,
}: {
  label: string;
  hint: string;
  icon: ReactNode;
  active: boolean;
  onClick: () => void;
  /** Mono readout on the right (count, size). */
  children?: ReactNode;
}) {
  return (
    <button
      type="button"
      title={`${label} (${hint})`}
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      className={`flex h-8 items-center gap-2 rounded-control px-2 text-ui font-medium transition-[background-color,color] duration-150 ease-out-quick ${
        active ? "bg-accent/15 text-accent-ink" : "text-ink-2 hover:bg-wash-2 hover:text-ink"
      }`}
    >
      <span className="shrink-0 opacity-90">{icon}</span>
      <span className="flex-1 truncate text-left">{label}</span>
      {children !== null && children !== undefined && (
        <span className={`tnum font-mono text-fine ${active ? "text-accent-ink" : "text-ink-3"}`}>{children}</span>
      )}
    </button>
  );
}
