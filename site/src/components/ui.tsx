import { useId, useRef, type ComponentPropsWithoutRef, type PointerEvent, type ReactNode } from "react";
import { motion, useReducedMotion } from "motion/react";
import { useTheme } from "../theme";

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
    <svg width={size} height={size} viewBox="0 0 36 36" aria-hidden className="shrink-0">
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
