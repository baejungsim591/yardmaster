import { useEffect, useState, type ReactNode } from "react";
import { EmptyState } from "../components/EmptyState";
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
  planMcpCopy,
  planRuleEdit,
  planSkillInstall,
  planSkillLinks,
  readRuleFile,
} from "../lib/ipc";
import type {
  AgentConfigPayload,
  AgentConfigRequest,
  ConfigBudget,
  ConfigDrift,
  ConfigFinding,
  ConfigHook,
  ConfigMcp,
  ConfigMcpMember,
  ConfigPermission,
  ConfigRule,
  ConfigSkill,
  ConfigSkillProblem,
  ConfigUsage,
  ConfigUsageRow,
  HealthOutcome,
  HealthRow,
  McpCopyRequest,
  SkillLinkRequest,
  WritePreview,
} from "../types";
import { Footnotes } from "./ReclaimView";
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
const RULE_NOTE = "Replaces the file only if it has not changed since this preview";
const USAGE_NOTE = "Reads the last 30 days of transcripts on this Mac and keeps counts only; no text leaves them.";
const CHECK_NOTE = "Starts the server once with its configured command, asks for its tools, then stops it.";

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/**
 * What each agent loads from disk: MCP servers, skills, rule files, hooks, permissions.
 * Shown read-only; the only changes are copying an MCP server to other agents, linking
 * or unlinking skills, installing a skill from GitHub, and saving a rule file or fixing
 * drift between two, each a dry run first (`planMcpCopy`, `planSkillLinks`,
 * `planSkillInstall`, `planRuleEdit`, `planDriftFix`), then exactly that plan
 * (`applyWrite`). A health check starts one server on request (`checkMcpServers`).
 * Every label and every check is made in Rust (`config_view.rs`, `health_view.rs`,
 * `write_view.rs`, `yardmaster_agents`). The view stays mounted across tab switches, so
 * a running check, an open editor, and their results survive them.
 */
export function ConfigView({ sessions }: { sessions: SessionsState }) {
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
  const busy = flow.phase === "planning" || flow.phase === "applying" || editor?.phase === "loading";

  const plan = (note: string, ask: () => Promise<WritePreview>, label?: string) => {
    setFlow(label ? { phase: "planning", label } : { phase: "planning" });
    ask()
      .then((preview) => setFlow({ phase: "preview", preview, note }))
      .catch((err: unknown) => setFlow({ phase: "failed", message: messageOf(err) }));
  };
  const copyMcp = (request: McpCopyRequest) => plan(MCP_NOTE, () => planMcpCopy(request));
  const linkSkills = (request: SkillLinkRequest) => plan(SKILL_NOTE, () => planSkillLinks(request));
  const installSkill = (spec: string) =>
    plan(INSTALL_NOTE, () => planSkillInstall({ spec }), "Fetching the skill from GitHub…");
  const fixDrift = (path: string) => plan(RULE_NOTE, () => planDriftFix({ path }));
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
      })
      .catch((err: unknown) => {
        if (!cancelled) setConfigError(String(err));
      });
    return () => {
      cancelled = true;
    };
  }, [data, agent, reload]);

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
              />
            )}
            {section === "rules" && (
              <Rules
                rules={config.rules}
                drift={config.drift}
                busy={busy || editor !== null}
                onEdit={openEditor}
                onFixDrift={fixDrift}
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

function Empty({ title, hint }: { title: string; hint: string }) {
  return (
    <div className="h-48">
      <EmptyState title={title} hint={hint} />
    </div>
  );
}

function Row({ children }: { children: ReactNode }) {
  return <li className="group/row flex flex-col gap-0.5 rounded-row px-2.5 py-1.5 hover:bg-wash">{children}</li>;
}

/** `user`, or `local · ~/code/app`. */
function where(scope: string, project: string | null): string {
  return project ? `${scope} · ${project}` : scope;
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

/* --- MCP ----------------------------------------------------------------------------- */

/**
 * Row actions show on hover or keyboard focus and take no height from the row. They
 * take no width either until then, so the name keeps the room; the buttons stay in the
 * tab order, and focusing one opens them. `self-center` keeps the clipped box out of
 * baseline alignment, which would otherwise align its bottom edge and push the line down.
 */
function RowActions({ children }: { children: ReactNode }) {
  return (
    <span className="-my-1 ml-auto flex max-w-0 shrink-0 items-center self-center gap-0.5 overflow-hidden opacity-0 transition-opacity duration-150 group-hover/row:max-w-none group-hover/row:overflow-visible group-hover/row:opacity-100 group-focus-within/row:max-w-none group-focus-within/row:overflow-visible group-focus-within/row:opacity-100">
      {children}
    </span>
  );
}

/** The entry to copy from: a user-level one without secrets when there is one. */
function copySource(members: ConfigMcpMember[]): ConfigMcpMember | undefined {
  return (
    members.find((a) => a.scope === "user" && a.enabled && !a.secret) ??
    members.find((a) => a.enabled && !a.secret) ??
    members[0]
  );
}

const HEALTH_TONE: Record<HealthOutcome, string> = {
  ok: "text-live",
  needs_sign_in: "text-accent-ink",
  failed: "text-danger",
  timed_out: "text-danger",
  not_checked: "text-ink-3",
};

/** The groups with an entry that is switched on: the only ones a check starts. */
const checkable = (m: ConfigMcp) => m.agents.some((a) => a.enabled);

/** `Claude Code used 14 times · Codex not used in 30 days`, for the agents of one server. */
function mcpUse(usage: ConfigUsage, m: ConfigMcp): string | null {
  const parts = m.agents.flatMap((a) => {
    const hit = usage.mcp.find((u) => u.name === m.name && a.agent.startsWith(u.agent));
    return hit ? [`${hit.agent} ${hit.label}`] : [];
  });
  return parts.length > 0 ? parts.join(" · ") : null;
}

/** The button and the line that say how the counts were made. */
function UsageBar({
  usage,
  counting,
  onCount,
}: {
  usage: ConfigUsage | null;
  counting: boolean;
  onCount: () => void;
}) {
  return (
    <>
      <Button size="sm" disabled={counting} title={USAGE_NOTE} onClick={onCount}>
        {counting ? "Counting…" : usage ? "Count again" : "Count usage"}
      </Button>
      <span className="text-fine text-ink-3">
        {counting
          ? "Reading transcripts… this can take a while on a long history"
          : usage
            ? `Last ${usage.days} days · ${usage.note}`
            : USAGE_NOTE}
      </span>
    </>
  );
}

function McpList({
  rows,
  busy,
  health,
  checking,
  usage,
  counting,
  onCount,
  onCheck,
  onCopy,
}: {
  rows: ConfigMcp[];
  busy: boolean;
  health: Readonly<Record<string, HealthRow>>;
  checking: ReadonlySet<string>;
  usage: ConfigUsage | null;
  counting: boolean;
  onCount: () => void;
  onCheck: (identities: string[]) => void;
  onCopy: (request: McpCopyRequest) => void;
}) {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  if (rows.length === 0) return <Empty title="No MCP servers" hint="None of the agents list an MCP server in the files read." />;
  const toggle = (identity: string) =>
    setOpen((prev) => {
      const next = new Set(prev);
      if (!next.delete(identity)) next.add(identity);
      return next;
    });
  const pending = rows.filter((m) => checkable(m) && !checking.has(m.identity)).map((m) => m.identity);
  const running = rows.some((m) => checking.has(m.identity));
  return (
    <div className="pt-2">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 px-2.5 pb-1">
        <span className="text-ui font-semibold text-ink-2">{rows.length} servers</span>
        <Button
          size="sm"
          disabled={pending.length === 0}
          title="Check every server that is switched on, a few at a time"
          onClick={() => onCheck(pending)}
        >
          {running && pending.length === 0 ? "Checking…" : "Check all"}
        </Button>
        <span className="text-fine text-ink-3">{CHECK_NOTE}</span>
      </div>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 px-2.5 pb-1">
        <UsageBar usage={usage} counting={counting} onCount={onCount} />
      </div>
      <ul className="flex flex-col gap-px">
        {rows.map((m) => {
          const result = health[m.identity];
          const isChecking = checking.has(m.identity);
          const expanded = open.has(m.identity);
          return (
            <Row key={m.key}>
              <div className="flex items-baseline gap-2">
                <span className="text-title font-title text-ink">{m.name}</span>
                <span className="min-w-0 truncate font-mono text-meta text-ink-3" title={m.how}>
                  {m.how}
                </span>
                {(checkable(m) || m.missing.length > 0) && (
                  <RowActions>
                    {checkable(m) && (
                      <Button size="sm" disabled={isChecking} title={`Check ${m.name}. ${CHECK_NOTE}`} onClick={() => onCheck([m.identity])}>
                        Check
                      </Button>
                    )}
                    {m.missing.length > 0 && (
                      <Button
                        size="sm"
                        disabled={busy}
                        title={`Preview copying ${m.name} to ${m.missing.join(", ")}`}
                        onClick={() => onCopy({ name: m.name, from: copySource(m.agents)?.agent_id ?? null, to: [] })}
                      >
                        Copy to other agents…
                      </Button>
                    )}
                  </RowActions>
                )}
              </div>
              <div className="flex flex-wrap items-baseline gap-x-2 text-meta text-ink-2">
                {m.agents.map((a, i) => (
                  <span key={`${a.agent}${a.file}`} title={`${a.scope} · ${a.file}`}>
                    {i > 0 && <span className="text-ink-3">· </span>}
                    {a.agent}
                    {!a.enabled && <span className="text-ink-3"> (off)</span>}
                    {a.secret && <span className="text-ink-3"> · secret in file</span>}
                  </span>
                ))}
                {m.missing.length > 0 && <span className="text-ink-3">not in {m.missing.join(", ")}</span>}
              </div>
              {usage && mcpUse(usage, m) && <div className="truncate text-meta text-ink-3">{mcpUse(usage, m)}</div>}
              {isChecking ? (
                <div className="shimmer text-meta text-ink-2" role="status">
                  Checking… this can take up to 10 s
                </div>
              ) : (
                result && (
                  <>
                    <button
                      type="button"
                      aria-expanded={expanded}
                      title={expanded ? "Hide the details" : "Show the tools and details"}
                      onClick={() => toggle(m.identity)}
                      className="flex min-w-0 items-baseline gap-1.5 self-start text-left text-meta"
                    >
                      <span className={`h-1.5 w-1.5 shrink-0 self-center rounded-full bg-current ${HEALTH_TONE[result.outcome]}`} aria-hidden />
                      <span className={`min-w-0 truncate ${HEALTH_TONE[result.outcome]}`} title={result.summary}>
                        {result.summary}
                      </span>
                      <span className="shrink-0 text-ink-3">{expanded ? "Hide" : "Details"}</span>
                    </button>
                    {expanded && <HealthDetails row={result} />}
                  </>
                )
              )}
            </Row>
          );
        })}
      </ul>
    </div>
  );
}

/** What a check found beyond its summary line: the entry it used, the tools, the server's own words. */
function HealthDetails({ row }: { row: HealthRow }) {
  return (
    <div className="rise flex flex-col gap-0.5 pt-0.5 pb-1 pl-3 text-meta text-ink-3">
      <div>
        Checked the {row.agent} entry in <span className="font-mono text-ink-2">{row.file}</span>
        {row.transport ? ` · ${row.transport}` : ""}
        {row.protocol ? ` · protocol ${row.protocol}` : ""}
        {` · ${row.elapsed}`}
      </div>
      {row.detail && <div className="text-ink-2 [text-wrap:pretty]">{row.detail}</div>}
      {row.tools.length > 0 ? (
        <ul className="scroll flex max-h-24 flex-wrap gap-x-2.5 gap-y-0.5 overflow-y-auto font-mono text-fine text-ink-2" aria-label="Tools">
          {row.tools.map((t) => (
            <li key={t}>{t}</li>
          ))}
          {row.more_tools && <li className="font-sans text-ink-3">and more</li>}
        </ul>
      ) : (
        row.outcome === "ok" && <div>It answered but lists no tools.</div>
      )}
    </div>
  );
}

/* --- skills -------------------------------------------------------------------------- */

const STATE_STYLE: Record<ConfigSkill["cells"][number]["state"], string> = {
  link: "text-ink-3",
  copy: "text-ink-2",
  stale: "text-accent-ink font-medium",
  own: "text-ink-2",
  none: "text-ink-3",
};

const STATE_TITLE: Record<ConfigSkill["cells"][number]["state"], string> = {
  link: "A link to the shared skill",
  copy: "A separate copy that matches the shared skill",
  stale: "A copy that no longer matches the shared skill",
  own: "Exists only in this agent",
  none: "Not installed for this agent",
};

/** "Add a skill": a GitHub source and a Preview; Rust fetches it, nothing from it runs. */
function AddSkill({
  spec,
  busy,
  onSpec,
  onInstall,
}: {
  spec: string;
  busy: boolean;
  onSpec: (spec: string) => void;
  onInstall: (spec: string) => void;
}) {
  const ready = spec.trim() !== "" && !busy;
  return (
    <>
      <SectionLabel>Add a skill</SectionLabel>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 px-2.5 pb-1">
        <input
          type="text"
          aria-label="Skill source on GitHub"
          placeholder="owner/repo or owner/repo/skill"
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          value={spec}
          onChange={(e) => onSpec(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && ready) onInstall(spec.trim());
          }}
          className="h-7 w-72 max-w-full rounded-control bg-field px-2 font-mono text-ui text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
        />
        <Button variant="tint" disabled={!ready} title="Fetch it from GitHub and show every file before anything is written" onClick={() => onInstall(spec.trim())}>
          Preview
        </Button>
        <span className="text-fine text-ink-3">Fetched with git from github.com, shown in full first. Nothing from the skill runs.</span>
      </div>
    </>
  );
}

function Skills({
  config,
  agents,
  busy,
  usage,
  counting,
  onCount,
  spec,
  onSpec,
  onInstall,
  onLink,
}: {
  config: AgentConfigPayload;
  agents: SkillLinkRequest["agents"];
  busy: boolean;
  usage: ConfigUsage | null;
  counting: boolean;
  onCount: () => void;
  spec: string;
  onSpec: (spec: string) => void;
  onInstall: (spec: string) => void;
  onLink: (request: SkillLinkRequest) => void;
}) {
  const add = <AddSkill spec={spec} busy={busy} onSpec={onSpec} onInstall={onInstall} />;
  if (config.skills.length === 0)
    return (
      <>
        {add}
        <Empty title="No skills" hint="No agent has a skills folder with skills in it." />
      </>
    );
  const grid = { gridTemplateColumns: `minmax(0,1fr) repeat(${config.skill_hosts.length}, 76px)` };
  const used = (name: string): ConfigUsageRow | undefined => usage?.skills.find((u) => u.name === name);
  const linkable = (s: ConfigSkill) => s.canonical && s.cells.some((c) => c.state === "none");
  return (
    <div>
      {add}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 px-2.5 pt-2">
        <UsageBar usage={usage} counting={counting} onCount={onCount} />
      </div>
      <div className="grid items-end gap-3 px-2.5 pt-2 pb-1" style={grid}>
        <span className="flex items-center gap-2">
          <span className="text-ui font-semibold text-ink-2">{config.skills.length} skills</span>
          {config.skills.some(linkable) && (
            <Button
              size="sm"
              disabled={busy}
              title="Preview linking every shared skill into the agents that lack it"
              onClick={() => onLink({ names: [], agents, unlink: false })}
            >
              Link all skills…
            </Button>
          )}
        </span>
        {config.skill_hosts.map((h) => (
          <span key={h} className="truncate text-right text-fine text-ink-3" title={h}>
            {h}
          </span>
        ))}
      </div>
      <ul className="flex flex-col gap-px">
        {config.skills.map((s) => (
          <li key={s.key} className="group/row grid items-center gap-3 rounded-row px-2.5 py-1.5 hover:bg-wash" style={grid}>
            <div className="min-w-0">
              <div className="flex items-baseline gap-2">
                <span className="min-w-0 truncate text-title font-title text-ink" title={s.name}>
                  {s.name}
                </span>
                {(linkable(s) || s.cells.some((c) => c.state === "link")) && (
                  <RowActions>
                    {linkable(s) && (
                      <Button
                        size="sm"
                        disabled={busy}
                        title={`Preview linking ${s.name} into the agents that lack it`}
                        onClick={() => onLink({ names: [s.name], agents, unlink: false })}
                      >
                        Link to agents…
                      </Button>
                    )}
                    {s.cells.some((c) => c.state === "link") && (
                      <Button
                        size="sm"
                        disabled={busy}
                        title={`Preview removing the links to ${s.name}; the shared skill stays`}
                        onClick={() => onLink({ names: [s.name], agents, unlink: true })}
                      >
                        Remove links…
                      </Button>
                    )}
                  </RowActions>
                )}
              </div>
              {s.description && (
                <div className="truncate text-meta text-ink-3" title={s.description}>
                  {s.description}
                </div>
              )}
              {used(s.name) && <div className="truncate text-meta text-ink-3">{used(s.name)?.label}</div>}
              {s.projects.length > 0 && (
                <div className="truncate text-meta text-ink-3" title={s.projects.join("\n")}>
                  {s.projects.join(" · ")}
                </div>
              )}
              <SkillProblems problems={s.problems} />
            </div>
            {s.cells.map((c) => (
              <span key={c.agent} className={`text-right text-meta ${STATE_STYLE[c.state]}`} title={STATE_TITLE[c.state]}>
                {c.state === "none" ? "—" : c.state}
              </span>
            ))}
          </li>
        ))}
      </ul>
    </div>
  );
}

/** The first thing wrong with a SKILL.md and how many other kinds there are; every file in the tooltip. */
function SkillProblems({ problems }: { problems: ConfigSkillProblem[] }) {
  if (problems.length === 0) return null;
  const details = [...new Set(problems.map((p) => p.detail))];
  const breaksSpec = problems.some((p) => p.code !== "long_body");
  const more = details.length > 1 ? ` · and ${details.length - 1} more` : "";
  return (
    <div
      className={`truncate text-meta ${breaksSpec ? "text-accent-ink" : "text-ink-3"}`}
      title={problems.map((p) => `${p.detail} (${p.file})`).join("\n")}
    >
      {details[0]}
      {more}
    </div>
  );
}

/* --- rules --------------------------------------------------------------------------- */

function Rules({
  rules,
  drift,
  busy,
  onEdit,
  onFixDrift,
}: {
  rules: ConfigRule[];
  drift: ConfigDrift[];
  busy: boolean;
  onEdit: (path: string, file: string) => void;
  onFixDrift: (path: string) => void;
}) {
  if (rules.length === 0 && drift.length === 0)
    return <Empty title="No rule files" hint="No CLAUDE.md, AGENTS.md, GEMINI.md, or Cursor rules were found." />;
  return (
    <>
      {drift.length > 0 && (
        <>
          <SectionLabel>Drift</SectionLabel>
          <ul className="flex flex-col gap-px">
            {drift.map((d) => (
              <Row key={d.key}>
                <div className="flex items-baseline gap-2">
                  <span className={`min-w-0 truncate text-title font-title ${d.state === "different" ? "text-accent-ink" : "text-ink"}`}>{d.label}</span>
                  {d.fixable && (
                    <RowActions>
                      <Button
                        size="sm"
                        disabled={busy}
                        title={
                          d.state === "different"
                            ? `Preview making ${d.left} import ${d.right}, so one file is loaded by both`
                            : `Preview making ${d.left} import ${d.right}, so they cannot drift apart`
                        }
                        onClick={() => onFixDrift(d.path)}
                      >
                        Fix drift…
                      </Button>
                    </RowActions>
                  )}
                </div>
                <div className="truncate text-meta text-ink-3">{d.project ?? "user level"}</div>
              </Row>
            ))}
          </ul>
        </>
      )}
      <SectionLabel>Rule files</SectionLabel>
      <ul className="flex flex-col gap-px">
        {rules.map((r) => (
          <Row key={r.key}>
            <div className="flex items-baseline gap-2">
              <span className="min-w-0 truncate font-mono text-title text-ink" title={r.path}>
                {r.file}
              </span>
              <span className="shrink-0 text-meta text-ink-3">{r.readers.join(", ")}</span>
              {r.editable && (
                <RowActions>
                  <Button size="sm" disabled={busy} title={`Edit ${r.file}; you review a diff before anything is saved`} onClick={() => onEdit(r.path, r.file)}>
                    Edit…
                  </Button>
                </RowActions>
              )}
            </div>
            <div className="tnum truncate text-meta text-ink-3">
              {[`${r.lines} lines`, r.size, r.tokens_label, where(r.scope, r.project), r.modified, r.link_to ? `link to ${r.link_to}` : ""]
                .filter(Boolean)
                .join(" · ")}
            </div>
            <div className="truncate text-meta text-ink-3" title={`${r.adds}. An estimate: characters divided by four, not a tokenizer's count.`}>
              {r.adds} (estimate)
            </div>
          </Row>
        ))}
      </ul>
    </>
  );
}

/* --- budget -------------------------------------------------------------------------- */

const BUDGET_NOTE =
  "An estimate: characters divided by four. Counts the rule files an agent loads, plus each skill's name and description. MCP tool schemas are not on disk, so servers are counted, not sized.";

function Budget({ rows }: { rows: ConfigBudget[] }) {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  if (rows.length === 0) return <Empty title="Nothing loaded" hint="No project has rule files, skills, or MCP servers that agents start with." />;
  const toggle = (key: string) =>
    setOpen((prev) => {
      const next = new Set(prev);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  return (
    <div className="pt-2">
      <p className="px-2.5 pb-1 text-fine text-ink-3">{BUDGET_NOTE}</p>
      <ul className="flex flex-col gap-px">
        {rows.map((b) => (
          <Row key={b.key}>
            <span className="min-w-0 truncate text-title font-title text-ink" title={b.project}>
              {b.project}
            </span>
            {b.groups.map((g) => {
              const id = `${b.key}:${g.agents.join("+")}`;
              const expanded = open.has(id);
              return (
                <div key={id} className="flex flex-col gap-0.5">
                  <button
                    type="button"
                    aria-expanded={expanded}
                    title={expanded ? "Hide the files" : "Show what adds up to this"}
                    onClick={() => toggle(id)}
                    className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-left text-meta"
                  >
                    <span className="text-ink-2">{g.agents.join(", ")}</span>
                    <span className="tnum text-ink">{g.label}</span>
                    {g.parts && <span className="tnum text-ink-3">{g.parts}</span>}
                    <span className="shrink-0 text-ink-3">{expanded ? "Hide" : "Details"}</span>
                  </button>
                  {expanded && (
                    <ul className="flex flex-col gap-0.5 pl-3 text-meta text-ink-3">
                      {g.rules.map((r) => (
                        <li key={r.path} className="flex min-w-0 items-baseline gap-2" title={r.path}>
                          <span className="min-w-0 truncate font-mono text-ink-2">{r.file}</span>
                          <span className="tnum shrink-0">{r.tokens}</span>
                          <span className="shrink-0">{r.source}</span>
                        </li>
                      ))}
                      <li>
                        {g.skills} {g.skills === 1 ? "skill" : "skills"} in the index · {g.mcp_servers}{" "}
                        {g.mcp_servers === 1 ? "MCP server" : "MCP servers"}, not counted
                      </li>
                    </ul>
                  )}
                </div>
              );
            })}
          </Row>
        ))}
      </ul>
    </div>
  );
}

/* --- hooks and permissions ------------------------------------------------------------ */

function Hooks({ rows }: { rows: ConfigHook[] }) {
  if (rows.length === 0) return <Empty title="No hooks" hint="No agent runs a command on an event in the files read." />;
  return (
    <ul className="flex flex-col gap-px pt-2">
      {rows.map((h) => (
        <Row key={h.key}>
          <div className="flex items-baseline gap-2">
            <span className="text-title font-title text-ink">{h.event}</span>
            {h.matcher && <span className="font-mono text-meta text-ink-2">{h.matcher}</span>}
            <span className="text-meta text-ink-3">
              {h.agent} · {where(h.scope, h.project)}
              {h.timeout ? ` · ${h.timeout}` : ""}
            </span>
          </div>
          {h.command && (
            <div className="truncate font-mono text-meta text-ink-3" title={`${h.command}\n${h.file}`}>
              {h.command}
            </div>
          )}
        </Row>
      ))}
    </ul>
  );
}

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
