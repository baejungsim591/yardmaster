import { LINKS, OSS, type Contributor } from "../content";
import { Button, GitHubIcon, Rich } from "../components/ui";

/** License, how to help, and the people who did. `contributors` is read from GitHub
 * when the site builds; `null` means the build could not read it. */
export function OpenSource({ contributors }: { contributors: Contributor[] | null }) {
  const people = contributors ?? [];
  return (
    <section className="oss" aria-labelledby="oss-title">
      <div className="wrap">
        <div className="oss-grid">
          <div>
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
            {people.length === 0 && <p>{OSS.wallEmpty}</p>}
            <a className="link" href={`${LINKS.github}/graphs/contributors`}>
              {OSS.wallMore}
            </a>
          </div>
          {people.length > 0 && (
            <ul className="avatars" aria-label="Contributors">
              {people.map((p) => (
                <li key={p.login}>
                  <a href={p.href} title={p.login}>
                    <img src={p.avatar} alt={p.login} width={40} height={40} loading="lazy" decoding="async" referrerPolicy="no-referrer" />
                  </a>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
    </section>
  );
}
