import {
  siAmp,
  siClaude,
  siCursor,
  siGithubcopilot,
  siGooglegemini,
  siOpencode,
  siWarp,
  siWindsurf,
  siZedindustries,
} from "simple-icons";
import { useReducedMotion } from "motion/react";

interface Brand {
  name: string;
  path?: string;
}

/** Brand marks from simple-icons (CC0). Codex has no mark there; it gets the same
 * prompt glyph the app uses for agents without one. */
const BRANDS: Brand[] = [
  { name: "Claude Code", path: siClaude.path },
  { name: "Codex" },
  { name: "Cursor", path: siCursor.path },
  { name: "Gemini CLI", path: siGooglegemini.path },
  { name: "Copilot CLI", path: siGithubcopilot.path },
  { name: "OpenCode", path: siOpencode.path },
  { name: "Windsurf", path: siWindsurf.path },
  { name: "Zed", path: siZedindustries.path },
  { name: "Warp", path: siWarp.path },
  { name: "Amp", path: siAmp.path },
];

function BrandItem({ b }: { b: Brand }) {
  return (
    <li className="flex shrink-0 items-center gap-2.5 text-[15px] font-medium text-ink-2">
      {b.path ? (
        <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden>
          <path d={b.path} />
        </svg>
      ) : (
        <svg
          width="20"
          height="20"
          viewBox="0 0 16 16"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden
        >
          <path d="M3 4.5 6.5 8 3 11.5M8 11.5h5" />
        </svg>
      )}
      {b.name}
    </li>
  );
}

/** The one marquee on the page. Under reduced motion it becomes a wrapped row. */
export function WorksWith() {
  const reduce = useReducedMotion();
  return (
    <section className="border-t border-line py-12" aria-label="Agents and editors Yardmaster recognises">
      <p className="mx-auto w-full max-w-[1200px] px-5 text-[15px] text-ink-3 sm:px-8">
        Reads sessions from Claude Code and Codex. Attributes ports and processes to all of
        these.
      </p>
      {reduce ? (
        <ul className="mx-auto mt-6 flex w-full max-w-[1200px] flex-wrap gap-x-10 gap-y-4 px-5 sm:px-8">
          {BRANDS.map((b) => (
            <BrandItem key={b.name} b={b} />
          ))}
        </ul>
      ) : (
        <div className="fade-x mt-6 overflow-hidden">
          <ul className="flex w-max animate-marquee gap-14 pr-14 hover:[animation-play-state:paused]">
            {[...BRANDS, ...BRANDS].map((b, i) => (
              <BrandItem key={`${b.name}-${i}`} b={b} />
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
