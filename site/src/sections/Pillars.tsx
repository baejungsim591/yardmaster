import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { H2, Lede, Reveal, Section, Shot } from "../components/ui";
import { PILLARS, type PillarId } from "../content";

/** Scroll-driven showcase: on large screens the capture stays pinned on the right and
 * swaps as each pillar's text passes the middle of the viewport (IntersectionObserver,
 * no scroll listener). Below `lg` every pillar stacks with its own capture. */
export function Pillars() {
  const [active, setActive] = useState<PillarId>("now");
  const reduce = useReducedMotion();
  const steps = useRef<Map<PillarId, HTMLElement>>(new Map());

  useEffect(() => {
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting) setActive(e.target.getAttribute("data-pillar") as PillarId);
        }
      },
      { rootMargin: "-45% 0px -45% 0px", threshold: 0 },
    );
    steps.current.forEach((el) => io.observe(el));
    return () => io.disconnect();
  }, []);

  const current = PILLARS.find((p) => p.id === active) ?? PILLARS[0];

  return (
    <Section id="features" className="border-t border-line py-20 lg:py-28">
      <Reveal>
        <H2>Four questions, one window.</H2>
        <Lede className="mt-4">
          The tray popover answers the first one at a glance. The main window answers all of
          them, across every agent on the machine.
        </Lede>
      </Reveal>

      <div className="mt-12 lg:grid lg:grid-cols-12 lg:gap-12">
        <ol className="flex flex-col gap-16 lg:col-span-4 lg:gap-0">
          {PILLARS.map((p, i) => {
            const selected = p.id === active;
            return (
              <li
                key={p.id}
                data-pillar={p.id}
                ref={(el) => {
                  if (el) steps.current.set(p.id, el);
                  else steps.current.delete(p.id);
                }}
                className="lg:flex lg:min-h-[64vh] lg:items-center"
              >
                <div
                  className={`border-l-2 pl-5 transition-colors duration-300 lg:py-2 ${
                    selected ? "border-accent" : "border-line lg:opacity-60"
                  }`}
                >
                  <p className="font-mono text-[13px] text-ink-3 tnum">0{i + 1}</p>
                  <h3 className="mt-2 text-[22px] font-medium tracking-[-0.01em]">
                    {p.name}
                    <span className="ml-3 text-[16px] font-normal text-accent-ink">{p.question}</span>
                  </h3>
                  <p className="mt-3 max-w-[44ch] text-[15.5px] leading-relaxed text-ink-2">{p.body}</p>
                </div>
                <Shot
                  name={p.id}
                  alt={p.alt}
                  width={2240}
                  height={1440}
                  className="mt-6 overflow-hidden rounded-panel shadow-panel ring-1 ring-line lg:hidden"
                />
              </li>
            );
          })}
        </ol>

        <div className="hidden lg:col-span-8 lg:block">
          <div className="sticky top-28">
            <div className="relative aspect-[1120/720] w-full">
              <AnimatePresence initial={false}>
                <motion.div
                  key={current.id}
                  initial={reduce ? false : { opacity: 0, scale: 0.985 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={reduce ? undefined : { opacity: 0 }}
                  transition={{ duration: 0.45, ease: [0.22, 1, 0.36, 1] }}
                  className="absolute inset-0"
                >
                  <Shot
                    name={current.id}
                    alt={current.alt}
                    width={2240}
                    height={1440}
                    className="overflow-hidden rounded-panel shadow-panel ring-1 ring-line"
                  />
                </motion.div>
              </AnimatePresence>
            </div>
          </div>
        </div>
      </div>
    </Section>
  );
}
