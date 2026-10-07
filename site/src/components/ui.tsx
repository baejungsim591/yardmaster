import { useRef, type ComponentPropsWithoutRef, type PointerEvent, type ReactNode } from "react";
import { motion, useReducedMotion } from "motion/react";
import { useTheme } from "../theme";

/** The brand mark from the tray icon: an amber power ring with a bone stem. */
export function Mark({ size = 22 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 44 44" aria-hidden className="shrink-0">
      <path
        d="M 15.2 15.5 A 11.5 11.5 0 1 0 28.8 15.5"
        fill="none"
        stroke="var(--accent)"
        strokeWidth="4.2"
        strokeLinecap="round"
      />
      <rect x="20" y="6" width="4" height="16" rx="2" fill="currentColor" />
    </svg>
  );
}

type ButtonProps = ComponentPropsWithoutRef<"a"> & { tone?: "primary" | "ghost" | "accent" };

/** Anchor styled as a button; radius follows the app's control radius, no pills. */
export function Button({ tone = "ghost", className = "", children, ...rest }: ButtonProps) {
  const base =
    "inline-flex h-10 items-center gap-2 whitespace-nowrap rounded-control px-4 text-[15px] font-medium transition-[transform,background-color,border-color,opacity] duration-150 ease-out active:scale-[0.98]";
  const tones = {
    primary: "bg-ink text-surface hover:opacity-90",
    accent: "bg-accent text-[oklch(20%_0.02_60)] hover:opacity-90",
    ghost: "border border-line-2 bg-transparent text-ink hover:bg-wash",
  };
  return (
    <a className={`${base} ${tones[tone]} ${className}`} {...rest}>
      {children}
    </a>
  );
}

/** A real capture of the app; the file follows the resolved theme. */
export function Shot({
  name,
  alt,
  width,
  height,
  className = "",
  priority = false,
}: {
  name: string;
  alt: string;
  width: number;
  height: number;
  className?: string;
  priority?: boolean;
}) {
  const { resolved } = useTheme();
  return (
    <img
      src={`/shots/${name}-${resolved}.png`}
      alt={alt}
      width={width}
      height={height}
      loading={priority ? "eager" : "lazy"}
      fetchPriority={priority ? "high" : "auto"}
      decoding="async"
      className={`block h-auto w-full ${className}`}
    />
  );
}

/** Terminal-style block: always graphite, in both schemes, like the real thing. */
export function Code({ children, className = "" }: { children: string; className?: string }) {
  return (
    <pre
      className={`overflow-x-auto rounded-row bg-code p-5 font-mono text-[13px] leading-[1.6] text-code-ink tnum ${className}`}
    >
      <code>{children}</code>
    </pre>
  );
}

/** Enters once when scrolled into view, out of a slight blur; static under reduced motion. */
export function Reveal({
  children,
  className = "",
  delay = 0,
}: {
  children: ReactNode;
  className?: string;
  delay?: number;
}) {
  const reduce = useReducedMotion();
  return (
    <motion.div
      className={className}
      initial={reduce ? false : { opacity: 0, y: 16, filter: "blur(3px)" }}
      whileInView={{ opacity: 1, y: 0, filter: "blur(0px)" }}
      viewport={{ once: true, amount: 0.15 }}
      transition={{ duration: 0.6, delay, ease: [0.22, 1, 0.36, 1] }}
    >
      {children}
    </motion.div>
  );
}

/** A card whose 1px edge lights up under the pointer. Position goes straight to CSS
 * variables on the element, never through React state. */
export function SpotlightCard({
  children,
  className = "",
  as: Tag = "article",
}: {
  children: ReactNode;
  className?: string;
  as?: "article" | "div";
}) {
  const ref = useRef<HTMLElement>(null);
  const onMove = (e: PointerEvent<HTMLElement>) => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    el.style.setProperty("--mx", `${e.clientX - r.left}px`);
    el.style.setProperty("--my", `${e.clientY - r.top}px`);
  };
  return (
    <Tag ref={ref as never} onPointerMove={onMove} className={`spot ring-1 ring-line ${className}`}>
      {children}
    </Tag>
  );
}

export function Section({
  id,
  children,
  className = "",
}: {
  id?: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section id={id} className={`mx-auto w-full max-w-[1200px] px-5 sm:px-8 ${className}`}>
      {children}
    </section>
  );
}

export function H2({ children, className = "" }: { children: ReactNode; className?: string }) {
  return (
    <h2
      className={`text-balance text-[2rem] font-medium leading-[1.08] tracking-[-0.025em] sm:text-[2.6rem] ${className}`}
    >
      {children}
    </h2>
  );
}

export function Lede({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <p className={`max-w-[60ch] text-[17px] leading-relaxed text-ink-2 ${className}`}>{children}</p>;
}
