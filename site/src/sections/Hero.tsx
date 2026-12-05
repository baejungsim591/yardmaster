import { HERO } from "../content";
import { InstallLine } from "../components/landing/InstallLine";
import { Platforms } from "../components/landing/Platforms";
import { DownloadActions } from "../components/landing/DownloadActions";
import { Tour } from "../components/landing/Tour";

/**
 * Headline and lede, the app tour beside them (desktop) or right under them (narrow
 * screens, before the install box). Grid areas in landing.css do the reordering,
 * so the reading order stays headline, lede, app, install, buttons.
 */
export function Hero() {
  return (
    <section className="hero" aria-labelledby="hero-title">
      <div className="wrap hero-grid">
        <div className="hero-head">
          <p className="status">{HERO.status}</p>
          <h1 id="hero-title">{HERO.title}</h1>
          <p className="dek">{HERO.lede}</p>
        </div>

        <Tour />

        <div className="hero-rest">
          <InstallLine />
          <DownloadActions />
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
