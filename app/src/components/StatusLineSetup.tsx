import { useCallback, useEffect, useState } from "react";
import { applyWrite, copyText, limitsRelay, planStatusline } from "../lib/ipc";
import type { RelayStatus, WritePreview } from "../types";
import { GIT_BASH_NOTE, HelpButton, IS_WINDOWS, RelayGuide } from "./RelayGuide";
import { Button } from "./ui";
import { WritePanel, type WriteFlow } from "./WritePreview";

const NOTE = "Only statusLine changes.";

/**
 * Claude Code hands its plan limits only to its status line. Two ways to connect it:
 * copy the line and paste it yourself (first), or "Set up", which previews the change
 * to `~/.claude/settings.json` and applies exactly that through Rust's write path
 * (`plan_statusline` → `apply_write`: backup, atomic write, read-back), with an undo.
 * The "?" opens a step-by-step guide to the copy path. Used by the Limits tab (with the
 * copy buttons) and Settings (which shows the lines itself).
 */
export function StatusLineSetup({ withCopy }: { withCopy: boolean }) {
  const [relay, setRelay] = useState<RelayStatus | null>(null);
  const [copied, setCopied] = useState<"line" | "command" | null>(null);
  const [flow, setFlow] = useState<WriteFlow>({ phase: "idle" });
  const [guide, setGuide] = useState(false);

  const refresh = useCallback(() => {
    limitsRelay()
      .then(setRelay)
      .catch(() => setRelay(null));
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(null), 1800);
    return () => clearTimeout(t);
  }, [copied]);

  if (!relay) return null;

  const copy = (which: "line" | "command", text: string) => {
    copyText(text)
      .then(() => setCopied(which))
      .catch(() => setCopied(null));
  };
  const plan = (undo: boolean) => {
    setGuide(false);
    setFlow({ phase: "planning", label: undo ? "Checking what undo would change…" : "Checking your status line…" });
    planStatusline(undo)
      .then((preview) => setFlow({ phase: "preview", preview, note: NOTE }))
      .catch((e: unknown) => setFlow({ phase: "failed", message: String(e) }));
  };
  const apply = (preview: WritePreview, note: string) => {
    setFlow({ phase: "applying", preview, note });
    applyWrite(preview.plan_id)
      .then((result) => {
        setFlow({ phase: "done", title: preview.title, result });
        refresh();
      })
      .catch((e: unknown) => setFlow({ phase: "failed", message: String(e) }));
  };
  const busy = flow.phase !== "idle" && flow.phase !== "done" && flow.phase !== "failed";

  return (
    <div className="flex flex-col gap-2">
      {relay.installed ? (
        <div className="flex flex-col gap-2 rounded-control bg-wash px-2.5 py-2">
          <p className="text-meta leading-snug text-ink-2 [text-wrap:pretty]">
            {relay.connected
              ? "Your status line hands Claude Code's limits to Yardmaster."
              : "Set up. Send a message in Claude Code in a terminal; the limits show here after its first reply. The desktop app has no status line, so it never hands them over."}
          </p>
          <div className="flex items-center gap-1.5">
            <Button onClick={() => plan(true)} disabled={busy} title="Put the status line back the way it was">
              Undo setup
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-col gap-2 rounded-control bg-wash px-2.5 py-2">
          <p className="text-meta leading-snug text-ink-2 [text-wrap:pretty]">
            {withCopy ? (
              <>
                Paste this line into your status line script, after <span className="font-mono">input=$(cat)</span>. No
                status line yet? Copy the command instead, or let Yardmaster set it up.
              </>
            ) : (
              "Or let Yardmaster add it to your status line, with a preview, a backup, and an undo."
            )}
          </p>
          {IS_WINDOWS && <p className="text-fine leading-snug text-ink-3">{GIT_BASH_NOTE}</p>}
          <div className="flex flex-wrap items-center gap-1.5">
            {withCopy && (
              <>
                <Button variant="accent" onClick={() => copy("line", relay.script_line)} title="Copy the line for your status line script">
                  {copied === "line" ? "Copied" : "Copy line"}
                </Button>
                <Button variant="tint" onClick={() => copy("command", relay.command)} title="Copy a status line command to use as is">
                  {copied === "command" ? "Copied" : "Copy command"}
                </Button>
              </>
            )}
            <Button
              variant={withCopy ? "tint" : "accent"}
              onClick={() => plan(false)}
              disabled={busy}
              title="Preview the change to ~/.claude/settings.json, then apply it"
            >
              Set up
            </Button>
            <span className="ml-auto">
              <HelpButton open={guide} onClick={() => setGuide((g) => !g)} label="How to set it up by hand" />
            </span>
          </div>
        </div>
      )}
      {guide && !relay.installed && <RelayGuide relay={relay} onClose={() => setGuide(false)} />}
      <WritePanel flow={flow} onApply={apply} onClose={() => setFlow({ phase: "idle" })} />
    </div>
  );
}
