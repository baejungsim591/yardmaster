import { useEffect, useState } from "react";
import { autostartEnabled, setAutostart, updateSettings } from "../lib/ipc";
import type { AppSettings, ConfigPayload } from "../types";

interface Props {
  payload: ConfigPayload;
  onClose: () => void;
}

export function Settings({ payload, onClose }: Props) {
  const settings = payload.config.app;
  const [shortcut, setShortcut] = useState(settings.shortcut ?? "");
  const [shortcutError, setShortcutError] = useState<string | null>(null);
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

  const save = (patch: Partial<AppSettings>) => {
    updateSettings({ ...settings, ...patch }).catch((e: unknown) => setShortcutError(String(e)));
  };

  const applyShortcut = () => {
    const next = shortcut.trim() === "" ? null : shortcut.trim();
    if (next === settings.shortcut) return;
    setShortcutError(null);
    updateSettings({ ...settings, shortcut: next })
      .then(() => setShortcutError(null))
      .catch((e: unknown) => setShortcutError(String(e)));
  };

  const toggleAutostart = () => {
    const next = !(autostart ?? false);
    setAutostartError(null);
    setAutostart(next)
      .then(() => setAutostartState(next))
      .catch((e: unknown) => setAutostartError(String(e)));
  };

  return (
    <main className="scroll flex-1 overflow-y-auto px-3 pb-3 text-xs">
      <div className="mb-3 flex items-center justify-between">
        <h2 className="text-sm font-semibold">Settings</h2>
        <button
          type="button"
          onClick={onClose}
          className="rounded-md px-2 py-1 text-[11px] text-slate-500 hover:bg-black/5 dark:hover:bg-white/10"
        >
          Done
        </button>
      </div>

      <Section title="Shortcut">
        <div className="flex items-center gap-2">
          <input
            type="text"
            value={shortcut}
            onChange={(e) => setShortcut(e.target.value)}
            onBlur={applyShortcut}
            onKeyDown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            }}
            placeholder="Disabled"
            spellCheck={false}
            className="flex-1 rounded-md border border-black/10 bg-black/5 px-2 py-1 font-mono text-xs outline-none focus:border-sky-400 dark:border-white/10 dark:bg-white/5"
          />
          <span className="text-[11px] text-slate-400">toggles the popover</span>
        </div>
        <p className="mt-1 text-[11px] text-slate-500 dark:text-slate-400">
          Modifiers: Alt, Shift, Control, Super, CmdOrCtrl. Leave empty to disable.
        </p>
        {shortcutError && <p className="mt-1 text-[11px] text-red-600 dark:text-red-400">{shortcutError}</p>}
      </Section>

      <Section title="Notifications">
        <Toggle
          label="New dev port appears while the popover is hidden"
          checked={settings.notify_new_ports}
          onChange={(v) => save({ notify_new_ports: v })}
        />
        <Toggle
          label="A server looks orphaned (agent session ended, folder deleted)"
          checked={settings.notify_orphans}
          onChange={(v) => save({ notify_orphans: v })}
        />
      </Section>

      <Section title="List">
        <Toggle
          label="Always show system, editor, and hidden ports"
          checked={settings.show_hidden}
          onChange={(v) => save({ show_hidden: v })}
        />
      </Section>

      <Section title="Startup">
        <Toggle
          label="Launch PortKit at login"
          checked={autostart ?? false}
          disabled={autostart === null}
          onChange={toggleAutostart}
        />
        {autostartError && <p className="mt-1 text-[11px] text-red-600 dark:text-red-400">{autostartError}</p>}
      </Section>

      <Section title="Keyboard">
        <dl className="grid grid-cols-[92px_1fr] gap-y-0.5 text-[11px] text-slate-600 dark:text-slate-300">
          <Key k="↑ ↓" v="select row" />
          <Key k="Enter" v="expand / collapse" />
          <Key k="⌘O" v="open in browser" />
          <Key k="⌘⇧C" v="copy port" />
          <Key k="⌘P" v="pin / unpin" />
          <Key k="⌘," v="settings" />
          <Key k="Esc" v="collapse, clear filter, hide" />
        </dl>
      </Section>

      <Section title="Config file">
        <p className="break-all font-mono text-[11px] text-slate-500 dark:text-slate-400">
          {payload.path ?? "no config directory known"}
        </p>
        <p className="mt-1 text-[11px] text-slate-500 dark:text-slate-400">
          Labels, pins, hidden ports, and extra protected process names live here and are
          shared with the CLI.
        </p>
        {payload.error && <p className="mt-1 text-[11px] text-red-600 dark:text-red-400">{payload.error}</p>}
      </Section>
    </main>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="mb-4">
      <h3 className="mb-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-400">{title}</h3>
      <div className="flex flex-col gap-1.5">{children}</div>
    </section>
  );
}

function Toggle({
  label,
  checked,
  disabled = false,
  onChange,
}: {
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className={`flex items-center justify-between gap-3 ${disabled ? "opacity-50" : ""}`}>
      <span className="text-xs">{label}</span>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${
          checked ? "bg-sky-500" : "bg-slate-300 dark:bg-slate-600"
        }`}
      >
        <span
          className={`absolute top-0.5 h-4 w-4 rounded-full bg-white shadow transition-transform ${
            checked ? "translate-x-4" : "translate-x-0.5"
          }`}
        />
      </button>
    </label>
  );
}

function Key({ k, v }: { k: string; v: string }) {
  return (
    <>
      <dt className="font-mono">{k}</dt>
      <dd>{v}</dd>
    </>
  );
}
