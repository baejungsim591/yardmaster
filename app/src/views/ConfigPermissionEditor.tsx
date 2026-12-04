import { useState } from "react";
import { Icon } from "../components/icons";
import { Button } from "../components/ui";
import { Segmented } from "../components/Segmented";
import type { Agent, ConfigPermissionSection, PermissionEdit } from "../types";
import { agentKey } from "./ConfigParts";

/**
 * In-app editing of one settings file's permissions. Nothing is written from here: each
 * Preview asks Rust for a dry run with a diff (`planPermissionEdit`), and saving is the
 * same preview and apply flow as every other change to what agents load. Rust decides
 * what may be written; the choices below only mirror it (the modes that turn every check
 * off are not offered).
 */

/** The file kinds the editor opens, by agent and file name. */
export function editableKind(agent: Agent, path: string): "claude" | "codex" | null {
  const name = path.split(/[\\/]/).pop() ?? "";
  const id = agentKey(agent);
  if (id === "claude-code" && (name === "settings.json" || name === "settings.local.json")) return "claude";
  if (id === "codex" && name === "config.toml") return "codex";
  return null;
}

const LISTS = ["allow", "ask", "deny"] as const;
type ListKey = (typeof LISTS)[number];

const LIST_HINT: Record<ListKey, string> = {
  allow: "Runs without asking",
  ask: "Always asks first",
  deny: "Never runs",
};

const CLAUDE_MODES = [
  { value: "default", label: "default", title: "Asks before each tool that is not allowed" },
  { value: "acceptEdits", label: "acceptEdits", title: "Edits files without asking" },
  { value: "plan", label: "plan", title: "Reads and plans; changes nothing" },
] as const;

const CODEX_APPROVAL = [
  { value: "untrusted", label: "untrusted", title: "Asks before anything that is not a known safe read" },
  { value: "on-request", label: "on-request", title: "The model asks when it needs to" },
  { value: "on-failure", label: "on-failure", title: "Asks only when a sandboxed command fails" },
  { value: "never", label: "never", title: "Never asks; failures go back to the model" },
] as const;

const CODEX_SANDBOX = [
  { value: "read-only", label: "read-only", title: "Reads only" },
  { value: "workspace-write", label: "workspace-write", title: "Writes inside the workspace" },
] as const;

function valuesOf(section: ConfigPermissionSection, setting: string): string[] {
  return section.rows.find((r) => r.setting === setting)?.values ?? [];
}

function linesOf(text: string): string[] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
}

function same(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

export function PermissionEditor({
  agent,
  section,
  busy,
  onPreview,
  onClose,
}: {
  agent: Agent;
  section: ConfigPermissionSection;
  busy: boolean;
  onPreview: (edit: PermissionEdit) => void;
  onClose: () => void;
}) {
  const kind = editableKind(agent, section.path);
  const preview = (setting: string, values: string[]) => onPreview({ agent, path: section.path, setting, values });
  return (
    <div className="mx-3 mb-2 rounded-row border border-line bg-surface p-2.5">
      {kind === "claude" && <ClaudeEditor section={section} busy={busy} onPreview={preview} />}
      {kind === "codex" && <CodexEditor section={section} busy={busy} onPreview={preview} />}
      <div className="mt-2 flex items-center gap-1.5">
        <span className="mr-auto truncate text-fine text-ink-3">Each change is previewed as a diff and backed up before it is saved.</span>
        <Button size="sm" onClick={onClose}>
          Done
        </Button>
      </div>
    </div>
  );
}

function ClaudeEditor({
  section,
  busy,
  onPreview,
}: {
  section: ConfigPermissionSection;
  busy: boolean;
  onPreview: (setting: string, values: string[]) => void;
}) {
  const [list, setList] = useState<ListKey>("allow");
  const saved = (k: ListKey) => valuesOf(section, `permissions.${k}`);
  const [drafts, setDrafts] = useState<Record<ListKey, string>>(() => ({
    allow: saved("allow").join("\n"),
    ask: saved("ask").join("\n"),
    deny: saved("deny").join("\n"),
  }));
  const savedMode = valuesOf(section, "permissions.defaultMode")[0] ?? "";
  const offered = CLAUDE_MODES.some((m) => m.value === savedMode);
  const [mode, setMode] = useState<string>(offered ? savedMode : "");
  const changed = (k: ListKey) => !same(linesOf(drafts[k]), saved(k));
  const count = (k: ListKey) => linesOf(drafts[k]).length;
  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center gap-2">
        <span className="w-24 shrink-0 font-mono text-meta font-semibold text-ink">defaultMode</span>
        <Segmented size="sm" label="Default mode" value={mode} options={CLAUDE_MODES} onChange={setMode} overflow="scroll" />
        {mode !== "" && mode !== savedMode && (
          <Button size="sm" variant="accent" icon={<Icon.Check />} disabled={busy} onClick={() => onPreview("permissions.defaultMode", [mode])}>
            Preview
          </Button>
        )}
      </div>
      {!offered && savedMode !== "" && (
        <p className="text-fine text-ink-3">
          Set to <span className="font-mono">{savedMode}</span>. Yardmaster does not set that mode; pick another to replace it.
        </p>
      )}
      <div className="flex flex-col gap-1">
        <div className="flex items-center gap-2">
          <Segmented
            size="sm"
            label="Rule list"
            value={list}
            onChange={setList}
            overflow="scroll"
            options={LISTS.map((k) => ({ value: k, label: `${k} ${count(k)}${changed(k) ? " •" : ""}`, title: LIST_HINT[k] }))}
          />
          <span className="truncate text-fine text-ink-3">{LIST_HINT[list]} · one rule per line</span>
        </div>
        <textarea
          aria-label={`permissions.${list}`}
          value={drafts[list]}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          placeholder="e.g. Bash(npm run test:*), Read(./src/**), mcp__github"
          onChange={(e) => {
            const text = e.target.value;
            setDrafts((d) => ({ ...d, [list]: text }));
          }}
          rows={Math.min(14, Math.max(5, count(list) + 1))}
          className="scroll w-full resize-y rounded-row bg-field p-2 font-mono text-fine leading-relaxed whitespace-pre text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3/70 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
        />
        <div className="flex items-center justify-end gap-1.5">
          {changed(list) && (
            <Button size="sm" onClick={() => setDrafts((d) => ({ ...d, [list]: saved(list).join("\n") }))}>
              Reset
            </Button>
          )}
          <Button
            size="sm"
            variant="accent"
            icon={<Icon.Check />}
            disabled={busy || !changed(list)}
            onClick={() => onPreview(`permissions.${list}`, linesOf(drafts[list]))}
          >
            Preview {list}
          </Button>
        </div>
      </div>
    </div>
  );
}

function CodexEditor({
  section,
  busy,
  onPreview,
}: {
  section: ConfigPermissionSection;
  busy: boolean;
  onPreview: (setting: string, values: string[]) => void;
}) {
  return (
    <div className="flex flex-col gap-2">
      <Choice setting="approval_policy" options={CODEX_APPROVAL} section={section} busy={busy} onPreview={onPreview} />
      <Choice setting="sandbox_mode" options={CODEX_SANDBOX} section={section} busy={busy} onPreview={onPreview} />
    </div>
  );
}

function Choice({
  setting,
  options,
  section,
  busy,
  onPreview,
}: {
  setting: string;
  options: readonly { value: string; label: string; title: string }[];
  section: ConfigPermissionSection;
  busy: boolean;
  onPreview: (setting: string, values: string[]) => void;
}) {
  const saved = valuesOf(section, setting)[0] ?? "";
  const offered = options.some((o) => o.value === saved);
  const [value, setValue] = useState<string>(offered ? saved : "");
  return (
    <div className="flex flex-col gap-0.5">
      <div className="flex flex-wrap items-center gap-2">
        <span className="w-32 shrink-0 font-mono text-meta font-semibold text-ink">{setting}</span>
        <Segmented size="sm" label={setting} value={value} options={options} onChange={setValue} overflow="scroll" />
        {value !== "" && value !== saved && (
          <Button size="sm" variant="accent" icon={<Icon.Check />} disabled={busy} onClick={() => onPreview(setting, [value])}>
            Preview
          </Button>
        )}
      </div>
      {!offered && saved !== "" && (
        <p className="text-fine text-ink-3">
          Set to <span className="font-mono">{saved}</span>. Yardmaster does not set that value; pick another to replace it.
        </p>
      )}
    </div>
  );
}
