import { useRef } from "react";
import { motion, useInView, useReducedMotion } from "motion/react";

/** CLI output that arrives line by line the first time it scrolls into view, the way
 * it does in a real terminal. Static under reduced motion. */
export function Terminal({ text, className = "" }: { text: string; className?: string }) {
  const ref = useRef<HTMLPreElement>(null);
  const inView = useInView(ref, { once: true, amount: 0.3 });
  const reduce = useReducedMotion();
  const lines = text.split("\n");

  // Commands pause a beat before their output, so the eye reads them as typed.
  let t = 0;
  const delays = lines.map((l) => {
    const d = t;
    t += l.startsWith("$") ? 0.5 : l.trim() === "" ? 0.15 : 0.06;
    return d;
  });

  return (
    <pre
      ref={ref}
      className={`overflow-x-auto font-mono text-[12.5px] leading-[1.6] text-code-ink tnum ${className}`}
    >
      <code>
        {lines.map((l, i) => (
          <motion.span
            key={i}
            className={`block ${l.startsWith("$") ? "text-code-ink" : "text-code-ink-2"}`}
            initial={reduce ? false : { opacity: 0 }}
            animate={inView ? { opacity: 1 } : undefined}
            transition={{ duration: 0.2, delay: delays[i] }}
          >
            {l === "" ? " " : l}
          </motion.span>
        ))}
      </code>
    </pre>
  );
}
