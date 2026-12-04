import { useId, useState } from "react";
import { siModelcontextprotocol } from "simple-icons";
import { ASK, LINKS } from "../content";
import { CommandLine } from "../components/landing/InstallLine";
import { Rich, useTabKeys } from "../components/ui";

/** A sample agent conversation: the prompt, each MCP tool call with what came back,
 * the agent's answer, and the same job done by hand. */
function Conversation() {
  const id = useId();
  const [active, setActive] = useState(0);
  const { refs, onKey } = useTabKeys(ASK.chats.length, setActive, true);
  const chat = ASK.chats[active];

  return (
    <div className="ask-body">
      <div className="topics" role="tablist" aria-label="Sample requests" aria-orientation="vertical">
        {ASK.chats.map((c, i) => {
          const on = i === active;
          return (
            <button
              key={c.id}
              ref={(el) => {
                refs.current[i] = el;
              }}
              type="button"
              role="tab"
              id={`${id}-t-${c.id}`}
              aria-controls={`${id}-panel`}
              aria-selected={on}
              tabIndex={on ? 0 : -1}
              onClick={() => setActive(i)}
              onKeyDown={(e) => onKey(e, i)}
            >
              <span className="topic-name">{c.topic}</span>
              <span className="topic-tools">{c.calls.map((x) => x.tool).join(" · ")}</span>
            </button>
          );
        })}
      </div>

      <div className="convo-col">
        <div className="convo" role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-t-${chat.id}`}>
          <div className="convo-bar">
            <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
              <path d={siModelcontextprotocol.path} />
            </svg>
            <span>Your agent</span>
            <span className="convo-via">with yardmaster-mcp</span>
          </div>
          <ol className="convo-body" key={chat.id}>
            <li className="msg-you">
              <span className="sr-only">You: </span>
              {chat.prompt}
            </li>
            {chat.calls.map((c, i) => (
              <li className="call" key={`${c.tool}${i}`}>
                <p className="call-head">
                  <span className="sr-only">Tool call: </span>
                  <a className={c.tool === "kill_port" ? "call-tool acts" : "call-tool"} href={`${LINKS.mcpDocs}#${c.tool}`}>
                    {c.tool}
                  </a>
                  {c.args && <span className="call-args">{c.args}</span>}
                </p>
                <p className="call-result">{c.result}</p>
              </li>
            ))}
            <li className="msg-agent">
              <span className="sr-only">Agent: </span>
              {chat.reply}
            </li>
          </ol>
          <div className="convo-foot">
            <span className="convo-foot-label">{ASK.yourselfLabel}</span>
            <span className="convo-app">
              In the app: <b>{chat.app}</b>
            </span>
            <code className="convo-cli">{chat.cli}</code>
          </div>
        </div>
        <p className="sample-note">{ASK.sample}</p>
      </div>
    </div>
  );
}

/** One connect command per agent, with Copy. */
function Connect() {
  const id = useId();
  const [active, setActive] = useState(0);
  const { refs, onKey } = useTabKeys(ASK.connect.length, setActive);
  const opt = ASK.connect[active];

  return (
    <div className="connect">
      <h3>{ASK.connectTitle}</h3>
      <div className="connect-box">
        <div className="seg" role="tablist" aria-label="Agent to connect">
          {ASK.connect.map((c, i) => {
            const on = i === active;
            return (
              <button
                key={c.id}
                ref={(el) => {
                  refs.current[i] = el;
                }}
                type="button"
                role="tab"
                id={`${id}-t-${c.id}`}
                aria-controls={`${id}-panel`}
                aria-selected={on}
                tabIndex={on ? 0 : -1}
                onClick={() => setActive(i)}
                onKeyDown={(e) => onKey(e, i)}
              >
                {c.label}
              </button>
            );
          })}
        </div>
        <div role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-t-${opt.id}`}>
          <CommandLine command={opt.command} />
          <p className="install-note">
            <Rich text={ASK.connectNotes[opt.id]} />
          </p>
        </div>
      </div>
      <p className="connect-more">
        {ASK.noWrites}{" "}
        <a className="link" href={LINKS.mcpDocs}>
          MCP reference
        </a>
      </p>
    </div>
  );
}

/** "Do it yourself, or ask your agent": what an agent does through the MCP server,
 * shown as a conversation, with the same job by hand underneath. */
export function AskAgent() {
  return (
    <section className="ask-sec sec" aria-labelledby="ask-title">
      <div className="wrap">
        <div className="sec-head">
          <h2 className="h2" id="ask-title">
            {ASK.title}
          </h2>
          <p className="lead">{ASK.lead}</p>
        </div>
        <Conversation />
        <Connect />
      </div>
    </section>
  );
}
