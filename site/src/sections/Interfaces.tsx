import { FEATURES, INTERFACES, LINKS, MCP_TOOLS } from "../content";
import { Frame, Kicker, Rich, Tools } from "../components/ui";

export function Interfaces() {
  const { app, cli, mcp } = INTERFACES;
  return (
    <section className="sec" aria-labelledby="if-title">
      <div className="wrap">
        <div className="ifaces-head">
          <div>
            <Kicker>{INTERFACES.kicker}</Kicker>
            <h2 className="h2" id="if-title">
              {INTERFACES.title}
            </h2>
          </div>
          <p className="lead">{INTERFACES.lead}</p>
        </div>

        <div className="ifaces">
          <article className="iface">
            <p className="bin">{app.bin}</p>
            <h3>{app.title}</h3>
            <p>{app.body}</p>
            <figure className="mini-fig">
              <Frame className="mini" shot="popover" alt={app.alt} />
              <figcaption>
                <b>Fig. {FEATURES.length + 1}</b>The tray popover.
              </figcaption>
            </figure>
          </article>

          <article className="iface">
            <p className="bin">{cli.bin}</p>
            <h3>{cli.title}</h3>
            <p>
              <Rich text={cli.body} />
            </p>
            <pre className="snip" aria-label="Sample commands">
              {cli.sample.map(([cmd, note], i) => (
                <span key={cmd}>
                  {cmd}
                  {note && <span className="c">{`${" ".repeat(Math.max(1, 24 - cmd.length))}# ${note}`}</span>}
                  {i < cli.sample.length - 1 ? "\n" : ""}
                </span>
              ))}
            </pre>
            <a className="link more" href="/docs/reference/cli/">
              CLI reference
            </a>
          </article>

          <article className="iface">
            <p className="bin">{mcp.bin}</p>
            <h3>{mcp.title}</h3>
            <p>{mcp.body}</p>
            <Tools names={MCP_TOOLS} label={`The server's ${MCP_TOOLS.length} tools`} />
            <p className="tools-note">
              <Rich text={mcp.note} />
            </p>
            <a className="link more" href={LINKS.mcpDocs}>
              MCP reference
            </a>
          </article>
        </div>
      </div>
    </section>
  );
}
