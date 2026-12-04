import { ASK, LINKS } from "../content";
import { CommandLine } from "../components/landing/InstallLine";
import { Kicker, Rich, Tools } from "../components/ui";

/** "Do it yourself, or ask your agent": the same job done in the app and by an
 * agent through the MCP server, side by side. */
export function AskAgent() {
  return (
    <section className="ask-sec sec" aria-labelledby="ask-title">
      <div className="wrap">
        <div className="ask-head">
          <div>
            <Kicker>{ASK.kicker}</Kicker>
            <h2 className="h2" id="ask-title">
              {ASK.title}
            </h2>
          </div>
          <p className="lead">{ASK.lead}</p>
        </div>

        <div className="pairs">
          <div className="pair pair-head" aria-hidden="true">
            <p>
              <b>{ASK.youLabel}</b>
              <span>
                <Rich text={ASK.youSub} />
              </span>
            </p>
            <p>
              <b>{ASK.agentLabel}</b>
              <span>
                <Rich text={ASK.agentSub} />
              </span>
            </p>
          </div>
          {ASK.pairs.map((p) => (
            <div className="pair" key={p.prompt}>
              <div className="pair-you">
                <p className="pair-label">{ASK.youLabel}</p>
                <p>{p.you}</p>
                <code className="cli">{p.cli}</code>
              </div>
              <div className="pair-agent">
                <p className="pair-label">{ASK.agentLabel}</p>
                <p className="bubble">{p.prompt}</p>
                <div className="calls">
                  <span>calls</span>
                  <Tools names={p.tools} label="MCP tools it calls" />
                </div>
                {p.note && <p className="pair-note">{p.note}</p>}
              </div>
            </div>
          ))}
        </div>

        <div className="connect">
          <p className="connect-label">{ASK.connectLabel}</p>
          <CommandLine command={ASK.connect} />
          <p className="connect-more">
            {ASK.othersStart}{" "}
            <a className="link" href={LINKS.mcpDocs}>
              {ASK.othersLink}
            </a>
            . {ASK.noWrites}
          </p>
        </div>
      </div>
    </section>
  );
}
