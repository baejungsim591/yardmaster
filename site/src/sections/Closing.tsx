import { CLOSING, LINKS } from "../content";
import { InstallLine } from "../components/landing/InstallLine";
import { Button, GitHubIcon } from "../components/ui";

export function Closing() {
  return (
    <section className="closing sec" aria-labelledby="close-title">
      <div className="wrap">
        <h2 className="h2" id="close-title">
          {CLOSING.title}
        </h2>
        <div>
          <InstallLine />
          <div className="actions">
            <Button tone="ink" href={LINKS.releases}>
              Download app
            </Button>
            <Button href={LINKS.github}>
              <GitHubIcon />
              View on GitHub
            </Button>
          </div>
          <p className="closing-note">
            {CLOSING.note}{" "}
            <a className="link" href={LINKS.install}>
              {CLOSING.noteLink}
            </a>
            .
          </p>
        </div>
      </div>
    </section>
  );
}
