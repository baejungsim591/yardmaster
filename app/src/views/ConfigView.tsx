import { useEffect, useState, type ReactNode } from "react";
import { EmptyState } from "../components/EmptyState";
import { Icon } from "../components/icons";
import { IconButton, SectionLabel, Segmented, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { getAgentConfig } from "../lib/ipc";
import type {
  AgentConfigPayload,
  AgentConfigRequest,
  ConfigDrift,
  ConfigFinding,
  ConfigHook,
  ConfigMcp,
  ConfigPermission,
  ConfigRule,
  ConfigSkill,
} from "../types";
import { Footnotes } from "./ReclaimView";
import { ViewHeader } from "./ViewHeader";

type Section = "overview" | "mcp" | "skills" | "rules" | "hooks" | "permissions";
type AgentChoice = "all" | NonNullable<AgentConfigRequest["agent"]>;

const SECTIONS: { value: Section; label: string; title: string }[] = [
  { value: "overview", label: "Overview", title: "What deserves a look" },
  { value: "mcp", label: "MCP", title: "MCP servers, grouped across agents" },
  { value: "skills", label: "Skills", title: "Skills each agent sees, and whether copies drifted" },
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
];

/**
 * What each agent loads from disk: MCP servers, skills, rule files, hooks, permissions.
 * Read-only; every label is made in Rust (`config_view.rs`).
 */
export function ConfigView({ sessions }: { sessions: SessionsState }) {
  const { data, loading, error, refresh } = sessions;
  const [section, setSection] = useState<Section>("overview");
  const [agent, setAgent] = useState<AgentChoice>("all");
  const [config, setConfig] = useState<AgentConfigPayload | null>(null);
  /** The agent choice `config` answers; while it differs from the control, a new one is loading. */
  const [shownFor, setShownFor] = useState<AgentChoice>("all");
  const [configError, setConfigError] = useState<string | null>(null);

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
  }, [data, agent]);

  return (
    <div className="flex h-full flex-col">
      <ViewHeader
        title="Config"
        subtitle="What each agent loads: MCP servers, skills, rules, hooks, permissions. Read from their files, never changed."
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

      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {(error ?? configError) && (
          <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error ?? configError}</p>
        )}
        {!data || !config ? (
          <SkeletonRows count={5} />
        ) : (
          <div className={`transition-opacity duration-150 ${shownFor === agent ? "" : "opacity-60"}`}>
            {section === "overview" && <Overview config={config} />}
            {section === "mcp" && <McpList rows={config.mcp} />}
            {section === "skills" && <Skills config={config} />}
            {section === "rules" && <Rules rules={config.rules} drift={config.drift} />}
            {section === "hooks" && <Hooks rows={config.hooks} />}
            {section === "permissions" && <Permissions rows={config.permissions} />}
            <Footnotes
              durationMs={data.duration_ms}
              lead="Config files are only read here; secret values are never copied out."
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
  return <li className="flex flex-col gap-0.5 rounded-row px-2.5 py-1.5 hover:bg-wash">{children}</li>;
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

function McpList({ rows }: { rows: ConfigMcp[] }) {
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

function Skills({ config }: { config: AgentConfigPayload }) {
  if (config.skills.length === 0) return <Empty title="No skills" hint="No agent has a skills folder with skills in it." />;
  const grid = { gridTemplateColumns: `minmax(0,1fr) repeat(${config.skill_hosts.length}, 76px)` };
  return (
    <div className="pt-2">
      <div className="grid items-end gap-3 px-2.5 pb-1" style={grid}>
        <span className="small-caps text-ui font-semibold text-ink-3">{config.skills.length} skills</span>
        {config.skill_hosts.map((h) => (
          <span key={h} className="truncate text-right text-fine text-ink-3" title={h}>
            {h}
          </span>
        ))}
      </div>
      <ul className="flex flex-col gap-px">
        {config.skills.map((s) => (
          <li key={s.key} className="grid items-center gap-3 rounded-row px-2.5 py-1.5 hover:bg-wash" style={grid}>
            <div className="min-w-0">
              <div className="truncate text-title font-title text-ink" title={s.name}>
                {s.name}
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
