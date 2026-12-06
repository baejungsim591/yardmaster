import { AFFILIATION, LINKS } from "../content";

export function Footer() {
  return (
    <footer className="foot">
      <div className="wrap">
        <nav aria-label="Footer">
          <a href={LINKS.docs}>Docs</a>
          <a href={LINKS.github}>GitHub</a>
          <a href={LINKS.discussions}>Discussions</a>
          <a href={LINKS.security}>Security</a>
          <a href={LINKS.license}>License</a>
          <a href={LINKS.editThisPage}>Edit this page on GitHub</a>
        </nav>
        <small>© Yardmaster contributors</small>
        <p className="affiliation">{AFFILIATION}</p>
      </div>
    </footer>
  );
}
