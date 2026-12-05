import { type ReactNode, useEffect, useRef, useState } from "react";
import { IS_WINDOWS } from "./RelayGuide";
import { StatusLineSetup } from "./StatusLineSetup";
import {
  appVersion,
  autostartEnabled,
  autoCleanInclude,
  autoCleanStatus,
  checkReclaimRoot,
  claudeLimitsStatus,
  copyText,
  limitsRelay,
  menuBarPreview,
  setAutostart,
  setClaudeSessionKey,
  setCursorCookie,
  setGeminiCookie,
  updateSettings,
  vendorLimitsStatus,
} from "../lib/ipc";
import {
  PANEL_OPACITY,
  WINDOW_HEIGHT,
  WINDOW_WIDTH,
  type Accent,
  type AppSettings,
  type AppVersion,
  type AutoCleanStatus,
  type ClaudeFetchStatus,
  type CursorLimitsSource,
  type LimitsSource,
  type ConfigPayload,
  type MenuBarPreview,
  type MenuModule,
  type MenuSlot,
  type RelayStatus,
  type SlotStyle,
  type VendorFetchStatus,
} from "../types";
import { Icon, Mark } from "./icons";
import { Button, Field, IconButton, Kbd, Segmented, Slider, Stepper, Swatches, Switch } from "./ui";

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
  const [build, setBuild] = useState<AppVersion | null>(null);

  useEffect(() => {
    appVersion()
      .then(setBuild)
      .catch(() => setBuild(null));
  }, []);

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
          label="Notify when plan limits pass 80 % and 90 %"
          hint="Codex from its newest session; Claude Code once the relay below is set up."
          checked={settings.notify_quota}
          onChange={(v) => void save({ notify_quota: v })}
        />
      </Section>

      <Section title="Hygiene">
        <Field
          label="Scheduled secret scan"
          hint="Reads transcripts and config files in the background, gently. Results stay on this machine; the credential is never stored."
          stack
        >
          <Segmented
            label="Scheduled secret scan"
            value={settings.hygiene_scan}
            onChange={(v) => void save({ hygiene_scan: v })}
            options={[
              { value: "off", label: "Off" },
              { value: "six_hours", label: "Every 6 h" },
              { value: "daily", label: "Daily" },
              { value: "weekly", label: "Weekly" },
            ]}
          />
        </Field>
        <Switch
          label="Notify when a scheduled scan finds new credentials"
          hint="High confidence only, and never the first scan. The notice never shows the credential."
          checked={settings.notify_hygiene}
          disabled={settings.hygiene_scan === "off"}
          onChange={(v) => void save({ notify_hygiene: v })}
        />
      </Section>

      <ReclaimSettings settings={settings} save={save} />

      <LimitsSettings settings={settings} save={save} />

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

      {build && (
        <p className="border-t border-line py-3 text-meta text-ink-3">
          Yardmaster {build.version} · {build.build}
        </p>
      )}
    </div>
  );
}

const SOURCE_HINTS: Record<LimitsSource, string> = {
  auto: IS_WINDOWS ? "Tries OAuth, then the web session." : "Tries OAuth, then the CLI, then the web session.",
  oauth: "Uses Claude Code's sign-in to ask Anthropic for your usage.",
  cli: "Runs `claude` in the background and reads /usage. Limited detail.",
  web: "Uses a claude.ai session key you paste below.",
  off: "Only the status line hands over limits.",
};

/** Where Claude Code's limits come from and how the limits are shown. Rust fetches; this only picks. */
function LimitsSettings({ settings, save }: { settings: AppSettings; save: Save }) {
  const [status, setStatus] = useState<ClaudeFetchStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);

  const load = () => {
    claudeLimitsStatus()
      .then(setStatus)
      .catch((e: unknown) => setStatusError(String(e)));
  };
  useEffect(load, []);

  const source = settings.claude_limits_source;
  return (
    <Section title="Limits">
      <Field label="Claude Code source" hint={SOURCE_HINTS[source]} stack>
        <Segmented
          label="Claude Code limits source"
          value={source}
          onChange={(v) => void save({ claude_limits_source: v }).then(load)}
          options={[
            { value: "auto", label: "Auto", title: "Recommended" },
            { value: "oauth", label: "OAuth" },
            // The CLI source needs `script` (macOS, Linux); Windows has none.
            ...(IS_WINDOWS ? [] : [{ value: "cli" as const, label: "CLI" }]),
            { value: "web", label: "Web" },
            { value: "off", label: "Status line only" },
          ]}
        />
      </Field>
      <ClaudeFolderField settings={settings} save={save} />
      {status?.keychain && <KeychainField settings={settings} save={save} />}
      <Field label="Refresh" stack>
        <Segmented
          label="Limits refresh"
          value={settings.limits_refresh}
          onChange={(v) => void save({ limits_refresh: v })}
          options={[
            { value: "manual", label: "Manual" },
            { value: "one_minute", label: "1 min" },
            { value: "two_minutes", label: "2 min" },
            { value: "five_minutes", label: "5 min" },
            { value: "fifteen_minutes", label: "15 min" },
            { value: "thirty_minutes", label: "30 min" },
          ]}
        />
      </Field>
      <Field label="Show">
        <Segmented
          label="Show limits as"
          value={settings.limits_show}
          onChange={(v) => void save({ limits_show: v })}
          options={[
            { value: "used", label: "Used" },
            { value: "left", label: "Left" },
          ]}
        />
      </Field>
      <Field label="Reset time">
        <Segmented
          label="Reset time style"
          value={settings.reset_style}
          onChange={(v) => void save({ reset_style: v })}
          options={[
            { value: "countdown", label: "Countdown" },
            { value: "clock", label: "Clock" },
          ]}
        />
      </Field>
      <Switch
        label="Pace line"
        hint="Under each window: whether you are ahead of or behind an even pace."
        checked={settings.show_pace}
        onChange={(v) => void save({ show_pace: v })}
      />
      {(source === "web" || source === "auto") && (
        <PastedSecret
          label="claude.ai session key"
          placeholder="sessionKey"
          saved={status?.session_key_saved === true}
          store={setClaudeSessionKey}
          onSaved={load}
        >
          In claude.ai, open the browser&rsquo;s developer tools &rarr; Application &rarr; Cookies &rarr; sessionKey.
          Stored only on this computer, readable by you alone.
        </PastedSecret>
      )}
      {status && (
        <p className="text-fine leading-snug text-ink-3">
          claude command: {status.cli_found ? "found" : "not found"}
          {" · "}Sign-in: {status.credentials_file ? "file" : status.keychain ? "Keychain" : "none found"}
          {!status.credentials_file && !status.keychain && (
            <>
              . Run <span className="font-mono">claude</span>, then <span className="font-mono">/login</span>. On Linux
              and Windows the sign-in is kept in <span className="font-mono">.credentials.json</span> in the Claude Code
              folder.
            </>
          )}
        </p>
      )}
      {statusError && <Problem>{statusError}</Problem>}
      <OtherVendorLimits settings={settings} save={save} keychainShown={status?.keychain === true} />
    </Section>
  );
}

/**
 * One Keychain setting for every sign-in Yardmaster may read there: Claude Code's, and
 * the key Cursor encrypts its sign-in with. Shown once, by whichever source needs it.
 */
function KeychainField({ settings, save }: { settings: AppSettings; save: Save }) {
  return (
    <Field
      label="Keychain access"
      hint="Whether Yardmaster may read Claude Code's sign-in, and the key Cursor encrypts its sign-in with, from the macOS Keychain. On open reads it when you open Yardmaster or click Refresh, never in the background. macOS asks first."
      stack
    >
      <Segmented
        label="Keychain access"
        value={settings.keychain_access}
        onChange={(v) => void save({ keychain_access: v })}
        options={[
          { value: "never", label: "Never" },
          { value: "on_click", label: "On open" },
          { value: "always", label: "Always" },
        ]}
      />
    </Field>
  );
}

const CURSOR_HINTS: Record<CursorLimitsSource, string> = {
  off: "Nothing is asked. Cursor keeps its usage on cursor.com, not on disk.",
  app: "Asks cursor.com with the sign-in the Cursor app keeps on this computer. Newer Cursor versions encrypt it; Yardmaster opens it with Cursor's key from the Keychain.",
  cookie: "Asks cursor.com with a cookie you paste below.",
};

/**
 * Cursor's plan usage, Gemini's quota (the Gemini app, gemini.google.com) and Codex's
 * free limit resets: all live only on the vendor's side, so all are off until picked here. Rust fetches (`vendor_fetch`); this only picks.
 */
function OtherVendorLimits({
  settings,
  save,
  keychainShown,
}: {
  settings: AppSettings;
  save: Save;
  /** The Claude Code fields already show the Keychain setting. */
  keychainShown: boolean;
}) {
  const [status, setStatus] = useState<VendorFetchStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const load = () => {
    vendorLimitsStatus()
      .then(setStatus)
      .catch((e: unknown) => setStatusError(String(e)));
  };
  useEffect(load, []);

  const cursor = settings.cursor_limits_source;
  return (
    <>
      <Field label="Cursor source" hint={CURSOR_HINTS[cursor]} stack>
        <Segmented
          label="Cursor limits source"
          value={cursor}
          onChange={(v) => void save({ cursor_limits_source: v }).then(load)}
          options={[
            { value: "off", label: "Off" },
            { value: "app", label: "Cursor app" },
            { value: "cookie", label: "Cookie" },
          ]}
        />
      </Field>
      {cursor === "app" && status && !status.cursor_app_found && (
        <p className="text-fine leading-snug text-ink-3">Cursor&rsquo;s app data was not found on this computer.</p>
      )}
      {cursor === "app" && status?.cursor_keychain && !keychainShown && <KeychainField settings={settings} save={save} />}
      {cursor === "cookie" && (
        <PastedSecret
          label="cursor.com cookie"
          placeholder="WorkosCursorSessionToken"
          saved={status?.cursor_cookie_saved === true}
          store={setCursorCookie}
          onSaved={load}
        >
          In cursor.com, open the browser&rsquo;s developer tools &rarr; Application &rarr; Cookies &rarr;
          WorkosCursorSessionToken. Sent only to cursor.com, stored only on this computer, readable by you alone.
        </PastedSecret>
      )}
      <Switch
        label="Gemini app"
        hint={
          status && !status.gemini_app_found
            ? "The Gemini app was not found on this computer."
            : "Asks the Gemini app while it is open, and its agy CLI (agy -p /usage) while it is closed, at most every 15 minutes and on Refresh. Nothing leaves this computer except what agy itself sends to Google."
        }
        checked={settings.gemini_local_limits || settings.gemini_cli_limits}
        onChange={(v) => void save({ gemini_local_limits: v, gemini_cli_limits: v }).then(load)}
      />
      <Switch
        label="gemini.google.com"
        hint="Asks gemini.google.com for the Gemini app's chat quota with a cookie you paste below."
        checked={settings.gemini_web_limits}
        onChange={(v) => void save({ gemini_web_limits: v }).then(load)}
      />
      {settings.gemini_web_limits && (
        <PastedSecret
          label="gemini.google.com cookie"
          placeholder="SID=…; __Secure-1PSID=…"
          saved={status?.gemini_cookie_saved === true}
          store={setGeminiCookie}
          onSaved={load}
        >
          In gemini.google.com, open the browser&rsquo;s developer tools &rarr; Network, pick any request to
          gemini.google.com, and copy its Cookie request header. Sent only to gemini.google.com, stored only on
          this computer, readable by you alone.
        </PastedSecret>
      )}
      <Switch
        label="Codex free resets"
        hint={
          status && !status.codex_signed_in
            ? "Codex has no ChatGPT sign-in on this computer."
            : "Asks chatgpt.com, with Codex's own sign-in, how many free limit resets you have and when they expire."
        }
        checked={settings.codex_resets}
        onChange={(v) => void save({ codex_resets: v }).then(load)}
      />
      {statusError && <Problem>{statusError}</Problem>}
    </>
  );
}

/** The Claude Code folder, for a custom `CLAUDE_CONFIG_DIR` a Dock or Finder launch cannot see. */
function ClaudeFolderField({ settings, save }: { settings: AppSettings; save: Save }) {
  const saved = settings.claude_config_dir ?? "";
  const [value, setValue] = useState(saved);
  useEffect(() => setValue(saved), [saved]);
  const commit = () => {
    const next = value.trim();
    if (next !== saved) void save({ claude_config_dir: next === "" ? null : next });
  };
  return (
    <Field label="Claude Code folder" hint="Applies after restart" stack>
      <input
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") commit();
        }}
        placeholder="~/.claude"
        autoComplete="off"
        spellCheck={false}
        aria-label="Claude Code folder"
        className="h-7 min-w-0 rounded-control bg-field px-2 font-mono text-ui text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
      />
      <p className="text-fine leading-snug text-ink-3">
        Only for a custom <span className="font-mono">CLAUDE_CONFIG_DIR</span> set in your shell: an app opened from the
        Dock or Finder does not see it. Leave empty for the default.
      </p>
    </Field>
  );
}

/** A pasted session secret: held in the field only until Save, never shown again. */
function PastedSecret({
  label,
  placeholder,
  saved,
  store,
  onSaved,
  children,
}: {
  label: string;
  placeholder: string;
  saved: boolean;
  store: (value: string | null) => Promise<void>;
  onSaved: () => void;
  children: ReactNode;
}) {
  const [value, setValue] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = (next: string | null) => {
    setError(null);
    setBusy(true);
    store(next)
      .then(() => {
        setValue("");
        onSaved();
      })
      .catch((e: unknown) => setError(String(e)))
      .finally(() => setBusy(false));
  };

  return (
    <Field label={label} hint={saved ? "Saved" : "Not set"} stack>
      <div className="flex items-center gap-2">
        <input
          type="password"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter" && value.trim() !== "") submit(value.trim());
          }}
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          aria-label={label}
          className="h-7 min-w-0 flex-1 rounded-control bg-field px-2 font-mono text-ui text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
        />
        <Button variant="tint" disabled={busy || value.trim() === ""} onClick={() => submit(value.trim())}>
          Save
        </Button>
        {saved && (
          <Button disabled={busy} onClick={() => submit(null)}>
            Remove
          </Button>
        )}
      </div>
      <p className="text-fine leading-snug text-ink-3">{children}</p>
      {error && <Problem>{error}</Problem>}
    </Field>
  );
}

/**
 * Claude Code hands its plan limits only to the statusLine command: the user adds one
 * line to their own statusLine script, or lets "Set up" add it (`StatusLineSetup`).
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
      title="Claude Code status line"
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
      <StatusLineSetup withCopy={false} />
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

      <Section title="Agents">
        <Switch
          label="Colour agent icons"
          hint="Each agent's mark in its own colour. Off draws them in the text colour."
          checked={settings.colored_agent_icons}
          onChange={(v) => void save({ colored_agent_icons: v })}
        />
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

      <Section title="Main window">
        <Switch
          label="Keep the sidebar open"
          hint="Off: the sidebar is a row of icons that opens while the pointer is on it."
          checked={settings.sidebar_pinned}
          onChange={(v) => void save({ sidebar_pinned: v })}
        />
      </Section>
    </div>
  );
}

/** What each module is, which styles it takes, and the order "Only in the panel" lists them. */
const MODULES: Record<MenuModule, { name: string; hint: string; styles: SlotStyle[] }> = {
  mark: { name: "Yardmaster mark", hint: "Ring or dot; carries the attention dot and the pulse", styles: [] },
  agents: { name: "Agents", hint: "Sessions running · waiting for you", styles: ["text", "stacked"] },
  claude_limit: {
    name: "Claude Code limit",
    hint: "5-hour window over the weekly one; needs the statusLine relay",
    styles: ["text", "stacked", "bars", "ring"],
  },
  codex_limit: {
    name: "Codex limit",
    hint: "5-hour window over the weekly one, from Codex's own files",
    styles: ["text", "stacked", "bars", "ring"],
  },
  tokens: { name: "Tokens today", hint: "Every agent since midnight, recounted every 5 minutes", styles: ["text", "stacked"] },
  ports: { name: "Ports", hint: "Everything listening", styles: ["text", "stacked"] },
  dev_ports: { name: "Dev servers", hint: "Ports of dev servers only", styles: ["text", "stacked"] },
  disk: { name: "Disk free", hint: "Free space on the home volume; the mark gets its dot under the low-space limit", styles: ["text", "stacked"] },
};
const MODULE_ORDER: MenuModule[] = ["mark", "agents", "claude_limit", "codex_limit", "tokens", "ports", "dev_ports", "disk"];
const STYLE_NAMES: Record<SlotStyle, string> = { text: "Text", stacked: "Stacked", bars: "Bars", ring: "Ring" };
const STYLE_TITLES: Record<SlotStyle, string> = {
  text: "One line: CC 13%",
  stacked: "A small label over the value",
  bars: "Two thin bars: the 5-hour window over the weekly one",
  ring: "A ring filled to the 5-hour window, with the value beside it",
};

const slot = (module: MenuModule, style: SlotStyle = "stacked"): MenuSlot => ({ module, style });
const PRESETS: { name: string; title: string; slots: MenuSlot[] }[] = [
  { name: "Minimal", title: "The mark alone", slots: [slot("mark", "text")] },
  { name: "Agents", title: "The mark, agents, and dev servers", slots: [slot("mark", "text"), slot("agents"), slot("dev_ports")] },
  {
    name: "Limits",
    title: "The mark and both tools' limits as bars",
    slots: [slot("mark", "text"), slot("claude_limit", "bars"), slot("codex_limit", "bars")],
  },
  {
    name: "Everything",
    title: "As much as fits in 150 pt",
    slots: [slot("mark", "text"), slot("agents"), slot("claude_limit", "bars"), slot("codex_limit", "bars"), slot("tokens")],
  },
];

/** The slots the tray draws; mirrors `AppSettings::menu_bar` in `yardmaster-core`. */
function menuSlots(settings: AppSettings): MenuSlot[] {
  const list =
    settings.menu_bar ??
    [slot("mark", "text")].concat(
      settings.tray_count === "all" ? [slot("ports", "text")] : settings.tray_count === "dev" ? [slot("dev_ports", "text")] : [],
    );
  const seen = new Set<MenuModule>();
  const out = list.filter((s) => {
    const fresh = !seen.has(s.module);
    seen.add(s.module);
    return fresh;
  });
  return out.length > 0 ? out : [slot("mark", "text")];
}

const sameSlots = (a: MenuSlot[], b: MenuSlot[]) =>
  a.length === b.length && a.every((s, i) => s.module === b[i]?.module && s.style === b[i]?.style);

function MenuBar({ settings, save }: { settings: AppSettings; save: Save }) {
  const slots = menuSlots(settings);
  const panel = MODULE_ORDER.filter((m) => !slots.some((s) => s.module === m));
  const [preview, setPreview] = useState<MenuBarPreview | null>(null);
  const setSlots = (next: MenuSlot[]) => void save({ menu_bar: next });
  const previewKey = `${JSON.stringify(slots)}:${settings.tray_icon}`;

  useEffect(() => {
    let cancelled = false;
    const load = () => {
      menuBarPreview(slots)
        .then((p) => {
          if (!cancelled) setPreview(p);
        })
        .catch(() => {
          if (!cancelled) setPreview(null);
        });
    };
    load();
    // The numbers move while Settings is open; the drawing follows them.
    const timer = window.setInterval(load, 5000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
    // `slots` is rebuilt every render; the key says when it really changed.
  }, [previewKey]);

  const shown = preview?.shown ?? slots.length;
  const cut = slots.length - shown;

  return (
    <div className="rise">
      <Section
        title="Preview"
        trailing={preview && <span className="tnum text-fine text-ink-3">{Math.round(preview.width / 2)} of 150 pt</span>}
      >
        <MenuBarStrip preview={preview} />
        <p className="text-fine leading-snug text-ink-3">
          {cut > 0
            ? `${cut === 1 ? "The last slot does" : `The last ${cut} slots do`} not fit in 150 pt and ${cut === 1 ? "is" : "are"} left out.`
            : "Each slot keeps the width of its widest value, so the item does not shift as numbers change."}{" "}
          On Windows and Linux the icon stays the mark; the slots show beside it on Linux and in its tooltip.
        </p>
      </Section>
      <Section title="Presets">
        <div className="flex flex-wrap gap-1.5">
          {PRESETS.map((p) => (
            <Button key={p.name} variant={sameSlots(p.slots, slots) ? "tint" : "ghost"} title={p.title} onClick={() => setSlots(p.slots)}>
              {p.name}
            </Button>
          ))}
        </div>
      </Section>
      <Section title="In the menu bar">
        <SlotList slots={slots} shown={shown} onChange={setSlots} />
      </Section>
      {panel.length > 0 && (
        <Section title="Only in the panel">
          <ul className="flex flex-col gap-px">
            {panel.map((m) => (
              <li key={m} className="flex items-center gap-2 rounded-row px-2 py-1.5 hover:bg-wash">
                <ModuleName module={m} />
                <Button size="sm" onClick={() => setSlots([...slots, slot(m, m === "mark" ? "text" : "stacked")])}>
                  Add
                </Button>
              </li>
            ))}
          </ul>
        </Section>
      )}
      <Section title="Mark">
        <Field label="Shape">
          <Segmented
            label="Icon shape"
            value={settings.tray_icon}
            onChange={(v) => void save({ tray_icon: v })}
            options={[
              { value: "mark", label: <Labelled icon={<Mark size={16} />}>Mark</Labelled> },
              { value: "dot", label: <Labelled icon={<DotGlyph />}>Dot</Labelled> },
            ]}
          />
        </Field>
        <Switch
          label="Pulse when the port count changes"
          hint="A half-second fade of the mark so a new or vanished port catches the eye."
          checked={settings.tray_pulse}
          onChange={(v) => void save({ tray_pulse: v })}
        />
        <Switch
          label="Attention dot"
          hint="While a server is left behind or reachable from your network, an agent waits, or a limit is nearly used up."
          checked={settings.tray_attention}
          onChange={(v) => void save({ tray_attention: v })}
        />
      </Section>
      <Section title="Popover">
        <Switch
          label="Show a Now tab first"
          hint="A short summary: agents, limits, tokens today, and the disk. Its sliders button orders, hides, and folds the sections."
          checked={settings.popover_now}
          onChange={(v) => void save({ popover_now: v })}
        />
      </Section>
    </div>
  );
}

function ModuleName({ module }: { module: MenuModule }) {
  const m = MODULES[module];
  return (
    <div className="min-w-0 flex-1">
      <div className="text-ui text-ink">{m.name}</div>
      <div className="text-fine leading-snug text-ink-3 [text-wrap:pretty]">{m.hint}</div>
    </div>
  );
}

/**
 * The slots in the menu bar, in order. The grip reorders by pointer drag (not HTML5
 * drag and drop, which the WebView's file-drop handling swallows on Windows) or with the
 * arrow keys; rows past `shown` did not fit and are dimmed.
 */
function SlotList({ slots, shown, onChange }: { slots: MenuSlot[]; shown: number; onChange: (next: MenuSlot[]) => void }) {
  const [draft, setDraft] = useState<MenuSlot[] | null>(null);
  const [dragging, setDragging] = useState<MenuModule | null>(null);
  const rows = useRef(new Map<MenuModule, HTMLLIElement>());
  const list = draft ?? slots;

  // A saved order comes back through the config event; drop the draft once it has.
  useEffect(() => {
    setDraft((d) => (d && sameSlots(d, slots) ? null : d));
  }, [slots]);

  const move = (module: MenuModule, by: number) => {
    const from = slots.findIndex((s) => s.module === module);
    const to = from + by;
    if (from < 0 || to < 0 || to >= slots.length) return;
    const next = [...slots];
    const [item] = next.splice(from, 1);
    if (item) next.splice(to, 0, item);
    onChange(next);
  };

  const onPointerMove = (e: React.PointerEvent) => {
    if (!dragging || !draft) return;
    const moving = draft.find((s) => s.module === dragging);
    if (!moving) return;
    const others = draft.filter((s) => s.module !== dragging);
    let at = 0;
    for (const s of others) {
      const box = rows.current.get(s.module)?.getBoundingClientRect();
      if (box && e.clientY > box.top + box.height / 2) at += 1;
    }
    const next = [...others.slice(0, at), moving, ...others.slice(at)];
    if (!sameSlots(next, draft)) setDraft(next);
  };

  const endDrag = () => {
    if (!dragging) return;
    setDragging(null);
    if (draft && !sameSlots(draft, slots)) onChange(draft);
    else setDraft(null);
  };

  return (
    <ol className="flex flex-col gap-px" onPointerMove={onPointerMove} onPointerUp={endDrag} onPointerCancel={endDrag}>
      {list.map((s, i) => {
        const m = MODULES[s.module];
        const fits = i < shown;
        return (
          <li
            key={s.module}
            ref={(el) => {
              if (el) rows.current.set(s.module, el);
              else rows.current.delete(s.module);
            }}
            className={`grid grid-cols-[20px_minmax(0,1fr)_auto] items-start gap-x-2 gap-y-1.5 rounded-row px-1 py-1.5 ${dragging === s.module ? "bg-wash-2" : "hover:bg-wash"} ${fits ? "" : "opacity-55"}`}
          >
            <button
              type="button"
              aria-label={`Move ${m.name}; arrow keys move it up or down`}
              title="Drag to reorder"
              className="grid h-6 w-5 shrink-0 cursor-grab touch-none place-items-center rounded-control text-ink-3 hover:text-ink-2 focus-visible:shadow-[0_0_0_2px_var(--accent)] focus-visible:outline-none active:cursor-grabbing"
              onPointerDown={(e) => {
                e.preventDefault();
                e.currentTarget.parentElement?.parentElement?.setPointerCapture(e.pointerId);
                setDraft(slots);
                setDragging(s.module);
              }}
              onKeyDown={(e) => {
                if (e.key === "ArrowUp" || e.key === "ArrowDown") {
                  e.preventDefault();
                  e.stopPropagation();
                  move(s.module, e.key === "ArrowUp" ? -1 : 1);
                }
              }}
            >
              <GripGlyph />
            </button>
            <div className="min-w-0 pt-0.5">
              <div className="text-ui text-ink">{m.name}</div>
              <div className="text-fine leading-snug text-ink-3 [text-wrap:pretty]">
                {fits ? m.hint : "Does not fit in 150 pt"}
              </div>
            </div>
            <IconButton label={`Move ${m.name} to the panel only`} onClick={() => onChange(slots.filter((x) => x.module !== s.module))}>
              <Icon.Close />
            </IconButton>
            {m.styles.length > 1 && (
              <div className="col-start-2 col-end-4">
                <Segmented<SlotStyle>
                  label={`${m.name} style`}
                  value={m.styles.includes(s.style) ? s.style : "stacked"}
                  onChange={(style) => onChange(slots.map((x) => (x.module === s.module ? { ...x, style } : x)))}
                  options={m.styles.map((v) => ({ value: v, label: STYLE_NAMES[v], title: STYLE_TITLES[v] }))}
                />
              </div>
            )}
          </li>
        );
      })}
    </ol>
  );
}

/**
 * A slice of menu bar with the item exactly as Rust draws it (`menu_bar_preview`):
 * the alpha mask painted in the panel's ink colour, at half its pixel size as macOS
 * shows a 2× template image.
 */
function MenuBarStrip({ preview }: { preview: MenuBarPreview | null }) {
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx || !preview) return;
    el.width = preview.width;
    el.height = preview.height;
    const alpha = atob(preview.alpha);
    const image = ctx.createImageData(preview.width, preview.height);
    for (let i = 0; i < alpha.length; i += 1) image.data[i * 4 + 3] = alpha.charCodeAt(i);
    ctx.putImageData(image, 0, 0);
    // Tint the mask with the ink colour, whatever form the CSS gives it in.
    ctx.globalCompositeOperation = "source-in";
    ctx.fillStyle = getComputedStyle(el).color;
    ctx.fillRect(0, 0, el.width, el.height);
    ctx.globalCompositeOperation = "source-over";
  }, [preview]);

  return (
    <div className="flex h-9 items-center justify-end gap-3 overflow-hidden rounded-control bg-bar px-3 text-ink">
      <span className="text-fine whitespace-nowrap text-ink-2">Tue 9:41</span>
      <span className="inline-flex items-center rounded-[5px] bg-bar-2 px-1.5 py-[3px]">
        {preview ? (
          <canvas
            ref={canvas}
            role="img"
            aria-label={preview.text || "Yardmaster mark"}
            style={{ width: preview.width / 2, height: preview.height / 2 }}
          />
        ) : (
          <span className="h-[18px] w-[18px]" />
        )}
      </span>
      <span className="h-2.5 w-4 shrink-0 rounded-[2px] bg-ink/60" aria-hidden />
      <span className="h-2.5 w-2.5 shrink-0 rounded-full bg-ink/60" aria-hidden />
    </div>
  );
}

function GripGlyph() {
  return (
    <svg width="10" height="14" viewBox="0 0 10 14" fill="currentColor" aria-hidden>
      {[2, 7, 12].map((y) => (
        <g key={y}>
          <circle cx="3" cy={y} r="1.2" />
          <circle cx="7" cy={y} r="1.2" />
        </g>
      ))}
    </svg>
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

/** Settings → Reclaim: auto clean mode, low-space threshold, the safe targets it may move, and the notices. */
function ReclaimSettings({ settings, save }: { settings: AppSettings; save: Save }) {
  const [status, setStatus] = useState<AutoCleanStatus | null>(null);
  const [rootText, setRootText] = useState("");
  const [rootError, setRootError] = useState<string | null>(null);
  const [rootBusy, setRootBusy] = useState(false);
  const [showPreview, setShowPreview] = useState(false);

  const addRoot = () => {
    if (rootText.trim() === "" || rootBusy) return;
    setRootBusy(true);
    checkReclaimRoot(rootText)
      .then((path) => {
        setRootError(null);
        if (!settings.reclaim_roots.includes(path)) void save({ reclaim_roots: [...settings.reclaim_roots, path] });
        setRootText("");
      })
      .catch((e: unknown) => setRootError(typeof e === "string" ? e : e instanceof Error ? e.message : "Could not check that folder."))
      .finally(() => setRootBusy(false));
  };
  const off = settings.auto_clean === "off";

  const refresh = () => {
    autoCleanStatus()
      .then(setStatus)
      .catch(() => setStatus(null));
  };
  useEffect(refresh, []);

  const saveThen = (patch: Partial<AppSettings>) => save(patch).then(refresh);

  const setMode = (mode: AppSettings["auto_clean"]) => {
    if (settings.auto_clean === "off" && mode !== "off" && settings.auto_clean_targets.length === 0 && status) {
      const ids = status.targets.filter((t) => t.size !== null).map((t) => t.id);
      return saveThen({ auto_clean: mode, auto_clean_targets: ids });
    }
    return saveThen({ auto_clean: mode });
  };

  const toggleTarget = (id: string, on: boolean) => {
    const rest = settings.auto_clean_targets.filter((t) => t !== id);
    return saveThen({ auto_clean_targets: on ? [...rest, id] : rest });
  };

  const groups = (status?.targets ?? []).reduce<{ group: string; targets: AutoCleanStatus["targets"] }[]>((acc, t) => {
    const last = acc[acc.length - 1];
    const hit = acc.find((g) => g.group === t.group) ?? last;
    if (hit && hit.group === t.group) hit.targets.push(t);
    else acc.push({ group: t.group, targets: [t] });
    return acc;
  }, []);

  return (
    <Section title="Reclaim">
      <Field label="Measure in the background" stack>
        <Segmented
          label="Measure in the background"
          value={settings.reclaim_scan}
          onChange={(v) => void save({ reclaim_scan: v })}
          options={[
            { value: "off", label: "Off" },
            { value: "launch", label: "At launch" },
            { value: "daily", label: "Daily" },
            { value: "every_6_hours", label: "Every 6 h" },
          ]}
        />
        <p className="pt-1 text-fine leading-snug text-ink-3">
          Keeps Reclaim's sizes recent so it opens without waiting. Reads only, gently; Measure again works either way.
        </p>
      </Field>
      <Field label="Auto clean" stack>
        <Segmented
          label="Auto clean"
          value={settings.auto_clean}
          onChange={(v) => void setMode(v)}
          options={[
            { value: "off", label: "Off" },
            { value: "daily", label: "Daily" },
            { value: "weekly", label: "Weekly" },
            { value: "monthly", label: "Monthly" },
            { value: "low_space", label: "When space is low" },
          ]}
        />
        <p className="pt-1 text-fine leading-snug text-ink-3">
          Moves the safe caches you tick below to the Trash while Yardmaster runs. Nothing is deleted; put anything back from
          Reclaim → Moved to the Trash. The first run only previews what it would move.
        </p>
      </Field>
      <Field label="Low space below" hint="Used by the auto clean trigger and the notice.">
        <Stepper
          label="Low space threshold"
          value={settings.low_space_gb}
          min={1}
          max={1000}
          step={5}
          unit="GB"
          onChange={(v) => void saveThen({ low_space_gb: v })}
        />
      </Field>
      {status?.last && <p className="px-0.5 text-fine text-ink-3">{status.last}</p>}
      {status?.next && <p className="px-0.5 text-fine text-ink-3">{status.next}</p>}
      {status?.preview && (
        <div className="px-0.5">
          <p className="text-fine text-ink-3">
            {status.preview.summary} ·{" "}
            <button
              type="button"
              className="text-accent-ink hover:underline"
              aria-expanded={showPreview}
              onClick={() => setShowPreview((v) => !v)}
            >
              {showPreview ? "Hide preview" : "Preview…"}
            </button>
          </p>
          {showPreview && (
            <ul className="flex flex-col pt-1">
              {status.preview.targets.map((t) => (
                <li key={t.id} className="flex items-center gap-2 py-0.5 text-meta text-ink">
                  <span className="min-w-0 flex-1 truncate" title={t.name}>
                    {t.name}
                  </span>
                  <span className="tnum shrink-0 font-mono text-fine text-ink-3">{t.size}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {settings.auto_clean !== "off" && status?.skipped.map((s) => (
        <p key={s.id} className="flex items-center gap-2 px-0.5 text-fine text-ink-3">
          <span className="min-w-0 flex-1">Skipped: you put back {s.name} from the Trash</span>
          <button
            type="button"
            className="shrink-0 text-accent-ink hover:underline"
            onClick={() => void autoCleanInclude(s.id).then(refresh)}
          >
            Include again
          </button>
        </p>
      ))}
      {groups.length > 0 && (
        <div className={`flex flex-col gap-2 pt-1 transition-opacity duration-150 ${off ? "opacity-45" : ""}`}>
          {groups.map((g) => (
            <div key={g.group}>
              <h4 className="px-0.5 pb-0.5 text-fine font-medium text-ink-3">{g.group}</h4>
              <ul className="flex flex-col">
                {g.targets.map((t) => (
                  <li key={t.id}>
                    <label className="flex items-center gap-2 rounded-control px-0.5 py-1 text-meta text-ink">
                      <input
                        type="checkbox"
                        className="size-3.5 shrink-0 accent-[var(--accent)]"
                        checked={settings.auto_clean_targets.includes(t.id)}
                        disabled={off}
                        onChange={(e) => void toggleTarget(t.id, e.target.checked)}
                      />
                      <span className="min-w-0 flex-1 truncate" title={t.name}>
                        {t.name}
                      </span>
                      <span className="tnum shrink-0 font-mono text-fine text-ink-3">{t.size ?? "not found"}</span>
                    </label>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )}
      <ReclaimNotices settings={settings} save={save} />
      <div className="pt-1">
        <h4 className="px-0.5 pb-0.5 text-fine font-medium text-ink-3">Project build output</h4>
        <div className="flex flex-col gap-1.5">
          <Switch
            label="Folders agents worked in"
            hint="Looks for node_modules, target, .venv, and other build output in the folders Claude Code and Codex were started in."
            checked={settings.reclaim_agent_folders}
            onChange={(v) => void save({ reclaim_agent_folders: v })}
          />
          <p className="px-0.5 text-fine text-ink-3">Also look in</p>
          {settings.reclaim_roots.length > 0 && (
            <div>
              <ul className="flex flex-col gap-0.5">
                {settings.reclaim_roots.map((r) => (
                  <li key={r} className="flex items-center gap-2 px-0.5">
                    <span className="min-w-0 flex-1 truncate font-mono text-meta text-ink" title={r}>
                      {r}
                    </span>
                    <Button size="sm" onClick={() => void save({ reclaim_roots: settings.reclaim_roots.filter((x) => x !== r) })}>
                      Remove
                    </Button>
                  </li>
                ))}
              </ul>
            </div>
          )}
          <div className="flex items-center gap-2 px-0.5">
            <input
              value={rootText}
              onChange={(e) => {
                setRootText(e.target.value);
                setRootError(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") addRoot();
              }}
              placeholder="~/code"
              aria-label="Folder to look in"
              spellCheck={false}
              className="h-7 min-w-0 flex-1 rounded-control bg-field px-2 font-mono text-ui text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
            />
            <Button size="sm" disabled={rootText.trim() === "" || rootBusy} onClick={addRoot}>
              Add
            </Button>
          </div>
          {rootError && <p className="px-0.5 text-fine text-danger">{rootError}</p>}
          <p className="px-0.5 text-fine text-ink-3">
            Only folders git ignores are offered inside a git repository. Projects untouched for 30 days count as safe; the rest wait
            for review.
          </p>
          <Switch
            label="Old installers in Downloads"
            hint="Disk images, packages, and archives older than 30 days, offered for review. macOS asks for access to Downloads the first time."
            checked={settings.reclaim_downloads}
            onChange={(v) => void save({ reclaim_downloads: v })}
          />
        </div>
      </div>
      <div className="pt-1">
        <h4 className="px-0.5 pb-0.5 text-fine font-medium text-ink-3">Never touch</h4>
        <FolderList
          paths={settings.reclaim_exclude}
          onChange={(paths) => void save({ reclaim_exclude: paths })}
          placeholder="~/code/keep-this"
          ariaLabel="Folder Reclaim never touches"
          help="Reclaim never offers anything inside these folders, or any folder that holds one."
        />
      </div>
    </Section>
  );
}

/** A list of folders typed as paths: each is checked and normalised by the backend before it is added. */
function FolderList({
  paths,
  onChange,
  placeholder,
  ariaLabel,
  help,
}: {
  paths: string[];
  onChange: (paths: string[]) => void;
  placeholder: string;
  ariaLabel: string;
  help: string;
}) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const add = () => {
    if (text.trim() === "" || busy) return;
    setBusy(true);
    checkReclaimRoot(text)
      .then((path) => {
        setError(null);
        if (!paths.includes(path)) onChange([...paths, path]);
        setText("");
      })
      .catch((e: unknown) => setError(typeof e === "string" ? e : e instanceof Error ? e.message : "Could not check that folder."))
      .finally(() => setBusy(false));
  };

  return (
    <div className="flex flex-col gap-1.5">
      {paths.length > 0 && (
        <ul className="flex flex-col gap-0.5">
          {paths.map((p) => (
            <li key={p} className="flex items-center gap-2 px-0.5">
              <span className="min-w-0 flex-1 truncate font-mono text-meta text-ink" title={p}>
                {p}
              </span>
              <Button size="sm" onClick={() => onChange(paths.filter((x) => x !== p))}>
                Remove
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex items-center gap-2 px-0.5">
        <input
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") add();
          }}
          placeholder={placeholder}
          aria-label={ariaLabel}
          spellCheck={false}
          className="h-7 min-w-0 flex-1 rounded-control bg-field px-2 font-mono text-ui text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
        />
        <Button size="sm" disabled={text.trim() === "" || busy} onClick={add}>
          Add
        </Button>
      </div>
      {error && <p className="px-0.5 text-fine text-danger">{error}</p>}
      <p className="px-0.5 text-fine text-ink-3">{help}</p>
    </div>
  );
}

/** Settings → Reclaim → Notifications: low space, worth cleaning, fast growth. All off by default. */
function ReclaimNotices({ settings, save }: { settings: AppSettings; save: Save }) {
  return (
    <div className="pt-1">
      <h4 className="px-0.5 pb-0.5 text-fine font-medium text-ink-3">Notifications</h4>
      <div className="flex flex-col gap-1.5">
        <Switch
          label="Disk space is low"
          hint="Once, when free space falls under the low-space size above."
          checked={settings.notify_low_space}
          onChange={(v) => void save({ notify_low_space: v })}
        />
        <Switch
          label="A lot is safe to clean"
          hint="Once when safe caches pass the size below, in all or in one place alone; again only after they fell well under it."
          checked={settings.notify_reclaim_worth}
          onChange={(v) => void save({ notify_reclaim_worth: v })}
        />
        <Field label="Safe to clean above" disabled={!settings.notify_reclaim_worth}>
          <Stepper
            label="Safe to clean threshold"
            value={settings.reclaim_worth_gb}
            min={1}
            max={1000}
            step={5}
            unit="GB"
            onChange={(v) => void save({ reclaim_worth_gb: v })}
          />
        </Field>
        <Switch
          label="Dev data grows fast"
          hint="At most once a day, from the daily growth record. Names what grew most."
          checked={settings.notify_reclaim_growth}
          onChange={(v) => void save({ notify_reclaim_growth: v })}
        />
        <Field label="Growth in a day above" disabled={!settings.notify_reclaim_growth}>
          <Stepper
            label="Daily growth threshold"
            value={settings.reclaim_growth_gb}
            min={1}
            max={1000}
            step={1}
            unit="GB"
            onChange={(v) => void save({ reclaim_growth_gb: v })}
          />
        </Field>
        <p className="px-0.5 text-fine leading-snug text-ink-3">
          Read from the last measurement; nothing scans for them. A notice shows sizes and names only
          {IS_WINDOWS ? "." : ", and clicking it opens Reclaim on that item."}
        </p>
      </div>
    </div>
  );
}

function Section({ title, trailing, children }: { title: string; trailing?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="border-t border-line py-3 first:border-t-0">
      <div className="mb-1.5 flex items-center justify-between">
        <h3 className="text-ui font-semibold text-ink-2">{title}</h3>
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
