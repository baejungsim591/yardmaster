import { useEffect, useRef, useState } from "react";
import { AgentTile, Icon } from "../components/icons";
import { Button, IconButton, Segmented, SkeletonRows } from "../components/ui";
import { RuleEditor, type EditorState } from "../components/RuleEditor";
import { WritePanel, type WriteFlow } from "../components/WritePreview";
import type { SessionsState } from "../hooks/useSessions";
import {
  applyWrite,
  checkMcpServers,
  copyText,
  getAgentConfig,
  getConfigUsage,
  planDriftFix,
  planMcpConnect,
  planMcpCopy,
  planMcpDisconnect,
  planPermissionEdit,
  planRuleEdit,
  planRuleRestore,
  planSkillInstall,
  planSkillLinks,
  planSkillUpdate,
  planSkillUpdates,
  checkSkillUpdates,
  readRuleFile,
} from "../lib/ipc";
import type {
  AgentConfigPayload,
  AgentConfigRequest,
  ConfigFinding,
  ConfigPermissionGroup,
  ConfigPermissionSection,
  ConfigUsage,
  HealthRow,
  Agent,
  McpCopyRequest,
  SkillLinkRequest,
  SkillUpdateRow,
  WritePreview,
  PermissionEdit,
} from "../types";
import { Budget } from "./ConfigBudget";
import { Hooks } from "./ConfigHooks";
import { McpList } from "./ConfigMcp";
import { Chevron, Empty, RowActions, WarnMark, agentKey, messageOf, useOpenSet } from "./ConfigParts";
import { PermissionEditor, editableKind } from "./ConfigPermissionEditor";
import { Rules } from "./ConfigRules";
import { Footnotes } from "./ReclaimAgents";
import { Skills } from "./ConfigSkills";
import { ViewHeader } from "./ViewHeader";

type Section = "overview" | "budget" | "mcp" | "skills" | "rules" | "hooks" | "permissions";
type AgentChoice = "all" | NonNullable<AgentConfigRequest["agent"]>;

const SECTIONS: { value: Section; label: string; title: string }[] = [
  { value: "overview", label: "Overview", title: "What deserves a look" },
  { value: "budget", label: "Budget", title: "What every session starts with, per project (an estimate)" },
  { value: "mcp", label: "MCP", title: "MCP servers, grouped across agents" },
  { value: "skills", label: "Skills", title: "Skills each agent sees, copies that drifted, and SKILL.md files that break the spec" },
  { value: "rules", label: "Rules", title: "CLAUDE.md, AGENTS.md, GEMINI.md and friends" },
  { value: "hooks", label: "Hooks", title: "Commands agents run on events" },
  { value: "permissions", label: "Permissions", title: "Approval and sandbox settings" },
];

const AGENTS: { value: AgentChoice; label: string }[] = [
  { value: "all", label: "All agents" },
  { value: "claude-code", label: "Claude Code" },
  { value: "codex", label: "Codex" },
  { value: "cursor", label: "Cursor" },
  { value: "gemini-cli", label: "Gemini CLI" },
  { value: "opencode", label: "OpenCode" },
  { value: "antigravity", label: "Antigravity" },
  { value: "pi", label: "Pi" },
  { value: "qwen-code", label: "Qwen Code" },
  { value: "kimi-code", label: "Kimi Code" },
];

const MCP_NOTE = "Yardmaster runs each agent's own command";
const SKILL_NOTE = "Skills are shared as links into ~/.agents/skills; nothing is copied";
const INSTALL_NOTE = "Nothing from the skill runs; its files are written as they are, then read back";
const UPDATE_NOTE = "Replaces the folder only if it has not changed since this preview; the old one is kept as a backup";
const UPDATE_ALL_NOTE = "Replaces each folder only if it has not changed since this preview; every old version is kept as a backup";
const RULE_NOTE = "Replaces the file only if it has not changed since this preview";
const PERMISSION_NOTE = "Changes only this setting, and only if the file has not changed since this preview";

/**
 * What each agent loads from disk: MCP servers, skills, rule files, hooks, permissions.
 * Shown read-only; the only changes are copying an MCP server to other agents, linking
 * or unlinking skills, installing a skill from GitHub, and saving a rule file, fixing
 * drift between two, or restoring one from a backup, each a dry run first (`planMcpCopy`,
 * `planSkillLinks`, `planSkillInstall`, `planRuleEdit`, `planDriftFix`,
 * `planRuleRestore`), then exactly that plan
 * (`applyWrite`). A health check starts one server on request (`checkMcpServers`).
 * Every label and every check is made in Rust (`config_view.rs`, `health_view.rs`,
 * `write_view.rs`, `yardmaster_agents`). The view stays mounted across tab switches, so
 * a running check, an open editor, and their results survive them.
 */
/**
 * `onWarnings` gets the warning count of every agent's config each time the "All agents"
 * view is read, for the nav badge; nothing reads the config before this view first opens.
 */
export function ConfigView({ sessions, onWarnings }: { sessions: SessionsState; onWarnings?: (count: number) => void }) {
  const { data, loading, error, refresh } = sessions;
  const [section, setSection] = useState<Section>("overview");
  const [agent, setAgent] = useState<AgentChoice>("all");
  const [config, setConfig] = useState<AgentConfigPayload | null>(null);
  /** The agent choice `config` answers; while it differs from the control, a new one is loading. */
  const [shownFor, setShownFor] = useState<AgentChoice>("all");
  const [configError, setConfigError] = useState<string | null>(null);
  const [flow, setFlow] = useState<WriteFlow>({ phase: "idle" });
  /** Bumped after a change so the config is read from disk again. */
  const [reload, setReload] = useState(0);
  /** The rule file open in the editor; hidden while a preview of its change is shown. */
  const [editor, setEditor] = useState<EditorState | null>(null);
  /** The source typed in "Add a skill"; kept so a cancelled preview does not lose it. */
  const [skillSpec, setSkillSpec] = useState("");
  /** The latest health check of each MCP server group, by identity. */
  const [health, setHealth] = useState<Readonly<Record<string, HealthRow>>>({});
  /** Groups being checked right now (a check takes up to 10 s). */
  const [checking, setChecking] = useState<ReadonlySet<string>>(new Set());
  const [healthError, setHealthError] = useState<string | null>(null);
  /** Use counts from the transcripts; computed on request, as it reads the history. */
  const [usage, setUsage] = useState<ConfigUsage | null>(null);
  const [counting, setCounting] = useState(false);
  const [usageError, setUsageError] = useState<string | null>(null);
  /** The latest update check of each skill, by folder name; asked of GitHub on a click only. */
  const [updates, setUpdates] = useState<Readonly<Record<string, SkillUpdateRow>>>({});
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  /**
   * Where a finding led: the row to scroll to and flash once its section shows. `n` makes a
   * second click on the same finding act again. The MCP and Skills views are not given it
   * yet; they can read `focus.target` (a skill's file path) when they take a prop for it.
   */
  const [focus, setFocus] = useState<{ section: Section; target: string | null; n: number } | null>(null);
  const mainRef = useRef<HTMLElement>(null);
  const busy = flow.phase === "planning" || flow.phase === "applying" || editor?.phase === "loading";

  const plan = (note: string, ask: () => Promise<WritePreview>, label?: string) => {
    setFlow(label ? { phase: "planning", label } : { phase: "planning" });
    ask()
      .then((preview) => setFlow({ phase: "preview", preview, note }))
      .catch((err: unknown) => setFlow({ phase: "failed", message: messageOf(err) }));
  };
  const copyMcp = (request: McpCopyRequest) => plan(MCP_NOTE, () => planMcpCopy(request));
  const connectSelf = (to: Agent[]) => plan(MCP_NOTE, () => planMcpConnect(to));
  const disconnectSelf = (to: Agent[]) => plan(MCP_NOTE, () => planMcpDisconnect(to));
  const linkSkills = (request: SkillLinkRequest) => plan(SKILL_NOTE, () => planSkillLinks(request));
  const installSkill = (spec: string) =>
    plan(INSTALL_NOTE, () => planSkillInstall({ spec }), "Fetching the skill from GitHub…");
  const updateSkill = (name: string) =>
    plan(UPDATE_NOTE, () => planSkillUpdate({ spec: name }), "Fetching the new version from GitHub…");
  const updateAllSkills = (names: string[]) => {
    if (names.length === 0) return;
    if (names.length === 1 && names[0]) {
      updateSkill(names[0]);
      return;
    }
    plan(UPDATE_ALL_NOTE, () => planSkillUpdates({ names }), `Fetching ${names.length} skills from GitHub…`);
  };
  const fixDrift = (path: string) => plan(RULE_NOTE, () => planDriftFix({ path }));
  const editPermission = (edit: PermissionEdit) => plan(PERMISSION_NOTE, () => planPermissionEdit(edit));
  const restoreRule = (path: string, backup: string) => plan(RULE_NOTE, () => planRuleRestore({ path, backup }));
  const openEditor = (path: string, file: string) => {
    setEditor({ phase: "loading", file });
    readRuleFile({ path })
      .then((doc) => setEditor({ phase: "editing", doc, text: doc.text }))
      .catch((err: unknown) => {
        setEditor(null);
        setFlow({ phase: "failed", message: messageOf(err) });
      });
  };
  const previewEdit = () => {
    if (editor?.phase !== "editing") return;
    const { doc, text } = editor;
    plan(RULE_NOTE, () => planRuleEdit({ path: doc.path, text }));
  };
  const apply = (preview: WritePreview, note: string) => {
    setFlow({ phase: "applying", preview, note });
    applyWrite(preview.plan_id)
      .then((result) => {
        const worked = result.failed === 0 && result.done > 0;
        const { extra } = preview;
        if (worked && extra?.type === "rule_edit") setEditor(null);
        if (worked && extra?.type === "skill_update") {
          const { name } = extra;
          setUpdates((prev) => ({ ...prev, [name]: { name, state: "current", label: "Up to date", note: null } }));
        }
        if (extra?.type === "skill_updates") {
          const updated = result.rows.filter((r) => r.outcome === "done" || r.outcome === "skipped").map((r) => r.item);
          if (updated.length > 0) {
            setUpdates((prev) => {
              const next = { ...prev };
              for (const name of updated) {
                next[name] = { name, state: "current", label: "Up to date", note: null };
              }
              return next;
            });
          }
        }
        const next =
          extra?.type === "skill_install"
            ? {
                label: "Share with agents…",
                title: `Preview linking ${extra.name} into the agents that lack it`,
                run: () => linkSkills({ names: [extra.name], agents: skillAgents, unlink: false }),
              }
            : undefined;
        setFlow(next ? { phase: "done", title: preview.title, result, next } : { phase: "done", title: preview.title, result });
        setReload((n) => n + 1);
      })
      .catch((err: unknown) => setFlow({ phase: "failed", message: messageOf(err) }));
  };
  const close = () => setFlow({ phase: "idle" });
  /** Open the section a finding is about, at its row. */
  const goTo = (f: ConfigFinding) => {
    if (!f.section) return;
    setSection(f.section);
    setFocus((prev) => ({ section: f.section as Section, target: f.target, n: (prev?.n ?? 0) + 1 }));
  };
  /** Link requests follow the agent control: one agent when one is chosen. */
  const skillAgents: SkillLinkRequest["agents"] = agent === "all" ? [] : [agent];

  /** Start the given groups once each; results land on their rows and stay when the tab changes. */
  const check = (identities: string[]) => {
    const fresh = identities.filter((id) => !checking.has(id));
    if (fresh.length === 0) return;
    setHealthError(null);
    setChecking((prev) => new Set([...prev, ...fresh]));
    checkMcpServers({ identities: fresh })
      .then(({ rows }) =>
        setHealth((prev) => {
          const next = { ...prev };
          for (const r of rows) next[r.identity] = r;
          return next;
        }),
      )
      .catch((err: unknown) => setHealthError(messageOf(err)))
      .finally(() =>
        setChecking((prev) => {
          const next = new Set(prev);
          for (const id of fresh) next.delete(id);
          return next;
        }),
      );
  };

  /** Ask GitHub about every skill with a recorded source; one shallow fetch per repository. */
  const checkUpdates = () => {
    if (checkingUpdates) return;
    setCheckingUpdates(true);
    setUpdateError(null);
    checkSkillUpdates({ names: [] })
      .then((rows) => setUpdates(Object.fromEntries(rows.map((r) => [r.name, r]))))
      .catch((err: unknown) => setUpdateError(messageOf(err)))
      .finally(() => setCheckingUpdates(false));
  };

  const countUsage = () => {
    if (counting) return;
    setCounting(true);
    setUsageError(null);
    getConfigUsage()
      .then(setUsage)
      .catch((err: unknown) => setUsageError(messageOf(err)))
      .finally(() => setCounting(false));
  };

  useEffect(() => {
    if (!data) return;
    let cancelled = false;
    const request: AgentConfigRequest = agent === "all" ? {} : { agent };
    getAgentConfig(request)
      .then((c) => {
        if (cancelled) return;
        setConfig(c);
        setShownFor(agent);
        setConfigError(null);
        if (agent === "all") onWarnings?.(c.warnings);
      })
      .catch((err: unknown) => {
        if (!cancelled) setConfigError(String(err));
      });
    return () => {
      cancelled = true;
    };
  }, [data, agent, reload, onWarnings]);

  /* Scroll the finding's row into view and flash it, once its section has rendered. */
  const shown = config !== null && shownFor === agent;
  useEffect(() => {
    if (!focus?.target || focus.section !== section || !shown) return;
    const target = focus.target;
    const id = window.setTimeout(() => {
      const el = [...(mainRef.current?.querySelectorAll<HTMLElement>("[data-focus-key]") ?? [])].find((e) => e.dataset.focusKey === target);
      if (!el) return;
      el.scrollIntoView({ block: "center", behavior: "smooth" });
      el.setAttribute("data-flash", "");
      window.setTimeout(() => el.removeAttribute("data-flash"), 1600);
    }, 60);
    return () => window.clearTimeout(id);
  }, [focus, section, shown]);

  return (
    <div className="flex h-full flex-col">
      <ViewHeader
        title="Config"
        subtitle="What each agent loads: MCP servers, skills, rules, hooks, permissions. Read from their files; changed only after a preview."
      >
        <IconButton label="Scan again" onClick={refresh}>
          <span className={loading ? "shimmer" : ""}>
            <Icon.Refresh />
          </span>
        </IconButton>
      </ViewHeader>

      <div className="flex flex-wrap items-center gap-2 px-5 pb-2">
        <Segmented label="Section" value={section} options={SECTIONS} onChange={setSection} />
        <Segmented label="Agent" value={agent} options={AGENTS} onChange={setAgent} />
      </div>

      <WritePanel flow={flow} onApply={apply} onClose={close} />
      {editor && flow.phase === "idle" && (
        <RuleEditor
          editor={editor}
          busy={busy}
          onText={(text) => setEditor((e) => (e?.phase === "editing" ? { ...e, text } : e))}
          onPreview={previewEdit}
          onClose={() => setEditor(null)}
        />
      )}

      <main ref={mainRef} className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {(error ?? configError ?? healthError ?? usageError) && (
          <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error ?? configError ?? healthError ?? usageError}</p>
        )}
        {!data || !config ? (
          <SkeletonRows count={5} />
        ) : (
          <div className={`transition-opacity duration-150 ${shownFor === agent ? "" : "opacity-60"}`}>
            {section === "overview" && <Overview config={config} onGo={goTo} />}
            {section === "budget" && <Budget rows={config.budgets} />}
            {section === "mcp" && (
              <McpList
                rows={config.mcp}
                busy={busy}
                health={health}
                checking={checking}
                usage={usage}
                counting={counting}
                onCount={countUsage}
                onCheck={check}
                onCopy={copyMcp}
                reload={reload}
                onConnectSelf={connectSelf}
                onDisconnectSelf={disconnectSelf}
              />
            )}
            {section === "skills" && (
              <Skills
                config={config}
                agents={skillAgents}
                busy={busy}
                usage={usage}
                counting={counting}
                onCount={countUsage}
                spec={skillSpec}
                onSpec={setSkillSpec}
                onInstall={installSkill}
                onLink={linkSkills}
                updates={updates}
                checkingUpdates={checkingUpdates}
                updateError={updateError}
                onCheckUpdates={checkUpdates}
                onUpdate={updateSkill}
                onUpdateAll={updateAllSkills}
              />
            )}
            {section === "rules" && (
              <Rules
                rules={config.rules}
                drift={config.drift}
                busy={busy || editor !== null}
                reload={reload}
                onEdit={openEditor}
                onFixDrift={fixDrift}
                onRestore={restoreRule}
              />
            )}
            {section === "hooks" && <Hooks rows={config.hooks} />}
            {section === "permissions" && (
              <Permissions
                groups={config.permissions}
                focusKey={focus?.section === "permissions" ? focus.target : null}
                busy={busy}
                onPreview={editPermission}
              />
            )}
            <Footnotes
              durationMs={data.duration_ms}
              lead="Config files are read here, and changed only through an agent's own command, a link, a skill you install, or a rule file or permission you save after a diff; secret values are never copied out."
              notes={data.notes}
            />
          </div>
        )}
      </main>
    </div>
  );
}

/* --- overview ------------------------------------------------------------------------ */

/**
 * Findings in two boxes: "Worth fixing" (`warn`: the one accent, a solid dot) and "Worth
 * knowing" (`info`: neutral, a hollow ring). The box title is the legend, so the dot is
 * never the only carrier. A finding that names a section opens it, scrolled to the row.
 */
function Overview({ config, onGo }: { config: AgentConfigPayload; onGo: (f: ConfigFinding) => void }) {
  const fix = config.findings.filter((f) => f.severity === "warn");
  const know = config.findings.filter((f) => f.severity !== "warn");
  return (
    <div className="flex flex-col gap-3 pt-2">
      <p className="px-2.5 text-meta text-ink-3">{config.summary}</p>
      {config.findings.length === 0 ? (
        <Empty title="Nothing stands out" hint="No risky settings, drifted copies, or unreadable files were found." />
      ) : (
        <>
          <FindingBox warn title="Worth fixing" hint="Removes a safety net, or could not be read" items={fix} onGo={onGo} />
          <FindingBox warn={false} title="Worth knowing" hint="Differences and notes; nothing is broken" items={know} onGo={onGo} />
        </>
      )}
    </div>
  );
}

function SeverityDot({ warn }: { warn: boolean }) {
  return warn ? (
    <span className="h-2 w-2 shrink-0 rounded-full bg-accent" aria-hidden />
  ) : (
    <span className="h-2 w-2 shrink-0 rounded-full border border-ink-3" aria-hidden />
  );
}

function FindingBox({
  warn,
  title,
  hint,
  items,
  onGo,
}: {
  warn: boolean;
  title: string;
  hint: string;
  items: ConfigFinding[];
  onGo: (f: ConfigFinding) => void;
}) {
  if (items.length === 0) return null;
  return (
    <section className="rounded-panel border border-line" aria-label={title}>
      <header className="flex items-center gap-2 border-b border-line px-3 py-2">
        <SeverityDot warn={warn} />
        <h3 className="text-title font-semibold text-ink">{title}</h3>
        <span className="tnum text-meta text-ink-3">{items.length}</span>
        <span className="ml-auto truncate text-meta text-ink-3">{hint}</span>
      </header>
      <ul className="flex flex-col divide-y divide-line">
        {items.map((f) => (
          <FindingItem key={f.key} finding={f} onGo={onGo} />
        ))}
      </ul>
    </section>
  );
}

function FindingItem({ finding: f, onGo }: { finding: ConfigFinding; onGo: (f: ConfigFinding) => void }) {
  const [copied, setCopied] = useState(false);
  const copyLine = () => {
    if (!f.copy_line) return;
    void copyText(f.copy_line).then(() => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    });
  };
  const goLabel = SECTIONS.find((s) => s.value === f.section)?.label;
  const body = (
    <>
      <div className="text-title font-title text-ink [text-wrap:pretty]">{f.message}</div>
      <div className="truncate text-meta text-ink-3" title={f.path}>
        {[f.agent, f.file, f.project].filter(Boolean).join(" · ")}
      </div>
      {f.copy_line && (
        <div className="truncate font-mono text-meta text-ink-2" title={`Remove this from ${f.file}`}>
          {f.copy_line}
        </div>
      )}
    </>
  );
  return (
    <li className="group/row flex items-start gap-2.5 px-3 py-2 transition-colors duration-150 hover:bg-wash">
      <span className="mt-[5px]">
        <SeverityDot warn={f.severity === "warn"} />
      </span>
      {goLabel ? (
        <button
          type="button"
          onClick={() => onGo(f)}
          title={`Open ${goLabel}${f.target ? " at this item" : ""}`}
          className="min-w-0 flex-1 text-left outline-none focus-visible:underline"
        >
          {body}
        </button>
      ) : (
        <div className="min-w-0 flex-1">{body}</div>
      )}
      {f.copy_line && (
        <RowActions>
          <Button size="sm" title={`Copy the exact text to remove from ${f.file}; nothing is changed for you`} onClick={copyLine}>
            {copied ? "Copied" : "Copy line"}
          </Button>
        </RowActions>
      )}
      {goLabel && (
        <span className="flex shrink-0 items-center gap-1 self-center text-meta text-ink-3" aria-hidden>
          {goLabel}
          <span className="-rotate-90">
            <Chevron open={false} />
          </span>
        </span>
      )}
    </li>
  );
}

/* --- permissions ------------------------------------------------------------------ */

/** How many values of one rule list show before "Show all". */
const VALUES_SHOWN = 6;

/**
 * One collapsible box per agent: its mark and name, a one-line summary, a warning when a
 * finding concerns it, and inside one sub-section per file (global first, project and local
 * folded). Groups with a warning start open, and so does the one a finding led to.
 */
function Permissions({
  groups,
  focusKey,
  busy,
  onPreview,
}: {
  groups: ConfigPermissionGroup[];
  focusKey: string | null;
  busy: boolean;
  onPreview: (edit: PermissionEdit) => void;
}) {
  const [toggled, toggle] = useOpenSet();
  /** The file whose permissions are open in the editor, by section key. */
  const [editing, setEditing] = useState<string | null>(null);
  /* A group a finding led to opens, unless it already is (a risky one starts open). */
  useEffect(() => {
    const g = groups.find((x) => x.key === focusKey);
    if (g && !g.risky && !toggled.has(g.key)) toggle(g.key);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusKey]);
  if (groups.length === 0) return <Empty title="No permission settings" hint="No agent sets an approval or sandbox mode in the files read." />;
  return (
    <div className="flex flex-col gap-3 pt-2">
      {groups.map((g) => (
        <PermissionBox
          key={g.key}
          group={g}
          open={g.risky !== toggled.has(g.key)}
          onToggle={() => toggle(g.key)}
          editing={editing}
          onEdit={setEditing}
          busy={busy}
          onPreview={onPreview}
        />
      ))}
    </div>
  );
}

function PermissionBox({
  group: g,
  open,
  onToggle,
  editing,
  onEdit,
  busy,
  onPreview,
}: {
  group: ConfigPermissionGroup;
  open: boolean;
  onToggle: () => void;
  editing: string | null;
  onEdit: (key: string | null) => void;
  busy: boolean;
  onPreview: (edit: PermissionEdit) => void;
}) {
  const [flipped, flip] = useOpenSet();
  return (
    <section
      data-focus-key={g.key}
      className="rounded-panel border border-line transition-colors duration-300 data-[flash]:bg-accent/15"
      aria-label={g.agent}
    >
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        className="flex w-full min-w-0 items-center gap-2.5 px-3 py-2 text-left outline-none hover:bg-wash focus-visible:bg-wash"
      >
        <Chevron open={open} />
        <AgentTile agent={agentKey(g.agent_id)} label={g.agent} />
        <span className="shrink-0 text-title font-semibold text-ink">{g.agent}</span>
        <span className="min-w-0 truncate font-mono text-meta text-ink-2" title={g.summary}>
          {g.summary}
        </span>
        {g.risky && (
          <span className="ml-auto inline-flex shrink-0 items-center gap-1.5 text-meta text-accent-ink">
            <WarnMark />
            {g.warnings.length === 1 ? "1 warning" : `${g.warnings.length} warnings`}
          </span>
        )}
      </button>
      {g.risky && (
        <ul className="flex flex-col gap-0.5 px-3 pb-2 pl-[52px]">
          {g.warnings.map((w) => (
            <li key={w} className="text-meta text-ink-2 [text-wrap:pretty]">
              {w}
            </li>
          ))}
        </ul>
      )}
      {open && (
        <div className="flex flex-col divide-y divide-line border-t border-line">
          {g.sections.map((s) => (
            <PermissionPart
              key={s.key}
              agent={g.agent_id}
              section={s}
              open={(s.scope !== "local") !== flipped.has(s.key) || editing === s.key}
              onToggle={() => flip(s.key)}
              editing={editing === s.key}
              onEdit={(on) => onEdit(on ? s.key : null)}
              busy={busy}
              onPreview={onPreview}
            />
          ))}
          {g.trust.length > 0 && <TrustPart group={g} />}
        </div>
      )}
    </section>
  );
}

function PermissionPart({
  agent,
  section: s,
  open,
  onToggle,
  editing,
  onEdit,
  busy,
  onPreview,
}: {
  agent: Agent;
  section: ConfigPermissionSection;
  open: boolean;
  onToggle: () => void;
  editing: boolean;
  onEdit: (on: boolean) => void;
  busy: boolean;
  onPreview: (edit: PermissionEdit) => void;
}) {
  const [all, toggleAll] = useOpenSet();
  const canEdit = editableKind(agent, s.path) !== null;
  /* Remounts after a save, so the editor starts from what the file now says. */
  const shape = s.rows.map((r) => `${r.setting}=${r.values.join("\u0001")}`).join("\u0002");
  return (
    <div>
      <div className="flex min-w-0 items-center">
        <button
          type="button"
          onClick={onToggle}
          aria-expanded={open}
          className="flex w-full min-w-0 items-baseline gap-2 px-3 py-1.5 text-left outline-none hover:bg-wash focus-visible:bg-wash"
        >
          <Chevron open={open} />
          <span className="shrink-0 text-title font-title text-ink">{s.label}</span>
          <span className="min-w-0 truncate text-meta text-ink-3" title={s.path}>
            {s.file}
          </span>
          <span className="tnum ml-auto shrink-0 text-meta text-ink-3">{s.count}</span>
        </button>
        {canEdit && !editing && (
          <span className="mr-2 shrink-0">
            <Button size="sm" onClick={() => onEdit(true)} title={`Edit the permissions in ${s.file}`}>
              Edit
            </Button>
          </span>
        )}
      </div>
      {editing && <PermissionEditor key={shape} agent={agent} section={s} busy={busy} onPreview={onPreview} onClose={() => onEdit(false)} />}
      {open && !editing && (
        <ul className="flex flex-col gap-1.5 px-3 pb-2 pl-[34px]">
          {s.rows.map((p) => {
            const more = p.values.length - VALUES_SHOWN;
            const shown = more > 0 && !all.has(p.key) ? p.values.slice(0, VALUES_SHOWN) : p.values;
            return (
              <li key={p.key} className="flex min-w-0 flex-col gap-0.5">
                <div className="flex items-baseline gap-2">
                  <span className="font-mono text-meta font-semibold text-ink">{p.setting}</span>
                  {p.values.length > 1 && <span className="tnum text-meta text-ink-3">{p.values.length}</span>}
                </div>
                <ul className="flex flex-col">
                  {shown.map((v, i) => (
                    <li key={`${v}${i}`} className="truncate font-mono text-meta text-ink-2" title={v}>
                      {v}
                    </li>
                  ))}
                </ul>
                {more > 0 && (
                  <button type="button" onClick={() => toggleAll(p.key)} className="self-start text-meta text-ink-3 underline-offset-2 hover:text-ink hover:underline">
                    {all.has(p.key) ? "Show fewer" : `Show all ${p.values.length}`}
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

/** The per-project folder-trust records, folded into one line. */
function TrustPart({ group: g }: { group: ConfigPermissionGroup }) {
  const [open, toggle] = useOpenSet();
  const isOpen = open.has(g.key);
  return (
    <div>
      <button
        type="button"
        onClick={() => toggle(g.key)}
        aria-expanded={isOpen}
        className="flex w-full min-w-0 items-baseline gap-2 px-3 py-1.5 text-left outline-none hover:bg-wash focus-visible:bg-wash"
      >
        <Chevron open={isOpen} />
        <span className="shrink-0 text-title font-title text-ink">Folder trust</span>
        <span className="min-w-0 truncate text-meta text-ink-3">{g.trust_summary}</span>
      </button>
      {isOpen && (
        <ul className="flex flex-col px-3 pb-2 pl-[34px]">
          {g.trust.map((p) => (
            <li key={p.key} className="flex min-w-0 items-baseline gap-2 text-meta">
              <span className="min-w-0 truncate font-mono text-ink-2" title={p.path}>
                {p.project ?? p.file}
              </span>
              <span className="ml-auto shrink-0 text-ink-3">{p.values.join(", ")}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
