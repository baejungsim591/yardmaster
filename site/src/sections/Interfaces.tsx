import { useId, useState } from "react";
import { INTERFACES, LINKS, MCP_TOOLS } from "../content";
import { Rich, useTabKeys } from "../components/ui";
import { MenuBar } from "../components/landing/MenuBar";

/** The MCP server's tools: pick one to read what it returns and what it takes. */
function ToolExplorer() {
  const id = useId();
  const [active, setActive] = useState(() => Math.max(0, MCP_TOOLS.findIndex((t) => t.name === "whois")));
  const { refs, onKey } = useTabKeys(MCP_TOOLS.length, setActive);
  const tool = MCP_TOOLS[active];

  return (
    <div className="explorer">
      <div className="tool-grid" role="tablist" aria-label={`The server's ${MCP_TOOLS.length} tools`}>
        {MCP_TOOLS.map((t, i) => {
          const on = i === active;
          return (
            <button
              key={t.name}
              ref={(el) => {
                refs.current[i] = el;
              }}
              type="button"
              role="tab"
              id={`${id}-t-${t.name}`}
              aria-controls={`${id}-panel`}
              aria-selected={on}
              tabIndex={on ? 0 : -1}
              className={t.acts ? "acts" : undefined}
              onClick={() => setActive(i)}
              onKeyDown={(e) => onKey(e, i)}
            >
              {t.name}
            </button>
          );
        })}
      </div>
      <div className="tool-detail" role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-t-${tool.name}`}>
        <p className="tool-head">
          <code>{tool.name}</code>
          <span className={tool.acts ? "tool-kind acts" : "tool-kind"}>{tool.acts ? "Stops a process" : "Read-only"}</span>
        </p>
        <p className="tool-sum">{tool.summary}</p>
        <p className="tool-args">
          <span>Arguments</span>
          {tool.args.length === 0 ? (
            <em>none</em>
          ) : (
            tool.args.map((a) => <code key={a}>{a}</code>)
          )}
        </p>
        <a className="link" href={`${LINKS.mcpDocs}#${tool.name}`}>
          {tool.name} in the MCP reference
        </a>
      </div>
    </div>
  );
}

export function Interfaces() {
  const { app, cli, mcp } = INTERFACES;
  return (
    <section className="sec" aria-labelledby="if-title">
      <div className="wrap">
        <div className="ifaces-head">
          <h2 className="h2" id="if-title">
            {INTERFACES.title}
          </h2>
          <p className="lead">{INTERFACES.lead}</p>
        </div>

        <div className="ifaces">
          <article className="iface iface-app">
            <div>
              <p className="bin">{app.bin}</p>
              <h3>{app.title}</h3>
              <p>{app.body}</p>
            </div>
            <MenuBar />
          </article>

          <article className="iface iface-cli">
            <div>
              <p className="bin">{cli.bin}</p>
              <h3>{cli.title}</h3>
              <p>
                <Rich text={cli.body} />
              </p>
              <a className="link more" href="/docs/reference/cli/">
                CLI reference
              </a>
            </div>
            <pre className="snip" aria-label="Sample commands">
              {cli.sample.map(([cmd, note], i) => (
                <span key={cmd}>
                  {cmd}
                  {note && <span className="c">{`${" ".repeat(Math.max(1, 24 - cmd.length))}# ${note}`}</span>}
                  {i < cli.sample.length - 1 ? "\n" : ""}
                </span>
              ))}
            </pre>
          </article>

          <article className="iface iface-mcp">
            <div>
              <p className="bin">{mcp.bin}</p>
              <h3>{mcp.title}</h3>
              <p>
                <Rich text={mcp.body} />
              </p>
              <a className="link more" href={LINKS.mcpDocs}>
                MCP reference
              </a>
            </div>
            <ToolExplorer />
          </article>
        </div>
      </div>
    </section>
  );
}
