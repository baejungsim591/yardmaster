import { CLOSING, COMING_SOON, LINKS, RELEASED } from "../content";
import { InstallLine } from "../components/landing/InstallLine";
import { DownloadActions } from "../components/landing/DownloadActions";

export function Closing() {
  return (
    <section className="closing sec" aria-labelledby="close-title">
      <div className="wrap">
        <h2 className="h2" id="close-title">
          {CLOSING.title}
        </h2>
        <div>
          <InstallLine />
          <DownloadActions />
          <p className="closing-note">
            {RELEASED ? CLOSING.note : COMING_SOON.closingNote}{" "}
            <a className="link" href={RELEASED ? LINKS.firstLaunch : LINKS.safety}>
              {RELEASED ? CLOSING.noteLink : COMING_SOON.closingLink}
            </a>
            .
          </p>
        </div>
      </div>
    </section>
  );
}
