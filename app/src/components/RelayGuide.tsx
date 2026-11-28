import { useEffect, useState, type ReactNode } from "react";
import { copyText } from "../lib/ipc";
import type { RelayStatus } from "../types";
import { Icon } from "./icons";
import { Button, Segmented } from "./ui";

/*
 * A step-by-step guide for adding Yardmaster's relay to Claude Code by hand, for those
 * who would rather copy than let "Set up" edit the status line for them.
 */

type Path = "new" | "script";

/** True in a Windows WebView (no platform command exists; the user agent names it). */
export const IS_WINDOWS = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

/** Windows runs the statusLine command through Git Bash. */
export const GIT_BASH_NOTE =
  "On Windows, Claude Code runs the status line command through Git Bash, so Git for Windows must be installed for the relay to work.";

/** Small "?" button that opens and closes the guide. */
export function HelpButton({ open, onClick, label }: { open: boolean; onClick: () => void; label: string }) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-expanded={open}
      onClick={onClick}
      className={`grid h-7 w-7 place-items-center rounded-control text-ui font-medium transition-[background-color,color,transform] duration-150 ease-out-quick hover:bg-wash active:scale-95 ${
        open ? "bg-accent/15 text-accent-ink" : "text-ink-2 hover:text-ink"
      }`}
    >
      ?
    </button>
  );
}

type LineKind = "context" | "add" | "dim";

interface MockLine {
  kind: LineKind;
  text: string;
}

const LINE_LOOK: Record<LineKind, { bg: string; sign: string; ink: string }> = {
  context: { bg: "", sign: " ", ink: "text-ink" },
  dim: { bg: "", sign: " ", ink: "text-ink-3" },
  add: { bg: "bg-live/10", sign: "+", ink: "text-ink" },
};

/** A file with its name on top; added lines sit on `live` with a "+" gutter, like the rule-edit diff. */
function FileMock({ name, lines }: { name: string; lines: MockLine[] }) {
  return (
    <div className="overflow-hidden rounded-row bg-field">
      <div className="border-b border-line px-2 py-1 font-mono text-fine text-ink-3 break-all">{name}</div>
      <div className="py-1 font-mono text-fine">
        {lines.map((l, i) => {
          const look = LINE_LOOK[l.kind];
          return (
            <div key={i} className={`flex items-baseline ${look.bg}`}>
              <span
                aria-label={l.kind === "add" ? "added line" : undefined}
                className={`w-4 shrink-0 select-none text-center ${l.kind === "add" ? "text-live" : "text-ink-3"}`}
              >
                {look.sign}
              </span>
              <span className={`min-w-0 whitespace-pre-wrap break-all pr-2 ${look.ink}`}>{l.text}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** One numbered step; the thin line under the badge joins it to the next step. */
function Step({ n, last = false, children }: { n: number; last?: boolean; children: ReactNode }) {
  return (
    <li className="flex gap-2.5">
      <div className="flex w-[18px] shrink-0 flex-col items-center">
        <span className="tnum grid h-[18px] w-[18px] place-items-center rounded-full bg-field text-fine font-medium text-ink-2">{n}</span>
        {!last && <span aria-hidden className="mt-1 w-px flex-1 bg-line" />}
      </div>
      <div className={`flex min-w-0 flex-1 flex-col gap-1.5 ${last ? "" : "pb-3"}`}>{children}</div>
    </li>
  );
}

function StepText({ children }: { children: ReactNode }) {
  return <p className="pt-px text-meta leading-snug text-ink-2 [text-wrap:pretty]">{children}</p>;
}

function Mono({ children }: { children: ReactNode }) {
  return <span className="font-mono text-ink">{children}</span>;
}

export function RelayGuide({ relay, onClose }: { relay: RelayStatus; onClose: () => void }) {
  const [path, setPath] = useState<Path>("new");
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 1800);
    return () => clearTimeout(t);
  }, [copied]);

  const choose = (next: Path) => {
    setPath(next);
    setCopied(false);
  };

  const copy = (text: string) => {
    copyText(text)
      .then(() => setCopied(true))
      .catch(() => setCopied(false));
  };

  const copyButton = (text: string, label: string) => (
    <div>
      <Button variant="tint" size="sm" icon={copied ? <Icon.Check /> : <Icon.Copy />} onClick={() => copy(text)}>
        {copied ? "Copied" : label}
      </Button>
    </div>
  );

  const commandLines: MockLine[] = [
    { kind: "context", text: "{" },
    { kind: "dim", text: '  "model": "…",' },
    { kind: "add", text: '  "statusLine": {' },
    { kind: "add", text: '    "type": "command",' },
    { kind: "add", text: `    "command": "${relay.command}"` },
    { kind: "add", text: "  }" },
    { kind: "context", text: "}" },
  ];

  const scriptLines: MockLine[] = [
    { kind: "context", text: "#!/bin/sh" },
    { kind: "context", text: "input=$(cat)" },
    { kind: "add", text: relay.script_line },
    { kind: "dim", text: "… your status line …" },
  ];

  return (
    <section aria-label="Set up the Claude Code limits by hand" className="flex flex-col gap-2.5 rounded-control bg-wash px-2.5 py-2">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-ui font-medium text-ink">Set it up by hand</h3>
        <button
          type="button"
          title="Close the guide"
          aria-label="Close the guide"
          onClick={onClose}
          className="grid h-6 w-6 place-items-center rounded-control text-ink-2 transition-[background-color,color] duration-150 ease-out-quick hover:bg-wash-2 hover:text-ink"
        >
          <Icon.Close />
        </button>
      </div>

      <p className="text-meta leading-snug text-ink-3 [text-wrap:pretty]">
        Claude Code shows the 5-hour and weekly limits only to its status line command. Passing that input through
        Yardmaster&rsquo;s relay lets Yardmaster read them.
      </p>

      {IS_WINDOWS && <p className="text-meta leading-snug text-ink-3 [text-wrap:pretty]">{GIT_BASH_NOTE}</p>}

      <Segmented<Path>
        value={path}
        onChange={choose}
        label="Your status line"
        options={[
          { value: "new", label: "No status line yet" },
          { value: "script", label: "I have a script" },
        ]}
      />

      {path === "new" ? (
        <ol className="flex flex-col">
          <Step n={1}>
            <StepText>
              Open <Mono>~/.claude/settings.json</Mono>. Create it if it is missing.
            </StepText>
          </Step>
          <Step n={2}>
            <StepText>
              Add the <Mono>statusLine</Mono> entry. If the file already has other keys, put it inside the outer braces and
              add a comma after the line before it.
            </StepText>
            <FileMock name="~/.claude/settings.json" lines={commandLines} />
            {copyButton(relay.command, "Copy command")}
          </Step>
          <Step n={3} last>
            <StepText>Send a message in Claude Code in a terminal (the desktop app has no status line). After its first reply the limits show up here.</StepText>
            <p className="text-fine text-ink-3">Only Pro and Max plans have limits.</p>
          </Step>
        </ol>
      ) : (
        <ol className="flex flex-col">
          <Step n={1}>
            <StepText>
              Open the script named in <Mono>statusLine.command</Mono> inside <Mono>~/.claude/settings.json</Mono>.
            </StepText>
          </Step>
          <Step n={2}>
            <StepText>
              Paste the line right after <Mono>input=$(cat)</Mono>. If your script has no such line, add it as the first
              line and read from <Mono>$input</Mono>.
            </StepText>
            <FileMock name="statusline.sh" lines={scriptLines} />
            {copyButton(relay.script_line, "Copy line")}
          </Step>
          <Step n={3} last>
            <StepText>Send a message in Claude Code in a terminal (the desktop app has no status line). After its first reply the limits show up here.</StepText>
            <p className="text-fine text-ink-3">Only Pro and Max plans have limits.</p>
          </Step>
        </ol>
      )}
    </section>
  );
}
