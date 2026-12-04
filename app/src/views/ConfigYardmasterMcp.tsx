import { useEffect, useState } from "react";
import { ConfigBox, ConfigSection } from "../components/ConfigBox";
import { Button, Switch, VendorDot } from "../components/ui";
import { copyText, getMcpOverview, setMcpToolEnabled, testMcpServer } from "../lib/ipc";
import type { Agent, HealthOutcome, McpAgentRow, McpOverview, McpTestResult } from "../types";
import { Chevron, agentKey, messageOf } from "./ConfigParts";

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
  const [toolsOpen, setToolsOpen] = useState(false);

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

  const INTRO = "Lets your agents check ports, stop their own servers safely, and check secrets, rules, skills, and limits through Yardmaster.";

  if (!overview) {
    return (
      <ConfigSection title="Yardmaster" hint="Its own MCP server" >
        <ConfigBox>
          {error ? <p className="text-meta text-danger">{error}</p> : <p className="shimmer text-meta text-ink-3">Reading the agents…</p>}
        </ConfigBox>
      </ConfigSection>
    );
  }

  const blocked = overview.problem !== null;
  const connectable = overview.agents.filter((a) => a.can_add && a.state !== "connected" && a.state !== "taken");
  const off = overview.tools.filter((t) => !t.enabled).length;
  const on = overview.tools.length - off;

  return (
    <ConfigSection
      title="Yardmaster"
      hint="Its own MCP server, for your agents"
      trailing={
        <>
          <Button
            size="sm"
            variant="tint"
            disabled={busy || blocked || connectable.length === 0}
            title={blocked ? "Fix the problem above first" : connectable.length === 0 ? "Every agent that can be set up already has it" : `Preview adding Yardmaster to ${connectable.map((a) => a.agent).join(", ")}`}
            onClick={() => onConnect([])}
          >
            Connect all
          </Button>
          <Button size="sm" disabled={testing} title="Starts the server once with the command below, asks for its tools, then stops it" onClick={runTest}>
            {testing ? "Testing…" : "Test"}
          </Button>
        </>
      }
    >
      <ConfigBox className="gap-2" >
        <div className="flex min-w-0 items-baseline gap-2 text-meta" title={INTRO}>
          <span className="shrink-0 text-ink-3">Agents run</span>
          <span className="min-w-0 truncate font-mono text-ink-2" title={overview.command}>
            {overview.command}
          </span>
        </div>
        {overview.problem && <p className="rounded-control bg-accent/10 px-2.5 py-1.5 text-meta text-accent-ink [text-wrap:pretty]">{overview.problem}</p>}
        {(testing || test) && (
          <div className="flex min-w-0 flex-col gap-0.5">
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
            {test && !testing && test.detail && <p className="text-fine text-ink-3 [text-wrap:pretty]">{test.detail}</p>}
          </div>
        )}
        {error && <p className="rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error}</p>}

        <ul className="flex flex-col border-t border-line">
          {overview.agents.map((a) => (
            <li key={agentKey(a.agent_id)} className="group/agent flex min-w-0 flex-col gap-0.5 border-b border-line py-1.5 last:border-b-0">
              <div className="flex min-w-0 items-center gap-2">
                <VendorDot agent={agentKey(a.agent_id)} />
                <span className="shrink-0 text-title font-title text-ink">{a.agent}</span>
                <span className="inline-flex min-w-0 items-center gap-1.5 text-meta text-ink-2">
                  <span className={`h-2 w-2 shrink-0 rounded-full ${STATE_DOT[a.state]}`} aria-hidden />
                  <span className="truncate" title={a.command ? `${a.label}\n${a.command}` : a.label}>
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
              {a.file && <div className="truncate pl-4 font-mono text-meta text-ink-3" title={a.command ?? a.file}>{a.file}</div>}
              {!a.can_remove && (a.state === "connected" || a.state === "broken") && (
                <p className="pl-4 text-meta text-ink-3">No remove command. Remove it by hand in {a.manual ?? "its settings"}.</p>
              )}
              {!a.can_add && a.state !== "connected" && (
                <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 pl-4 text-meta text-ink-3">
                  <span>No add command. Add it by hand in {a.manual ?? "its settings"}.</span>
                  <Button size="sm" title="Copy the JSON to paste" onClick={() => copy(a.agent, overview.snippet)}>
                    {copied === a.agent ? "Copied" : "Copy JSON"}
                  </Button>
                </div>
              )}
            </li>
          ))}
        </ul>

        <div className="border-t border-line pt-1.5">
          <button
            type="button"
            aria-expanded={toolsOpen}
            title="Which tools agents may call. Changes apply the next time an agent starts the server."
            onClick={() => setToolsOpen((o) => !o)}
            className="flex items-center gap-1.5 rounded-control text-left text-ui font-medium text-ink-2 hover:text-ink"
          >
            <Chevron open={toolsOpen} />
            <span>
              Tools · {on} on{off > 0 ? ` · ${off} off` : ""}
            </span>
          </button>
          {toolsOpen && (
            <div className="rise flex flex-col pt-1">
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
          )}
        </div>
      </ConfigBox>
    </ConfigSection>
  );
}
