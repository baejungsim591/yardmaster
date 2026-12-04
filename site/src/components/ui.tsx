import {
  Fragment,
  useId,
  useRef,
  useState,
  type ComponentPropsWithoutRef,
  type KeyboardEvent,
  type ReactNode,
} from "react";

const MARK_FRAME = "translate(18 18) scale(0.97) translate(-18.2 -17.9)";
const MARK_BODY =
  "M3 14.6C3.4 11.4 5.4 9.8 7.8 9.8L19.9 9.6C24.2 9.6 28 10.8 29.8 12.3C31.4 13.6 32.9 16 32.9 18.2L32.9 20.9C32.9 21.3 32.6 21.6 32.2 21.6L4.4 21.6C3.6 21.6 3 21 3 20.2Z";
const MARK_VISOR =
  "M21.6 13.3L30.9 13.3C31.3 13.3 31.6 13.6 31.7 14L32.2 16.9C32.3 17.4 31.9 17.8 31.5 17.8L22.6 17.8C22.2 17.8 21.9 17.5 21.8 17.1L21.1 14C21 13.6 21.2 13.3 21.6 13.3Z";
const MARK_PROMPT = "26.9,14.2 28.9,15.55 26.9,16.9";
const MARK_GRASS = [
  "M1 26.4L1 25.4L2.7 23.45L4.4 25.11L6.1 23.19L7.8 24.89L9.5 23L11.2 24.73L12.9 22.87L14.6 24.63L16.3 22.81L18 24.6L19.7 22.81L21.4 24.63L23.1 22.87L24.8 24.73L26.5 23L28.2 24.89L29.9 23.19L31.6 25.11L33.3 23.45L35 25.4L35 26.4L31.6 26.69L28.2 26.91L24.8 27.07L21.4 27.17L18 27.2L14.6 27.17L11.2 27.07L7.8 26.91L4.4 26.69L1 26.4Z",
  "M0.08 24.9Q-0.28 23 -0.51 21.44Q1.63 23.34 1.78 24.9ZM2.63 24.9Q2.96 22.74 4.82 20.96Q4.46 23.13 4.33 24.9ZM1.31 24.9Q1.36 22.26 2.39 20.1Q3.11 22.74 3.09 24.9Z",
  "M32.15 24.7Q31.73 22.48 31.37 20.67Q33.78 22.89 33.95 24.7ZM34.85 24.7Q35.24 22.17 37.32 20.11Q36.81 22.63 36.65 24.7ZM33.45 24.7Q33.51 21.62 34.62 19.1Q35.37 22.18 35.34 24.7Z",
];

/** The brand mark from the tray icon: the mower in `currentColor`, the prompt in amber. */
export function Mark({ size = 22, accent = true }: { size?: number; accent?: boolean }) {
  const id = `mark${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const prompt = (stroke: string) => (
    <polyline
      points={MARK_PROMPT}
      fill="none"
      stroke={stroke}
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
    />
  );
  return (
    <svg width={size} height={size} viewBox="0 0 36 36" aria-hidden="true" focusable="false">
      <mask id={id} maskUnits="userSpaceOnUse" x="0" y="0" width="36" height="36">
        <g transform={MARK_FRAME}>
          <path d={MARK_BODY} fill="#fff" />
          <path d={MARK_VISOR} fill="#000" />
          {!accent && prompt("#fff")}
          <circle cx="7.7" cy="18.8" r="6.4" fill="#000" />
          <circle cx="7.7" cy="18.8" r="4.9" fill="#fff" />
          <circle cx="19.9" cy="21.2" r="4.6" fill="#000" />
          <circle cx="19.9" cy="21.2" r="3.2" fill="#fff" />
          {MARK_GRASS.map((d) => (
            <path key={`h${d}`} d={d} fill="#000" stroke="#000" strokeWidth={1.7} strokeLinejoin="round" />
          ))}
          {MARK_GRASS.map((d) => (
            <path key={d} d={d} fill="#fff" />
          ))}
        </g>
      </mask>
      <rect width="36" height="36" fill="currentColor" mask={`url(#${id})`} />
      {accent && <g transform={MARK_FRAME}>{prompt("var(--accent)")}</g>}
    </svg>
  );
}

/** Renders `backticks` in content strings as inline code. */
export function Rich({ text }: { text: string }) {
  const parts = text.split("`");
  return (
    <>
      {parts.map((p, i) => (i % 2 === 1 ? <code key={i}>{p}</code> : <Fragment key={i}>{p}</Fragment>))}
    </>
  );
}

const GITHUB_PATH =
  "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12";

export function GitHubIcon() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      <path d={GITHUB_PATH} />
    </svg>
  );
}

type ButtonProps = ComponentPropsWithoutRef<"a"> & { tone?: "ink" | "line"; small?: boolean };

/** A link styled as a button. */
export function Button({ tone = "line", small = false, className = "", children, ...rest }: ButtonProps) {
  return (
    <a className={`btn btn-${tone}${small ? " btn-sm" : ""} ${className}`} {...rest}>
      {children}
    </a>
  );
}

/**
 * A capture of the app in both schemes. Both files are in the markup and CSS shows
 * the one that matches the page (`.th-lt` / `.th-dk`), so the first paint is right
 * before React hydrates; lazy images that are not displayed are never fetched.
 */
export function ThemedShot({
  name,
  alt,
  eager = false,
}: {
  name: string;
  alt: string;
  eager?: boolean;
}) {
  const loading = eager ? "eager" : "lazy";
  return (
    <>
      <img className="th-lt" src={`/shots/${name}-light.png`} alt={alt} loading={loading} decoding="async" />
      <img className="th-dk" src={`/shots/${name}-dark.png`} alt={alt} loading={loading} decoding="async" />
    </>
  );
}

/**
 * A framed capture with its "placeholder" tag. The frame owns the aspect ratio and
 * the image fills it with `object-fit: cover` from the top left, so a new capture
 * with the same file name drops in without touching this code.
 */
export function Frame({
  shot,
  alt,
  className = "",
  tag = "placeholder",
  eager = false,
}: {
  shot: string;
  alt: string;
  className?: string;
  tag?: string | null;
  /** Above-the-fold captures (the hero) load at once instead of lazily. */
  eager?: boolean;
}) {
  return (
    <div className={`frame ${className}`}>
      {tag && <span className="ph-tag">{tag}</span>}
      <ThemedShot name={shot} alt={alt} eager={eager} />
    </div>
  );
}

/** Tool names as small chips; `kill_port`, the one tool that acts, is marked. */
/** MCP tool names, each linking to its entry in the MCP reference. `kill_port`, the one
 * tool that acts, is marked. */
export function Tools({ names, label }: { names: string[]; label: string }) {
  return (
    <ul className="tools" aria-label={label}>
      {names.map((n) => (
        <li key={n}>
          <a className={n === "kill_port" ? "acts" : undefined} href={`/docs/reference/mcp/#${n}`}>
            {n}
          </a>
        </li>
      ))}
    </ul>
  );
}

/** Arrow-key movement across a set of tabs (roving tabindex). */
export function useTabKeys(count: number, onMove: (i: number) => void, vertical = false) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const onKey = (e: KeyboardEvent<HTMLButtonElement>, i: number) => {
    const fwd = e.key === "ArrowRight" || (vertical && e.key === "ArrowDown");
    const back = e.key === "ArrowLeft" || (vertical && e.key === "ArrowUp");
    let j: number | null = null;
    if (fwd) j = (i + 1) % count;
    if (back) j = (i - 1 + count) % count;
    if (e.key === "Home") j = 0;
    if (e.key === "End") j = count - 1;
    if (j === null) return;
    e.preventDefault();
    onMove(j);
    refs.current[j]?.focus();
  };
  return { refs, onKey };
}

async function writeClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // fall through to the textarea route
  }
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.setAttribute("readonly", "");
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

/** Copies `text` (always the full text, even when the line shows it cut off). */
export function CopyButton({ text, label = "Copy command" }: { text: string; label?: string }) {
  const [done, setDone] = useState(false);
  const onClick = async () => {
    if (await writeClipboard(text)) {
      setDone(true);
      window.setTimeout(() => setDone(false), 1600);
    }
  };
  return (
    <>
    <button type="button" className="copy" onClick={onClick} data-done={done || undefined} aria-label={label}>
      {done ? (
        <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
          <path d="M3.5 8.5 6.5 11.5 12.5 4.5" />
        </svg>
      ) : (
        <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
          <rect x="5.5" y="5.5" width="8" height="8" rx="1.5" />
          <path d="M10.5 3.5v-.5a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h.5" />
        </svg>
      )}
      <span className="copy-text" aria-hidden="true">
        {done ? "Copied" : "Copy"}
      </span>
    </button>
    <span className="sr-only" aria-live="polite">
      {done ? "Copied to the clipboard" : ""}
    </span>
    </>
  );
}

/** A small label above a heading: the feature's name and its shortcut. */
export function Kicker({ children }: { children: ReactNode }) {
  return <p className="kicker">{children}</p>;
}
