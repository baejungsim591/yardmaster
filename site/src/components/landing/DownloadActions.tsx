import { useSyncExternalStore } from "react";
import { COMING_SOON, DOWNLOADS, LINKS, PRIMARY_DOWNLOAD, RELEASED, type DownloadOs } from "../../content";
import { Button, GitHubIcon } from "../ui";

/* The visitor's system, read once on the client. The server render and the first
   client render say macOS (the default), then React swaps in the real value. A
   missing or odd user agent keeps macOS; phones and tablets keep it too, because
   the desktop build is what they would download for later. */

type UaData = { platform?: string };

function detect(): DownloadOs {
  if (typeof navigator === "undefined") return "macOS";
  const data = (navigator as Navigator & { userAgentData?: UaData }).userAgentData;
  const hint = `${data?.platform ?? ""} ${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`;
  if (/android|iphone|ipad|ipod/i.test(hint)) return "macOS";
  if (/win/i.test(hint) && !/darwin/i.test(hint)) return "Windows";
  if (/mac/i.test(hint)) return "macOS";
  if (/linux|x11|cros/i.test(hint)) return "Linux";
  return "macOS";
}

const noop = () => () => {};

function useOs(): DownloadOs {
  return useSyncExternalStore(noop, detect, () => "macOS");
}

/**
 * The call to action under the install box. Released: a primary Download button for
 * the visitor's system, GitHub, and the other downloads as plain links below.
 * Not released: a link to the docs and GitHub, nothing that would 404 as a download.
 */
export function DownloadActions() {
  const os = useOs();

  if (!RELEASED) {
    return (
      <div className="actions">
        <Button tone="ink" href={LINKS.docs}>
          {COMING_SOON.cta}
        </Button>
        <Button href={LINKS.github}>
          <GitHubIcon />
          View on GitHub
        </Button>
      </div>
    );
  }

  const primary = PRIMARY_DOWNLOAD[os];
  const others = Object.values(DOWNLOADS).filter((d) => d.url !== primary.url);
  return (
    <>
      <div className="actions">
        <Button tone="ink" href={primary.url}>
          Download for {os}
        </Button>
        <Button href={LINKS.github}>
          <GitHubIcon />
          View on GitHub
        </Button>
      </div>
      <p className="dl-others">
        Also:{" "}
        {others.map((d, i) => (
          <span key={d.url}>
            {i > 0 && " · "}
            <a className="link" href={d.url}>
              {d.os} {d.label.split(",")[0]}
            </a>
          </span>
        ))}
      </p>
    </>
  );
}
