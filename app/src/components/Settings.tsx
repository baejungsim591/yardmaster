import { useEffect, useState } from "react";
import { autostartEnabled, setAutostart, updateSettings } from "../lib/ipc";
import type { AppSettings, ConfigPayload } from "../types";
import { Button, Kbd, Switch } from "./ui";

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

  const toggleAutostart = (next: boolean) => {
    setAutostartError(null);
    setAutostart(next)
      .then(() => setAutostartState(next))
      .catch((e: unknown) => setAutostartError(String(e)));
  };

  return (
    <main className="scroll rise flex-1 overflow-y-auto px-3 pb-3">
      <div className="flex items-center justify-between pt-1 pb-2">
        <h2 className="text-[13px] font-semibold tracking-[-0.01em] text-ink">Settings</h2>
        <Button onClick={onClose}>Done</Button>
      </div>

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
            className="h-7 flex-1 rounded-control bg-field px-2 font-mono text-[12px] text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
          />
          <span className="text-[11px] text-ink-3">toggles the popover</span>
        </div>
        <p className="text-[11px] leading-snug text-ink-3">
          Modifiers: Alt, Shift, Control, Super, CmdOrCtrl. Leave empty to disable.
        </p>
        {shortcutError && <Problem>{shortcutError}</Problem>}
      </Section>

      <Section title="Notifications">
        <Switch
          label="New dev server appears"
          hint="Only while the popover is hidden. Bursts collapse into one notice."
          checked={settings.notify_new_ports}
          onChange={(v) => save({ notify_new_ports: v })}
        />
        <Switch
          label="A server is left behind"
          hint="Its agent session ended or its folder was deleted."
          checked={settings.notify_orphans}
          onChange={(v) => save({ notify_orphans: v })}
        />
      </Section>

      <Section title="List">
        <Switch
          label="Always show system, editor, and hidden ports"
          checked={settings.show_hidden}
          onChange={(v) => save({ show_hidden: v })}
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

      <Section title="Keyboard">
        <dl className="grid grid-cols-[auto_1fr] items-center gap-x-3 gap-y-1.5 text-[11.5px] text-ink-2">
          <Key keys={["↑", "↓"]} v="select row" />
          <Key keys={["↩"]} v="expand or collapse" />
          <Key keys={["⌘", "O"]} v="open in browser" />
          <Key keys={["⌘", "⇧", "C"]} v="copy port" />
          <Key keys={["⌘", "P"]} v="pin or unpin" />
          <Key keys={["⌘", "R"]} v="rescan" />
          <Key keys={["⌘", ","]} v="settings" />
          <Key keys={["esc"]} v="collapse, clear filter, then hide" />
        </dl>
      </Section>

      <Section title="Config file">
        <p className="font-mono text-[11px] leading-snug break-all text-ink-3">
          {payload.path ?? "no config directory known"}
        </p>
        <p className="text-[11px] leading-snug text-ink-3">
          Labels, pins, hidden ports, and extra protected process names live here and are shared
          with the CLI.
        </p>
        {payload.error && <Problem>{payload.error}</Problem>}
      </Section>
    </main>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="border-t border-line py-3 first:border-t-0">
      <h3 className="small-caps mb-1.5 text-[12px] font-semibold text-ink-3">{title}</h3>
      <div className="flex flex-col gap-1.5">{children}</div>
    </section>
  );
}

function Problem({ children }: { children: React.ReactNode }) {
  return <p className="text-[11px] leading-snug text-danger">{children}</p>;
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
