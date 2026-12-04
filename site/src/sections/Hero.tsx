import { useRef } from "react";
import { ArrowDown } from "@phosphor-icons/react";
import { motion, useReducedMotion, useScroll, useTransform } from "motion/react";
import { Button, Shot } from "../components/ui";

const ease = [0.22, 1, 0.36, 1] as const;
const HEADLINE = "Know what your AI agents are doing to your machine.".split(" ");

export function Hero() {
  const reduce = useReducedMotion();
  const ref = useRef<HTMLElement>(null);
  // The capture starts tilted back and flattens as the reader scrolls past the hero.
  const { scrollYProgress } = useScroll({ target: ref, offset: ["start start", "end start"] });
  const rotateX = useTransform(scrollYProgress, [0, 0.6], reduce ? [0, 0] : [10, 0]);
  const y = useTransform(scrollYProgress, [0, 1], reduce ? [0, 0] : [0, 80]);

  return (
    <section id="top" ref={ref} className="relative overflow-hidden">
      <div className="hero-grid pointer-events-none absolute inset-0" aria-hidden />
      <div className="hero-light pointer-events-none absolute inset-0" aria-hidden />
      <div className="relative mx-auto grid w-full max-w-[1200px] grid-cols-1 items-center gap-12 px-5 pb-16 pt-32 sm:px-8 lg:grid-cols-12 lg:gap-8 lg:pb-24 lg:pt-40">
        <div className="lg:col-span-8">
          <h1 className="text-balance text-[2.5rem] font-medium leading-[1.04] tracking-[-0.03em] sm:text-[3.1rem] lg:text-[3.25rem] xl:text-[3.5rem]">
            {HEADLINE.map((word, i) => (
              <motion.span
                key={`${word}-${i}`}
                className="inline-block whitespace-pre"
                initial={reduce ? false : { opacity: 0, y: 14, filter: "blur(8px)" }}
                animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
                transition={{ duration: 0.7, delay: 0.05 + i * 0.045, ease }}
              >
                {word}
                {i < HEADLINE.length - 1 ? " " : ""}
              </motion.span>
            ))}
          </h1>
          <motion.p
            initial={reduce ? false : { opacity: 0, y: 12 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.8, delay: 0.5, ease }}
            className="mt-6 max-w-[52ch] text-[17px] leading-relaxed text-ink-2 sm:text-[19px]"
          >
            Live sessions, the ports and processes they hold, the tokens they burn, and what
            fills your disk. Local and open source.
          </motion.p>
          <motion.div
            initial={reduce ? false : { opacity: 0, y: 12 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.8, delay: 0.6, ease }}
            className="mt-8 flex flex-wrap items-center gap-3"
          >
            <Button tone="accent" href="#soon">
              Coming soon
            </Button>
            <Button href="#features">
              See it work
              <ArrowDown size={15} weight="bold" />
            </Button>
          </motion.div>
        </div>

        <div className="mx-auto w-full max-w-[400px] lg:col-span-4 lg:justify-self-end [perspective:1400px]">
          <motion.div
            style={{ rotateX, y, transformOrigin: "50% 100%" }}
            initial={reduce ? false : { opacity: 0, scale: 0.96 }}
            animate={{ opacity: 1, scale: 1 }}
            transition={{ duration: 1, delay: 0.25, ease }}
          >
            <Shot
              name="popover"
              alt="The Yardmaster tray popover: three agent sessions, one waiting for you, two processes left behind, and the ports they listen on."
              width={800}
              height={1200}
              priority
              className="overflow-hidden rounded-panel shadow-panel ring-1 ring-line"
            />
          </motion.div>
        </div>
      </div>
    </section>
  );
}
