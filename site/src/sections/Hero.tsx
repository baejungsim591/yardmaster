import { HERO, LINKS } from "../content";
import { Composite } from "../components/landing/Composite";
import { InstallLine } from "../components/landing/InstallLine";
import { Platforms } from "../components/landing/Platforms";
import { Button, GitHubIcon, Kicker } from "../components/ui";

/**
 * Headline and lede, the app beside them (desktop) or right under them (narrow
 * screens, before the install line). Grid areas in landing.css do the reordering,
 * so the reading order stays headline, lede, app, install, buttons.
 */
export function Hero() {
  return (
    <section className="hero" aria-labelledby="hero-title">
      <div className="wrap hero-grid">
        <div className="hero-head">
          <Kicker led>{HERO.kicker}</Kicker>
          <h1 id="hero-title">
            {HERO.titleStart} <em>{HERO.titleEnd}</em>
          </h1>
          <p className="dek">{HERO.lede}</p>
        </div>

        <Composite />

        <div className="hero-rest">
          <InstallLine />
          <div className="actions">
            <Button tone="ink" href={LINKS.download}>
              Download app
            </Button>
            <Button href={LINKS.github}>
              <GitHubIcon />
              View on GitHub
            </Button>
          </div>
          <Platforms />
          <ul className="facts" aria-label="Facts">
            {HERO.facts.map((f) => (
              <li key={f}>{f}</li>
            ))}
          </ul>
        </div>
      </div>
    </section>
  );
}
