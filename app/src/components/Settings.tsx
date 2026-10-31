import { useEffect, useState } from "react";
import { autostartEnabled, copyText, limitsRelay, setAutostart, updateSettings } from "../lib/ipc";
import {
  PANEL_OPACITY,
  WINDOW_HEIGHT,
  WINDOW_WIDTH,
  type Accent,
  type AppSettings,
  type ConfigPayload,
  type RelayStatus,
} from "../types";
import { Icon } from "./icons";
import { Button, Field, Kbd, Segmented, Slider, Stepper, Swatches, Switch } from "./ui";

interface Props {
  payload: ConfigPayload;
  /** The popover's way back to the list; the main window switches tabs instead. */
  onClose?: () => void;
}

type Tab = "general" | "appearance" | "menubar" | "keys";

const ACCENTS: { value: Accent; color: string; title: string }[] = [
  { value: "amber", color: "oklch(72% 0.16 65)", title: "Amber" },
  { value: "blue", color: "oklch(66% 0.16 250)", title: "Blue" },
  { value: "green", color: "oklch(66% 0.15 150)", title: "Green" },
  { value: "violet", color: "oklch(66% 0.16 300)", title: "Violet" },
  { value: "rose", color: "oklch(66% 0.17 10)", title: "Rose" },
  { value: "teal", color: "oklch(68% 0.13 195)", title: "Teal" },
  { value: "graphite", color: "oklch(60% 0 0)", title: "Graphite" },
];

export function Settings({ payload, onClose }: Props) {
  const settings = payload.config.app;
  const [tab, setTab] = useState<Tab>("general");
  const [problem, setProblem] = useState<string | null>(null);

  const save = (patch: Partial<AppSettings>) => {
    setProblem(null);
    return updateSettings({ ...settings, ...patch }).catch((e: unknown) => setProblem(String(e)));
  };

  return (
    <main className="scroll rise flex-1 overflow-y-auto px-3 pb-3">
      <div className="flex items-center justify-between pt-1 pb-2">
        <h2 className="text-title font-semibold tracking-[-0.01em] text-ink">Settings</h2>
        {onClose && <Button onClick={onClose}>Done</Button>}
      </div>
      <div className="flex justify-center pb-1">
        <Segmented<Tab>
          label="Settings section"
          value={tab}
          onChange={setTab}
          options={[
            { value: "general", label: "General" },
            { value: "appearance", label: "Appearance" },
            { value: "menubar", label: "Menu bar" },
            { value: "keys", label: "Keys" },
          ]}
        />
      </div>

      {problem && <Problem>{problem}</Problem>}

      {tab === "general" && <General settings={settings} save={save} />}
      {tab === "appearance" && <Appearance settings={settings} save={save} />}
      {tab === "menubar" && <MenuBar settings={settings} save={save} />}
      {tab === "keys" && <Keys payload={payload} />}
    </main>
  );
}

type Save = (patch: Partial<AppSettings>) => Promise<void>;

function General({ settings, save }: { settings: AppSettings; save: Save }) {
  const [shortcut, setShortcut] = useState(settings.shortcut ?? "");
  const [autostart, setAutostartState] = useState<boolean | null>(null);
  const [autostartError, setAutostartError] = useState<string | null>(null);

  useEffect(() => {
    setShortcut(settings.shortcut ?? "");
  }, [settings.shortcut]);

  useEffect(() => {
    autostartEnabled()
      .then(setAutostartState)
      .catch((e: unknown) => setAutostartError(String(e)));
  }, []);

  const applyShortcut = () => {
    const next = shortcut.trim() === "" ? null : shortcut.trim();
    if (next !== settings.shortcut) void save({ shortcut: next });
  };

  const toggleAutostart = (next: boolean) => {
    setAutostartError(null);
    setAutostart(next)
      .then(() => setAutostartState(next))
      .catch((e: unknown) => setAutostartError(String(e)));
  };

  return (
    <div className="rise">
      <Section title="Shortcut">
        <div className="flex items-center gap-2">
          <input
            type="text"
            value={shortcut}
            onChange={(e) => setShortcut(e.target.value)}
            onBlur={applyShortcut}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            }}
            placeholder="Disabled"
            spellCheck={false}
            className="h-7 flex-1 rounded-control bg-field px-2 font-mono text-ui text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
          />
          <span className="text-fine text-ink-3">toggles the popover</span>
        </div>
        <p className="text-fine leading-snug text-ink-3">
          Modifiers: Alt, Shift, Control, Super, CmdOrCtrl. Leave empty to disable.
        </p>
      </Section>

      <Section title="Notifications">
        <Switch
          label="New dev server appears"
          hint="Only while the popover is hidden. Bursts collapse into one notice."
          checked={settings.notify_new_ports}
          onChange={(v) => void save({ notify_new_ports: v })}
        />
        <Switch
          label="A server is left behind"
          hint="Its agent session ended or its folder was deleted."
          checked={settings.notify_orphans}
          onChange={(v) => void save({ notify_orphans: v })}
        />
        <Switch
          label="An agent finishes or needs you"
          hint="Terminal and editor sessions. Claude Desktop sends its own."
          checked={settings.notify_agents}
          onChange={(v) => void save({ notify_agents: v })}
        />
        <Switch
          label="Notify when plan limits pass 80 % and 95 %"
          hint="Codex from its newest session; Claude Code once the relay below is set up."
          checked={settings.notify_quota}
          onChange={(v) => void save({ notify_quota: v })}
        />
      </Section>

      <ClaudeLimits />

      <Section title="List">
        <Switch
          label="Always show system, editor, and hidden ports"
          checked={settings.show_hidden}
          onChange={(v) => void save({ show_hidden: v })}
        />
      </Section>

      <Section title="Startup">
        <Switch
          label="Launch at login"
          checked={autostart ?? false}
          disabled={autostart === null}
          onChange={toggleAutostart}
        />
        {autostartError && <Problem>{autostartError}</Problem>}
      </Section>

      <Section title="What is this?">
        <Field label="Ask" hint="Opens your browser with a prompt about the port; nothing leaves this machine until you press it." stack>
          <Segmented
            label="Assistant"
            value={settings.assistant}
            onChange={(v) => void save({ assistant: v })}
            options={[
              { value: "claude", label: "Claude" },
              { value: "chatgpt", label: "ChatGPT" },
              { value: "perplexity", label: "Perplexity" },
            ]}
          />
        </Field>
        <Field label="Search with" stack>
          <Segmented
            label="Search engine"
            value={settings.search_engine}
            onChange={(v) => void save({ search_engine: v })}
            options={[
              { value: "duckduckgo", label: "DuckDuckGo" },
              { value: "google", label: "Google" },
              { value: "kagi", label: "Kagi" },
            ]}
          />
        </Field>
      </Section>
    </div>
  );
}

/**
 * Claude Code hands its plan limits only to the statusLine command, so the user adds one
 * line to their own statusLine script; Yardmaster never edits Claude Code's settings.
 */
function ClaudeLimits() {
  const [relay, setRelay] = useState<RelayStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState<"line" | "command" | null>(null);

  useEffect(() => {
    limitsRelay()
      .then(setRelay)
      .catch((e: unknown) => setError(String(e)));
  }, []);

  const copy = (which: "line" | "command", text: string) => {
    copyText(text)
      .then(() => setCopied(which))
      .catch((e: unknown) => setError(String(e)));
  };

  return (
    <Section
      title="Claude Code limits"
      trailing={
        relay && (
          <span className={`text-fine ${relay.connected ? "text-ink-2" : "text-ink-3"}`}>{relay.last}</span>
        )
      }
    >
      <p className="text-fine leading-snug text-ink-3">
        Claude Code shows its 5-hour and weekly limits only to your status line, on Pro and Max plans. To see them
        here, add this line to your status line script, after <Mono>input=$(cat)</Mono>. It keeps the percentages and
        reset times, nothing else.
      </p>
      {relay && (
        <>
          <Snippet text={relay.script_line} copied={copied === "line"} onCopy={() => copy("line", relay.script_line)} />
          <p className="text-fine leading-snug text-ink-3">
            No status line yet? Set its command in <Mono>~/.claude/settings.json</Mono> to this; it shows the limits
            too.
          </p>
          <Snippet text={relay.command} copied={copied === "command"} onCopy={() => copy("command", relay.command)} />
        </>
      )}
      {error && <Problem>{error}</Problem>}
    </Section>
  );
}

function Snippet({ text, copied, onCopy }: { text: string; copied: boolean; onCopy: () => void }) {
  return (
    <div className="flex items-start gap-2 rounded-control bg-field px-2 py-1.5">
      <code className="min-w-0 flex-1 font-mono text-fine leading-snug break-all text-ink-2 select-text">{text}</code>
      <Button onClick={onCopy}>{copied ? "Copied" : "Copy"}</Button>
    </div>
  );
}

function Appearance({ settings, save }: { settings: AppSettings; save: Save }) {
  const [opacity, setOpacity] = useState(settings.panel_opacity);
  useEffect(() => setOpacity(settings.panel_opacity), [settings.panel_opacity]);

  const previewOpacity = (v: number) => {
    setOpacity(v);
    document.documentElement.style.setProperty("--panel-alpha", String(v / 100));
  };

  return (
    <div className="rise">
      <Section title="Theme">
        <Field label="Colour scheme">
          <Segmented
            label="Theme"
            value={settings.theme}
            onChange={(v) => void save({ theme: v })}
            options={[
              { value: "system", label: <Labelled icon={<Icon.Monitor />}>System</Labelled> },
              { value: "light", label: <Labelled icon={<Icon.Sun />}>Light</Labelled> },
              { value: "dark", label: <Labelled icon={<Icon.Moon />}>Dark</Labelled> },
            ]}
          />
        </Field>
        <Field label="Accent" hint="Selection, focus, pins, the LAN badge, and the brand mark.">
          <Swatches label="Accent colour" value={settings.accent} options={ACCENTS} onChange={(v) => void save({ accent: v })} />
        </Field>
        <Field label="Opacity" hint="How much of the desktop shows through the panel.">
          <Slider
            label="Panel opacity"
            min={PANEL_OPACITY.min}
            max={PANEL_OPACITY.max}
            value={opacity}
            onChange={previewOpacity}
            onCommit={(v) => {
              if (v !== settings.panel_opacity) void save({ panel_opacity: v });
            }}
            format={(v) => `${v}%`}
          />
        </Field>
      </Section>

      <Section title="Text">
        <Field label="Size">
          <Segmented
            label="Text size"
            value={settings.text_size}
            onChange={(v) => void save({ text_size: v })}
            options={[
              { value: "small", label: "Small" },
              { value: "medium", label: "Default" },
              { value: "large", label: "Large" },
            ]}
          />
        </Field>
        <Field label="Weight" hint="Titles and port numbers.">
          <Segmented
            label="Text weight"
            value={settings.text_weight}
            onChange={(v) => void save({ text_weight: v })}
            options={[
              { value: "light", label: <span className="font-normal">Light</span> },
              { value: "regular", label: <span className="font-medium">Regular</span> },
              { value: "bold", label: <span className="font-semibold">Bold</span> },
            ]}
          />
        </Field>
      </Section>

      <Section
        title="Window"
        trailing={
          (settings.window_width !== WINDOW_WIDTH.default || settings.window_height !== WINDOW_HEIGHT.default) && (
            <Button
              size="sm"
              onClick={() => void save({ window_width: WINDOW_WIDTH.default, window_height: WINDOW_HEIGHT.default })}
            >
              Reset
            </Button>
          )
        }
      >
        <Field label="Width">
          <Stepper
            label="Window width"
            min={WINDOW_WIDTH.min}
            max={WINDOW_WIDTH.max}
            step={20}
            unit="px"
            value={settings.window_width}
            onChange={(v) => void save({ window_width: v })}
          />
        </Field>
        <Field label="Height">
          <Stepper
            label="Window height"
            min={WINDOW_HEIGHT.min}
            max={WINDOW_HEIGHT.max}
            step={20}
            unit="px"
            value={settings.window_height}
            onChange={(v) => void save({ window_height: v })}
          />
        </Field>
        <p className="text-fine leading-snug text-ink-3">
          {WINDOW_WIDTH.min}–{WINDOW_WIDTH.max} by {WINDOW_HEIGHT.min}–{WINDOW_HEIGHT.max} px. The popover re-anchors under the
          icon after a change.
        </p>
      </Section>
    </div>
  );
}

function MenuBar({ settings, save }: { settings: AppSettings; save: Save }) {
  const [tick, setTick] = useState(0);
  const set = (patch: Partial<AppSettings>) => {
    setTick((t) => t + 1);
    return save(patch);
  };

  return (
    <div className="rise">
      <Section title="Preview">
        <TrayPreview settings={settings} pulseKey={tick} />
      </Section>
      <Section title="Icon">
        <Field label="Shape">
          <Segmented
            label="Icon shape"
            value={settings.tray_icon}
            onChange={(v) => void set({ tray_icon: v })}
            options={[
              { value: "ring", label: <Labelled icon={<Icon.Power />}>Ring</Labelled> },
              { value: "dot", label: <Labelled icon={<DotGlyph />}>Dot</Labelled> },
            ]}
          />
        </Field>
        <Field label="Number" hint="What the count next to the icon means.">
          <Segmented
            label="Count"
            value={settings.tray_count}
            onChange={(v) => void set({ tray_count: v })}
            options={[
              { value: "off", label: "Off" },
              { value: "all", label: "Listening" },
              { value: "dev", label: "Dev only" },
            ]}
          />
        </Field>
      </Section>
      <Section title="Signals">
        <Switch
          label="Pulse when the count changes"
          hint="A half-second fade so a new or vanished port catches the eye."
          checked={settings.tray_pulse}
          onChange={(v) => void set({ tray_pulse: v })}
        />
        <Switch
          label="Attention dot"
          hint="While a server is left behind or reachable from your network."
          checked={settings.tray_attention}
          onChange={(v) => void set({ tray_attention: v })}
        />
      </Section>
    </div>
  );
}

/** A slice of menu bar with the glyph as the app draws it. Mirrors `glyph.rs`. */
function TrayPreview({ settings, pulseKey }: { settings: AppSettings; pulseKey: number }) {
  const count = settings.tray_count === "off" ? null : settings.tray_count === "dev" ? 2 : 3;
  return (
    <div className="flex h-9 items-center justify-end gap-3 rounded-control bg-bar px-3 text-ink">
      <span className="text-fine text-ink-2">Tue 9:41</span>
      <span className="inline-flex items-center gap-1.5 rounded-[5px] bg-bar-2 px-1.5 py-0.5">
        <span key={pulseKey} className={`relative grid h-[18px] w-[18px] place-items-center ${settings.tray_pulse ? "tray-pulse" : ""}`}>
          <svg width="18" height="18" viewBox="0 0 36 36" fill="currentColor" aria-hidden>
            {settings.tray_icon === "ring" ? (
              <>
                <path
                  d="M18 4.5v11"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="3.6"
                  strokeLinecap="round"
                />
                <path
                  d="M10.7 8.3a12.7 12.7 0 1 0 14.6 0"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="3.6"
                  strokeLinecap="round"
                />
              </>
            ) : (
              <circle cx="18" cy="18" r="8" />
            )}
            {settings.tray_attention && (
              <>
                <circle cx="29" cy="29" r="7.5" fill="var(--bar-2)" />
                <circle cx="29" cy="29" r="4.5" />
              </>
            )}
          </svg>
        </span>
        {count !== null && <span className="tnum text-body font-medium">{count}</span>}
      </span>
      <span className="h-2.5 w-4 rounded-[2px] bg-ink/60" aria-hidden />
      <span className="h-2.5 w-2.5 rounded-full bg-ink/60" aria-hidden />
    </div>
  );
}

function DotGlyph() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden>
      <circle cx="8" cy="8" r="3.5" />
    </svg>
  );
}

function Keys({ payload }: { payload: ConfigPayload }) {
  return (
    <div className="rise">
      <Section title="Keyboard">
        <dl className="grid grid-cols-[auto_1fr] items-center gap-x-3 gap-y-1.5 text-meta text-ink-2">
          <Key keys={["↑", "↓"]} v="select row" />
          <Key keys={["↩"]} v="expand or collapse" />
          <Key keys={["⌘", "O"]} v="open in browser" />
          <Key keys={["⌘", "⇧", "C"]} v="copy port" />
          <Key keys={["⌘", "P"]} v="pin or unpin" />
          <Key keys={["⌘", "⇧", "K"]} v="stop all dev servers" />
          <Key keys={["⌘", "F"]} v="focus the filter" />
          <Key keys={["⌘", "R"]} v="rescan" />
          <Key keys={["⌘", ","]} v="settings" />
          <Key keys={["esc"]} v="collapse, clear filter, then hide" />
        </dl>
        <p className="text-fine leading-snug text-ink-3">
          The filter also takes commands: <Mono>kill 3000</Mono>, <Mono>open 5173</Mono>, <Mono>copy 8080</Mono>,{" "}
          <Mono>pin 3000</Mono>, <Mono>hide 5000</Mono>.
        </p>
      </Section>

      <Section title="Config file">
        <p className="font-mono text-fine leading-snug break-all text-ink-3">
          {payload.path ?? "no config directory known"}
        </p>
        <p className="text-fine leading-snug text-ink-3">
          Labels, pins, hidden ports, extra protected process names, and these settings live here and are shared
          with the CLI.
        </p>
        {payload.error && <Problem>{payload.error}</Problem>}
      </Section>
    </div>
  );
}

function Section({ title, trailing, children }: { title: string; trailing?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="border-t border-line py-3 first:border-t-0">
      <div className="mb-1.5 flex items-center justify-between">
        <h3 className="small-caps text-ui font-semibold text-ink-3">{title}</h3>
        {trailing}
      </div>
      <div className="flex flex-col gap-1.5">{children}</div>
    </section>
  );
}

function Labelled({ icon, children }: { icon: React.ReactNode; children: React.ReactNode }) {
  return (
    <span className="inline-flex items-center gap-1">
      <span className="opacity-75 [&>svg]:h-3.5 [&>svg]:w-3.5">{icon}</span>
      {children}
    </span>
  );
}

function Mono({ children }: { children: React.ReactNode }) {
  return <span className="font-mono text-ink-2">{children}</span>;
}

function Problem({ children }: { children: React.ReactNode }) {
  return <p className="text-fine leading-snug text-danger">{children}</p>;
}

function Key({ keys, v }: { keys: string[]; v: string }) {
  return (
    <>
      <dt className="flex gap-1">
        {keys.map((k) => (
          <Kbd key={k}>{k}</Kbd>
        ))}
      </dt>
      <dd>{v}</dd>
    </>
  );
}
