import { useEffect, useState, type ReactNode } from "react";
import { EmptyState } from "../components/EmptyState";
import { Icon } from "../components/icons";
import { Button, IconButton, SectionLabel, Segmented, SkeletonRows } from "../components/ui";
import { WritePanel, type WriteFlow } from "../components/WritePreview";
import type { SessionsState } from "../hooks/useSessions";
import { applyWrite, getAgentConfig, planMcpCopy, planSkillLinks } from "../lib/ipc";
import type {
  AgentConfigPayload,
  AgentConfigRequest,
  ConfigDrift,
  ConfigFinding,
  ConfigHook,
  ConfigMcp,
  ConfigMcpMember,
  ConfigPermission,
  ConfigRule,
  ConfigSkill,
  ConfigSkillProblem,
  McpCopyRequest,
  SkillLinkRequest,
  WritePreview,
} from "../types";
import { Footnotes } from "./ReclaimView";
import { ViewHeader } from "./ViewHeader";

type Section = "overview" | "mcp" | "skills" | "rules" | "hooks" | "permissions";
type AgentChoice = "all" | NonNullable<AgentConfigRequest["agent"]>;

const SECTIONS: { value: Section; label: string; title: string }[] = [
  { value: "overview", label: "Overview", title: "What deserves a look" },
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
  { value: "open-code", label: "OpenCode" },
];

const MCP_NOTE = "Yardmaster runs each agent's own command";
const SKILL_NOTE = "Skills are shared as links into ~/.agents/skills; nothing is copied";

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/**
 * What each agent loads from disk: MCP servers, skills, rule files, hooks, permissions.
 * Shown read-only; the only changes are copying an MCP server to other agents and
 * linking or unlinking skills, each a dry run first (`planMcpCopy`, `planSkillLinks`),
 * then exactly that plan (`applyWrite`). Every label and every check is made in Rust
 * (`config_view.rs`, `write_view.rs`, `yardmaster_agents::write`).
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
  const busy = flow.phase === "planning" || flow.phase === "applying";

  const plan = (note: string, ask: () => Promise<WritePreview>) => {
    setFlow({ phase: "planning" });
    ask()
      .then((preview) => setFlow({ phase: "preview", preview, note }))
      .catch((err: unknown) => setFlow({ phase: "failed", message: messageOf(err) }));
  };
  const copyMcp = (request: McpCopyRequest) => plan(MCP_NOTE, () => planMcpCopy(request));
  const linkSkills = (request: SkillLinkRequest) => plan(SKILL_NOTE, () => planSkillLinks(request));
  const apply = (preview: WritePreview, note: string) => {
    setFlow({ phase: "applying", preview, note });
    applyWrite(preview.plan_id)
      .then((result) => {
        setFlow({ phase: "done", title: preview.title, result });
        setReload((n) => n + 1);
      })
      .catch((err: unknown) => setFlow({ phase: "failed", message: messageOf(err) }));
  };
  const close = () => setFlow({ phase: "idle" });
  /** Link requests follow the agent control: one agent when one is chosen. */
  const skillAgents: SkillLinkRequest["agents"] = agent === "all" ? [] : [agent];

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

      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {(error ?? configError) && (
          <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error ?? configError}</p>
        )}
        {!data || !config ? (
          <SkeletonRows count={5} />
        ) : (
          <div className={`transition-opacity duration-150 ${shownFor === agent ? "" : "opacity-60"}`}>
            {section === "overview" && <Overview config={config} />}
            {section === "mcp" && <McpList rows={config.mcp} busy={busy} onCopy={copyMcp} />}
            {section === "skills" && <Skills config={config} agents={skillAgents} busy={busy} onLink={linkSkills} />}
            {section === "rules" && <Rules rules={config.rules} drift={config.drift} />}
            {section === "hooks" && <Hooks rows={config.hooks} />}
            {section === "permissions" && <Permissions rows={config.permissions} />}
            <Footnotes
              durationMs={data.duration_ms}
              lead="Config files are read here, and changed only through an agent's own command or a link; secret values are never copied out."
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
  return (
    <li className="flex items-start gap-2.5 rounded-row px-2.5 py-1.5 hover:bg-wash">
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
      </div>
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

function McpList({ rows, busy, onCopy }: { rows: ConfigMcp[]; busy: boolean; onCopy: (request: McpCopyRequest) => void }) {
  if (rows.length === 0) return <Empty title="No MCP servers" hint="None of the agents list an MCP server in the files read." />;
  return (
    <ul className="flex flex-col gap-px pt-2">
      {rows.map((m) => (
        <Row key={m.key}>
          <div className="flex items-baseline gap-2">
            <span className="text-title font-title text-ink">{m.name}</span>
            <span className="min-w-0 truncate font-mono text-meta text-ink-3" title={m.how}>
              {m.how}
            </span>
            {m.missing.length > 0 && (
              <RowActions>
                <Button
                  size="sm"
                  disabled={busy}
                  title={`Preview copying ${m.name} to ${m.missing.join(", ")}`}
                  onClick={() => onCopy({ name: m.name, from: copySource(m.agents)?.agent_id ?? null, to: [] })}
                >
                  Copy to other agents…
                </Button>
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
        </Row>
      ))}
    </ul>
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

function Skills({
  config,
  agents,
  busy,
  onLink,
}: {
  config: AgentConfigPayload;
  agents: SkillLinkRequest["agents"];
  busy: boolean;
  onLink: (request: SkillLinkRequest) => void;
}) {
  if (config.skills.length === 0) return <Empty title="No skills" hint="No agent has a skills folder with skills in it." />;
  const grid = { gridTemplateColumns: `minmax(0,1fr) repeat(${config.skill_hosts.length}, 76px)` };
  const linkable = (s: ConfigSkill) => s.canonical && s.cells.some((c) => c.state === "none");
  return (
    <div className="pt-2">
      <div className="grid items-end gap-3 px-2.5 pb-1" style={grid}>
        <span className="flex items-center gap-2">
          <span className="small-caps text-ui font-semibold text-ink-3">{config.skills.length} skills</span>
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

function Rules({ rules, drift }: { rules: ConfigRule[]; drift: ConfigDrift[] }) {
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
                <div className={`text-title font-title ${d.state === "different" ? "text-accent-ink" : "text-ink"}`}>{d.label}</div>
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
            </div>
            <div className="tnum truncate text-meta text-ink-3">
              {[`${r.lines} lines`, r.size, where(r.scope, r.project), r.modified, r.link_to ? `link to ${r.link_to}` : ""]
                .filter(Boolean)
                .join(" · ")}
            </div>
          </Row>
        ))}
      </ul>
    </>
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
