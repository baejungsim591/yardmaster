import { useEffect, useState } from "react";
import { Icon } from "../components/icons";
import { Button, IconButton, SectionLabel, Segmented, SkeletonRows } from "../components/ui";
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
  planRuleEdit,
  planRuleRestore,
  planSkillInstall,
  planSkillLinks,
  planSkillUpdate,
  checkSkillUpdates,
  readRuleFile,
} from "../lib/ipc";
import type {
  AgentConfigPayload,
  AgentConfigRequest,
  ConfigFinding,
  ConfigPermission,
  ConfigUsage,
  HealthRow,
  Agent,
  McpCopyRequest,
  SkillLinkRequest,
  SkillUpdateRow,
  WritePreview,
} from "../types";
import { Budget } from "./ConfigBudget";
import { Hooks } from "./ConfigHooks";
import { McpList } from "./ConfigMcp";
import { Empty, Row, RowActions, messageOf, where } from "./ConfigParts";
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
const RULE_NOTE = "Replaces the file only if it has not changed since this preview";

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
  const fixDrift = (path: string) => plan(RULE_NOTE, () => planDriftFix({ path }));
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

      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {(error ?? configError ?? healthError ?? usageError) && (
          <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error ?? configError ?? healthError ?? usageError}</p>
        )}
        {!data || !config ? (
          <SkeletonRows count={5} />
        ) : (
          <div className={`transition-opacity duration-150 ${shownFor === agent ? "" : "opacity-60"}`}>
            {section === "overview" && <Overview config={config} />}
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
            {section === "permissions" && <Permissions rows={config.permissions} />}
            <Footnotes
              durationMs={data.duration_ms}
              lead="Config files are read here, and changed only through an agent's own command, a link, a skill you install, or a rule file you save after a diff; secret values are never copied out."
              notes={data.notes}
            />
          </div>
        )}
      </main>
    </div>
  );
}

/* --- overview ------------------------------------------------------------------------ */

function Overview({ config }: { config: AgentConfigPayload }) {
  return (
    <>
      <p className="px-2.5 pt-2 text-meta text-ink-3">{config.summary}</p>
      <SectionLabel>Worth a look</SectionLabel>
      {config.findings.length === 0 ? (
        <Empty title="Nothing stands out" hint="No risky settings, drifted copies, or unreadable files were found." />
      ) : (
        <ul className="flex flex-col gap-px">
          {config.findings.map((f) => (
            <FindingItem key={f.key} finding={f} />
          ))}
        </ul>
      )}
    </>
  );
}

function FindingItem({ finding: f }: { finding: ConfigFinding }) {
  const warn = f.severity === "warn";
  const [copied, setCopied] = useState(false);
  const copyLine = () => {
    if (!f.copy_line) return;
    void copyText(f.copy_line).then(() => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    });
  };
  return (
    <li className="group/row flex items-start gap-2.5 rounded-row px-2.5 py-1.5 hover:bg-wash">
      <span
        className={`mt-[7px] h-2 w-2 shrink-0 rounded-full ${warn ? "bg-accent" : "bg-ink-3/50"}`}
        title={warn ? "Worth fixing" : "Worth knowing"}
        aria-label={warn ? "Warning" : "Info"}
      />
      <div className="min-w-0 flex-1">
        <div className="text-title font-title text-ink">{f.message}</div>
        <div className="truncate text-meta text-ink-3" title={f.path}>
          {f.file}
          {f.project ? ` · ${f.project}` : ""}
        </div>
        {f.copy_line && (
          <div className="truncate font-mono text-meta text-ink-2" title={`Remove this from ${f.file}`}>
            {f.copy_line}
          </div>
        )}
      </div>
      {f.copy_line && (
        <RowActions>
          <Button size="sm" title={`Copy the exact text to remove from ${f.file}; nothing is changed for you`} onClick={copyLine}>
            {copied ? "Copied" : "Copy line"}
          </Button>
        </RowActions>
      )}
    </li>
  );
}

/* --- permissions ------------------------------------------------------------------ */

function Permissions({ rows }: { rows: ConfigPermission[] }) {
  if (rows.length === 0) return <Empty title="No permission settings" hint="No agent sets an approval or sandbox mode in the files read." />;
  return (
    <ul className="flex flex-col gap-px pt-2">
      {rows.map((p) => {
        const values = p.values.join(", ");
        return (
          <Row key={p.key}>
            <div className="flex items-baseline gap-2">
              <span className="font-mono text-title text-ink">{p.setting}</span>
              <span className="text-meta text-ink-3">
                {p.agent} · {where(p.scope, p.project)}
              </span>
            </div>
            <div className="truncate font-mono text-meta text-ink-2" title={`${p.values.join("\n")}\n${p.file}`}>
              {values}
            </div>
          </Row>
        );
      })}
    </ul>
  );
}
