import { FEATURES, type AskLine, type Feature, type Figure } from "../content";
import { Frame, Kicker, Rich, Tools } from "../components/ui";

function Ask({ ask }: { ask: AskLine }) {
  return (
    <div className="ask">
      <p className="ask-label">Ask your agent</p>
      <p className="ask-prompt">{ask.prompt}</p>
      <div className="ask-calls">
        <span>It calls</span>
        <Tools names={ask.tools} label="MCP tools it calls" />
      </div>
      {ask.note && (
        <p className="ask-note">
          <Rich text={ask.note} />
        </p>
      )}
    </div>
  );
}

function FigureBlock({ figure }: { figure: Figure }) {
  return (
    <figure>
      <Frame className="shot" shot={figure.shot} alt={figure.alt} />
      <figcaption>{figure.caption}</figcaption>
    </figure>
  );
}

function Article({ f, flip }: { f: Feature; flip: boolean }) {
  const titleId = `f-${f.id}`;
  return (
    <section className={`feature sec${flip ? " flip" : ""}`} id={f.id} aria-labelledby={titleId}>
      <div className="wrap">
        <div className="copy-col">
          <Kicker>
            {f.name} <kbd>{f.kbd}</kbd>
          </Kicker>
          <h2 className="h2" id={titleId}>
            {f.question}
          </h2>
          <p className="lead">{f.lead}</p>
          <dl>
            {f.facts.map((x) => (
              <div key={x.term}>
                <dt>{x.term}</dt>
                <dd>
                  <Rich text={x.text} />
                </dd>
              </div>
            ))}
          </dl>
          <Ask ask={f.ask} />
          <a className="link more" href={f.docs.href}>
            {f.docs.label}
          </a>
        </div>
        <FigureBlock figure={f.figure} />
      </div>
    </section>
  );
}

export function Features() {
  return (
    <div id="features">
      {FEATURES.map((f, i) => (
        <Article key={f.id} f={f} flip={i % 2 === 1} />
      ))}
    </div>
  );
}
