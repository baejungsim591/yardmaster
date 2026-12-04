import { FEATURES, type AskLine, type Feature, type Figure } from "../content";
import { Frame, Kicker, Rich, Tools } from "../components/ui";

function Ask({ ask }: { ask: AskLine }) {
  return (
    <div className="ask">
      <p className="ask-label">Ask your agent</p>
      <p className="bubble">{ask.prompt}</p>
      <div className="calls">
        <span>calls</span>
        <Tools names={ask.tools} label="MCP tools it calls" />
      </div>
      {ask.note && (
        <p className="pair-note">
          <Rich text={ask.note} />
        </p>
      )}
    </div>
  );
}

function FigureBlock({ figure, n }: { figure: Figure; n: number }) {
  return (
    <figure>
      {figure.kind === "shot" ? (
        <Frame className="shot" shot={figure.shot} alt={figure.alt} />
      ) : (
        <div className="frame shot ph-draw" role="img" aria-label={`${figure.title}. ${figure.detail}`}>
          <span className="ph-tag">placeholder</span>
          <div>
            <p>{figure.title}</p>
            <small>
              {figure.detail}
              {figure.sample && (
                <>
                  {" "}
                  <span className="mask">{figure.sample}</span>
                </>
              )}
            </small>
          </div>
        </div>
      )}
      <figcaption>
        <b>Fig. {n}</b>
        {figure.caption}
      </figcaption>
    </figure>
  );
}

function Article({ f, n }: { f: Feature; n: number }) {
  const titleId = `f-${f.id}`;
  return (
    <section className={`feature sec${f.flip ? " flip" : ""}`} id={f.id} aria-labelledby={titleId}>
      <div className="wrap">
        <div className="copy-col">
          <Kicker>
            {f.name} <span className="kbd">{f.kbd}</span>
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
        <FigureBlock figure={f.figure} n={n} />
      </div>
    </section>
  );
}

export function Features() {
  return (
    <div id="features">
      {FEATURES.map((f, i) => (
        <Article key={f.id} f={f} n={i + 1} />
      ))}
    </div>
  );
}
