import { useEffect, useState } from "react";
import { Button, Switch, VendorDot } from "../components/ui";
import { copyText, getMcpOverview, setMcpToolEnabled, testMcpServer } from "../lib/ipc";
import type { Agent, HealthOutcome, McpAgentRow, McpOverview, McpTestResult } from "../types";
import { agentKey, messageOf } from "./ConfigParts";

export const SELF_NOTE = "Yardmaster runs each agent's own command";

/** The dot of an agent's state; its words sit beside it in ink. */
const STATE_DOT: Record<McpAgentRow["state"], string> = {
  connected: "bg-live",
  broken: "bg-danger",
  taken: "bg-accent",
  missing: "bg-ink-3/40",
};

const TEST_DOT: Record<HealthOutcome, string> = {
  ok: "bg-live",
  needs_sign_in: "bg-accent",
  failed: "bg-danger",
  timed_out: "bg-danger",
  not_checked: "bg-ink-3/50",
};

/**
 * Yardmaster's own MCP server in the agents: the command they will run, who has it,
 * connect and disconnect (each a preview first), a test start, and a switch per tool.
 * Every label is Rust's; the changes to agents go through the shared preview panel.
 */
export function YardmasterMcp({
  busy,
  reload,
  onConnect,
  onDisconnect,
}: {
  busy: boolean;
  /** Bumped after a change to the agents' files, so the states are read again. */
  reload: number;
  onConnect: (to: Agent[]) => void;
  onDisconnect: (to: Agent[]) => void;
}) {
  const [overview, setOverview] = useState<McpOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [test, setTest] = useState<McpTestResult | null>(null);
  const [copied, setCopied] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    getMcpOverview()
      .then((o) => {
        if (!cancelled) {
          setOverview(o);
          setError(null);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(messageOf(err));
      });
    return () => {
      cancelled = true;
    };
  }, [reload]);

  const runTest = () => {
    if (testing) return;
    setTesting(true);
    setError(null);
    testMcpServer()
      .then(setTest)
      .catch((err: unknown) => setError(messageOf(err)))
      .finally(() => setTesting(false));
  };

  const toggle = (tool: string, enabled: boolean) => {
    setMcpToolEnabled(tool, enabled)
      .then((tools) => setOverview((o) => (o ? { ...o, tools } : o)))
      .catch((err: unknown) => setError(messageOf(err)));
  };

  const copy = (key: string, text: string) => {
    copyText(text)
      .then(() => {
        setCopied(key);
        setTimeout(() => setCopied((c) => (c === key ? null : c)), 1500);
      })
      .catch((err: unknown) => setError(messageOf(err)));
  };

  if (!overview) {
    return (
      <section className="px-2.5 pb-2">
        <h3 className="text-ui font-semibold text-ink-2">Yardmaster MCP</h3>
        {error ? <p className="text-meta text-danger">{error}</p> : <p className="shimmer text-meta text-ink-3">Reading the agents…</p>}
      </section>
    );
  }

  const blocked = overview.problem !== null;
  const connectable = overview.agents.filter((a) => a.can_add && a.state !== "connected" && a.state !== "taken");
  const off = overview.tools.filter((t) => !t.enabled).length;

  return (
    <section className="flex flex-col gap-1 px-2.5 pb-3" aria-label="Yardmaster MCP">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h3 className="text-ui font-semibold text-ink-2">Yardmaster MCP</h3>
        <span className="text-fine text-ink-3">Lets your agents check ports, stop their own servers safely, and check secrets, rules, skills, and limits through Yardmaster.</span>
      </div>

      <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5 text-meta">
        <span className="text-ink-3">Agents will run</span>
        <span className="min-w-0 truncate font-mono text-ink-2" title={overview.command}>
          {overview.command}
        </span>
      </div>
      {overview.problem && <p className="rounded-control bg-accent/10 px-2.5 py-1.5 text-meta text-accent-ink [text-wrap:pretty]">{overview.problem}</p>}

      <ul className="flex flex-col gap-px pt-1">
        {overview.agents.map((a) => (
          <li key={agentKey(a.agent_id)} className="flex min-w-0 flex-col gap-0.5 rounded-row px-0 py-1 hover:bg-wash">
            <div className="flex min-w-0 items-center gap-2">
              <VendorDot agent={agentKey(a.agent_id)} />
              <span className="shrink-0 text-title font-title text-ink">{a.agent}</span>
              <span className="inline-flex min-w-0 items-center gap-1.5 text-meta text-ink-2">
                <span className={`h-2 w-2 shrink-0 rounded-full ${STATE_DOT[a.state]}`} aria-hidden />
                <span className="truncate" title={a.label}>
                  {a.label}
                </span>
              </span>
              <span className="ml-auto flex shrink-0 items-center gap-0.5">
                {a.can_remove && a.state === "connected" && (
                  <Button size="sm" disabled={busy} title={`Preview removing Yardmaster from ${a.agent}. ${SELF_NOTE}.`} onClick={() => onDisconnect([a.agent_id])}>
                    Disconnect
                  </Button>
                )}
                {a.can_remove && a.state === "broken" && (
                  <Button size="sm" disabled={busy} title="Remove the entry that points at a program that is gone; then connect again" onClick={() => onDisconnect([a.agent_id])}>
                    Disconnect
                  </Button>
                )}
                {a.can_add && (a.state === "missing" || a.state === "broken") && (
                  <Button size="sm" variant="tint" disabled={busy || blocked || a.state === "broken"} title={blocked ? "Fix the problem above first" : `Preview adding Yardmaster to ${a.agent}. ${SELF_NOTE}.`} onClick={() => onConnect([a.agent_id])}>
                    Connect
                  </Button>
                )}
              </span>
            </div>
            {(a.file || a.command) && (
              <div className="flex min-w-0 items-center gap-1.5 pl-5 text-meta text-ink-3">
                {a.file && <span className="shrink-0 font-mono">{a.file}</span>}
                {a.command && (
                  <span className="min-w-0 truncate font-mono" title={a.command}>
                    {a.command}
                  </span>
                )}
              </div>
            )}
            {!a.can_remove && (a.state === "connected" || a.state === "broken") && (
              <p className="pl-5 text-meta text-ink-3">
                {a.agent} has no command that removes a server. Remove it by hand in {a.manual ?? "its settings"}.
              </p>
            )}
            {!a.can_add && a.state !== "connected" && (
              <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 pl-5 text-meta text-ink-3">
                <span>
                  {a.agent} has no command that adds a server. Add it by hand in {a.manual ?? "its settings"}.
                </span>
                <Button size="sm" title="Copy the JSON to paste" onClick={() => copy(a.agent, overview.snippet)}>
                  {copied === a.agent ? "Copied" : "Copy JSON"}
                </Button>
              </div>
            )}
          </li>
        ))}
      </ul>

      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 pt-1">
        <Button
          size="sm"
          variant="tint"
          disabled={busy || blocked || connectable.length === 0}
          title={blocked ? "Fix the problem above first" : connectable.length === 0 ? "Every agent that can be set up already has it" : `Preview adding Yardmaster to ${connectable.map((a) => a.agent).join(", ")}`}
          onClick={() => onConnect([])}
        >
          Connect all
        </Button>
        <Button size="sm" disabled={testing} title="Starts the server once with the command above, asks for its tools, then stops it" onClick={runTest}>
          {testing ? "Testing…" : "Test"}
        </Button>
        {testing ? (
          <span className="shimmer text-meta text-ink-2" role="status">
            Starting the server… up to 10 s
          </span>
        ) : (
          test && (
            <span className="inline-flex min-w-0 items-center gap-1.5 text-meta text-ink-2" title={test.detail || test.summary}>
              <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${TEST_DOT[test.outcome]}`} aria-hidden />
              <span className="min-w-0 truncate">{test.summary}</span>
            </span>
          )
        )}
      </div>
      {test && !testing && test.detail && <p className="text-fine text-ink-3 [text-wrap:pretty]">{test.detail}</p>}
      {error && <p className="rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error}</p>}

      <div className="flex flex-col pt-2">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5">
          <span className="text-ui font-semibold text-ink-2">Tools</span>
          <span className="text-fine text-ink-3">
            {off > 0 ? `${off} off. ` : ""}Changes apply the next time an agent starts the server.
          </span>
        </div>
        {overview.tools.map((t) => (
          <Switch
            key={t.name}
            label={t.name}
            hint={t.destructive ? `Can stop a process. ${t.summary}` : t.summary}
            checked={t.enabled}
            onChange={(next) => toggle(t.name, next)}
          />
        ))}
      </div>
    </section>
  );
}
