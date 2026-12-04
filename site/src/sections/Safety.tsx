import { LINKS, SAFETY } from "../content";
import { Kicker, Rich } from "../components/ui";

export function Safety() {
  return (
    <section className="safety sec" id="safety" aria-labelledby="safe-title">
      <div className="wrap">
        <div>
          <Kicker>{SAFETY.kicker}</Kicker>
          <h2 className="h2" id="safe-title">
            {SAFETY.title}
          </h2>
          <p className="lead">{SAFETY.lead}</p>
          <p className="src">
            <a className="link" href={LINKS.safety}>
              {SAFETY.linkSafety}
            </a>
          </p>
          <p className="src">
            <a className="link" href={LINKS.architecture}>
              {SAFETY.linkArch}
            </a>
          </p>
        </div>
        <ul className="rules">
          {SAFETY.rules.map((r) => (
            <li key={r.title}>
              <h3>{r.title}</h3>
              <p>
                <Rich text={r.body} />
              </p>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}
