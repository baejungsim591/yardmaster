import { LINKS, OSS } from "../content";
import { Button, GitHubIcon, Kicker, Rich } from "../components/ui";

const WALL_SLOTS = 24;

export function OpenSource() {
  return (
    <section className="oss" aria-labelledby="oss-title">
      <div className="wrap">
        <div className="oss-grid">
          <div>
            <Kicker led>{OSS.kicker}</Kicker>
            <h2 className="h2" id="oss-title">
              {OSS.title}
            </h2>
            <p className="lead">{OSS.lead}</p>
            <div className="actions">
              <Button tone="ink" href={LINKS.github}>
                <GitHubIcon />
                Star on GitHub
              </Button>
              <Button href={LINKS.goodFirstIssues}>Good first issues</Button>
            </div>
          </div>
          <ul className="oss-items">
            {OSS.items.map((it) => (
              <li key={it.title}>
                <h3>{it.title}</h3>
                <p>
                  <Rich text={it.body} />
                </p>
                <a className="link" href={it.link.href}>
                  {it.link.label}
                </a>
              </li>
            ))}
          </ul>
        </div>
        <div className="wall">
          <div>
            <h3>{OSS.wallTitle}</h3>
            <p>{OSS.wallNote}</p>
          </div>
          <ul className="avatars" aria-label="Contributor wall, placeholder">
            {Array.from({ length: WALL_SLOTS }, (_, i) => (
              <li key={i} />
            ))}
          </ul>
        </div>
      </div>
    </section>
  );
}
