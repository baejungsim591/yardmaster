import { LINKS } from "../content";
import { GitHubIcon } from "../components/ui";
import { useTheme } from "../theme";

export function Nav() {
  const { resolved, toggle } = useTheme();
  return (
    <header className="masthead">
      <div className="wrap">
        <a className="brand" href="/" aria-label="Yardmaster home">
          <img src="/favicon.svg" alt="" width="28" height="28" />
          <span>Yardmaster</span>
        </a>
        <nav className="nav" aria-label="Main">
          <a href={LINKS.docs}>Docs</a>
          <a className="hide-sm" href={LINKS.changelog}>
            Changelog
          </a>
          <a className="btn btn-line btn-sm" href={LINKS.github} aria-label="Star Yardmaster on GitHub">
            <GitHubIcon />
            <span className="hide-xs">Star on GitHub</span>
          </a>
          <button
            type="button"
            className="icon-btn"
            onClick={toggle}
            aria-label={resolved === "dark" ? "Switch to light theme" : "Switch to dark theme"}
          >
            <svg
              className="icon-moon"
              viewBox="0 0 20 20"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
              focusable="false"
            >
              <path d="M16.5 12.2A7 7 0 0 1 7.8 3.5a7 7 0 1 0 8.7 8.7Z" />
            </svg>
            <svg
              className="icon-sun"
              viewBox="0 0 20 20"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              aria-hidden="true"
              focusable="false"
            >
              <circle cx="10" cy="10" r="3.4" />
              <path d="M10 1.8v2M10 16.2v2M1.8 10h2M16.2 10h2M4.2 4.2l1.4 1.4M14.4 14.4l1.4 1.4M4.2 15.8l1.4-1.4M14.4 5.6l1.4-1.4" />
            </svg>
          </button>
        </nav>
      </div>
    </header>
  );
}
