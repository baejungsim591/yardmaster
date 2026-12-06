import { useId, useRef, useSyncExternalStore, type KeyboardEvent } from "react";
import { siApple, siGithub, siHomebrew, siLinux, siNpm, siRust } from "simple-icons";
import { COMING_SOON, INSTALL, RELEASED, RELEASE_ASSETS, type InstallId } from "../../content";
import { CopyButton } from "../ui";

/* The chosen install method, shared by every install line on the page and kept in
   localStorage (`ym-install`). The server render always shows Homebrew. */

const KEY = "ym-install";
const DEFAULT: InstallId = "brew";
const listeners = new Set<() => void>();
let current: InstallId | null = null;

function isInstallId(v: string | null): v is InstallId {
  return INSTALL.some((o) => o.id === v);
}

function read(): InstallId {
  try {
    const v = localStorage.getItem(KEY);
    if (isInstallId(v)) return v;
  } catch {
    // storage unavailable: keep the default
  }
  return DEFAULT;
}

function subscribe(cb: () => void) {
  listeners.add(cb);
  const onStorage = (e: StorageEvent) => {
    if (e.key === KEY) {
      current = null;
      cb();
    }
  };
  window.addEventListener("storage", onStorage);
  return () => {
    listeners.delete(cb);
    window.removeEventListener("storage", onStorage);
  };
}

function getSnapshot(): InstallId {
  if (current === null) current = read();
  return current;
}

function choose(id: InstallId) {
  current = id;
  try {
    localStorage.setItem(KEY, id);
  } catch {
    // not persisted; the choice still holds for this page
  }
  listeners.forEach((l) => l());
}

/** Plain four-pane window glyph; simple-icons carries no Windows mark. */
const WINDOWS_PATH = "M2.5 2.5h9v9h-9zM12.5 2.5h9v9h-9zM2.5 12.5h9v9h-9zM12.5 12.5h9v9h-9z";

const ICONS: Record<InstallId, string> = {
  brew: siHomebrew.path,
  app: siApple.path,
  cargo: siRust.path,
  npm: siNpm.path,
  scoop: WINDOWS_PATH,
  releases: siGithub.path,
};
const OS_ICONS: Record<string, string> = {
  macOS: siApple.path,
  Windows: WINDOWS_PATH,
  Linux: siLinux.path,
};

function Glyph({ path }: { path: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      <path d={path} />
    </svg>
  );
}

/** A command in a box with Copy. Long commands wrap at spaces instead of being cut. */
export function CommandLine({ command }: { command: string }) {
  return (
    <div className="cmdline">
      <code className="cmd">{command}</code>
      <CopyButton text={command} />
    </div>
  );
}

/** Method tabs with their marks (Homebrew, npm, App, Cargo, Releases), then the command
 * with Copy and one line on what it installs. Releases lists the downloads per
 * platform instead. Keyboard: arrows, Home, End move between methods. While
 * RELEASED is false it shows the coming-soon note instead (no command would work). */
export function InstallLine({ className = "" }: { className?: string }) {
  if (!RELEASED) {
    return (
      <div className={`install ${className}`}>
        <div className="install-panel">
          <p className="install-note">
            <b>{COMING_SOON.title}</b> {COMING_SOON.body}
          </p>
        </div>
      </div>
    );
  }
  return <InstallTabs className={className} />;
}

function InstallTabs({ className }: { className: string }) {
  const id = useId();
  const selected = useSyncExternalStore(subscribe, getSnapshot, () => DEFAULT);
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const option = INSTALL.find((o) => o.id === selected) ?? INSTALL[0];

  const onKey = (e: KeyboardEvent<HTMLButtonElement>, i: number) => {
    let j: number | null = null;
    if (e.key === "ArrowRight") j = (i + 1) % INSTALL.length;
    if (e.key === "ArrowLeft") j = (i - 1 + INSTALL.length) % INSTALL.length;
    if (e.key === "Home") j = 0;
    if (e.key === "End") j = INSTALL.length - 1;
    if (j === null) return;
    e.preventDefault();
    choose(INSTALL[j].id);
    tabs.current[j]?.focus();
  };

  return (
    <div className={`install ${className}`}>
      <div className="seg" role="tablist" aria-label="Install method">
        {INSTALL.map((o, i) => {
          const on = o.id === selected;
          return (
            <button
              key={o.id}
              ref={(el) => {
                tabs.current[i] = el;
              }}
              type="button"
              role="tab"
              id={`${id}-t-${o.id}`}
              aria-controls={`${id}-panel`}
              aria-selected={on}
              tabIndex={on ? 0 : -1}
              onClick={() => choose(o.id)}
              onKeyDown={(e) => onKey(e, i)}
            >
              <Glyph path={ICONS[o.id]} />
              {o.label}
            </button>
          );
        })}
      </div>
      <div
        className="install-panel"
        role="tabpanel"
        id={`${id}-panel`}
        aria-labelledby={`${id}-t-${option.id}`}
      >
        {option.command ? (
          <CommandLine command={option.command} />
        ) : (
          <ul className="assets">
            {RELEASE_ASSETS.flatMap((a) =>
              a.files.map((f) => (
                <li key={f.url}>
                  <a href={f.url}>
                    <Glyph path={OS_ICONS[a.os]} />
                    <span>
                      <b>{a.os}</b>
                      <small>{f.label}</small>
                    </span>
                  </a>
                </li>
              )),
            )}
          </ul>
        )}
        <p className="install-note">{option.note}</p>
      </div>
    </div>
  );
}
