import { useEffect, useId, useRef, useSyncExternalStore, type KeyboardEvent } from "react";
import { INSTALL, LINKS, RELEASES_NOTE, type InstallId } from "../../content";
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

/** One command on one line. Too long for the line: it fades at the right edge and
 * scrolls; Copy always copies the whole text. */
export function CommandLine({ command }: { command: string }) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const check = () => {
      const over = el.scrollWidth > el.clientWidth + 1;
      const atEnd = el.scrollLeft + el.clientWidth >= el.scrollWidth - 2;
      el.toggleAttribute("data-fade", over && !atEnd);
    };
    check();
    const ro = new ResizeObserver(check);
    ro.observe(el);
    el.addEventListener("scroll", check, { passive: true });
    return () => {
      ro.disconnect();
      el.removeEventListener("scroll", check);
    };
  }, [command]);

  return (
    <div className="cmdline">
      <div className="cmd" ref={ref} tabIndex={0} role="group" aria-label="Command">
        <code>{command}</code>
      </div>
      <CopyButton text={command} />
    </div>
  );
}

/** A segmented switch (Homebrew, App, Cargo, Releases) and one command with Copy,
 * about the height of a button. Keyboard: arrows, Home, End move between methods. */
export function InstallLine({ className = "" }: { className?: string }) {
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
          <p className="install-note">
            <a className="link" href={LINKS.releases}>
              Download from GitHub Releases
            </a>
            <span className="install-aside"> · {RELEASES_NOTE}</span>
          </p>
        )}
      </div>
    </div>
  );
}
