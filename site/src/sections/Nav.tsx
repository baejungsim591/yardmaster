import { useState } from "react";
import { Moon, Sun } from "@phosphor-icons/react";
import { motion, useMotionValueEvent, useScroll } from "motion/react";
import { Mark } from "../components/ui";
import { useTheme } from "../theme";

const LINKS = [
  { href: "#features", label: "Features" },
  { href: "#safety", label: "Safety" },
  { href: "#roadmap", label: "Roadmap" },
];

/** Floating frosted island. Full width at the top of the page, condenses to a
 * centred bar once the reader has scrolled; the threshold flips once, so this is
 * not a per-frame state update. */
export function Nav() {
  const { resolved, toggle } = useTheme();
  const { scrollY } = useScroll();
  const [scrolled, setScrolled] = useState(false);
  useMotionValueEvent(scrollY, "change", (y) => setScrolled(y > 32));

  return (
    <div className="pointer-events-none fixed inset-x-0 top-0 z-30 flex justify-center px-3 pt-3 sm:px-5 sm:pt-4">
      <motion.nav
        layout
        transition={{ type: "spring", stiffness: 260, damping: 32 }}
        className={`glass pointer-events-auto flex h-14 w-full items-center justify-between rounded-panel border border-line pl-4 pr-2 ${
          scrolled ? "max-w-[760px]" : "max-w-[1200px]"
        }`}
        aria-label="Main"
      >
        <a href="#top" className="flex items-center gap-2.5 text-[16px] font-medium tracking-[-0.01em]">
          <Mark size={24} />
          Yardmaster
        </a>
        <ul className="hidden items-center gap-1 text-[14.5px] text-ink-2 md:flex">
          {LINKS.map((l) => (
            <li key={l.href}>
              <a
                href={l.href}
                className="rounded-control px-3 py-1.5 transition-colors hover:bg-wash hover:text-ink"
              >
                {l.label}
              </a>
            </li>
          ))}
        </ul>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={toggle}
            className="grid h-9 w-9 place-items-center rounded-control text-ink-2 transition-colors hover:bg-wash hover:text-ink"
            aria-label={resolved === "dark" ? "Switch to light theme" : "Switch to dark theme"}
          >
            {resolved === "dark" ? <Sun size={18} /> : <Moon size={18} />}
          </button>
          <a
            href="#soon"
            className="inline-flex h-9 items-center gap-2 rounded-control bg-accent px-3.5 text-[14px] font-medium text-[oklch(20%_0.02_60)] transition-opacity hover:opacity-90"
          >
            Soon
          </a>
        </div>
      </motion.nav>
    </div>
  );
}
