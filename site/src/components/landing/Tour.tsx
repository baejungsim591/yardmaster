import { type RefObject, useEffect, useRef, useState } from "react";
import { HERO } from "../../content";
import { Frame } from "../ui";

/**
 * The hero: a short tour of the real app. Each step shows one capture and moves a
 * camera onto the part that answers one question, where the text is readable; a new
 * capture crossfades in while its camera moves. Steps advance on their own while the
 * tour is on screen, hold while the pointer or focus is inside, and stop for good once
 * a step is picked or Pause is pressed. Under reduced motion nothing moves on its own.
 *
 * Boxes are [left, top, right, bottom] in percent of the capture (2240×1440, from
 * `node scripts/shots.mjs landing now now-open reclaim`); check them after a
 * recapture if the layout moved. Copy lives in `HERO.tour`.
 */
const SHOTS = ["now", "now-open", "reclaim"] as const;
type Shot = (typeof SHOTS)[number];
type Box = readonly [number, number, number, number];

const SCENES: Record<string, { shot: Shot; box: Box | null }> = {
  overview: { shot: "now", box: null },
  waiting: { shot: "now-open", box: [5.4, 46.5, 51.5, 81] },
  ports: { shot: "now-open", box: [53.2, 47, 98, 89] },
  limits: { shot: "now", box: [5.4, 48.5, 36, 90] },
  reclaim: { shot: "reclaim", box: [26.4, 0.5, 99.5, 43] },
};

const STEP_MS = 4600;

const STEPS = HERO.tour.steps.map((s) => ({ ...s, ...(SCENES[s.id] ?? SCENES.overview) }));

/** The camera that fills the frame with `box`, kept inside the capture. */
function camera(box: Box | null): string {
  if (!box) return "none";
  const [l, t, r, b] = box;
  const s = Math.min(2.2, 94 / (r - l), 94 / (b - t));
  const clamp = (v: number) => Math.min(0, Math.max(100 - 100 * s, v));
  const tx = clamp(50 - ((l + r) / 2) * s);
  const ty = clamp(50 - ((t + b) / 2) * s);
  return `translate(${tx.toFixed(2)}%, ${ty.toFixed(2)}%) scale(${s.toFixed(3)})`;
}

/** Each capture keeps the camera of the last step that showed it, so the next step
 * that uses it moves on from there instead of jumping. */
function lastBox(shot: Shot, active: number): Box | null {
  for (let k = 0; k < STEPS.length; k += 1) {
    const step = STEPS[(active - k + STEPS.length) % STEPS.length];
    if (step.shot === shot) return step.box;
  }
  return null;
}

function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    const q = window.matchMedia("(prefers-reduced-motion: reduce)");
    setReduced(q.matches);
    const on = () => setReduced(q.matches);
    q.addEventListener("change", on);
    return () => q.removeEventListener("change", on);
  }, []);
  return reduced;
}

function useOnScreen(ref: RefObject<HTMLElement | null>): boolean {
  const [on, setOn] = useState(true);
  useEffect(() => {
    const el = ref.current;
    if (!el || !("IntersectionObserver" in window)) return;
    const io = new IntersectionObserver(([e]) => setOn(e.isIntersecting), { threshold: 0.35 });
    io.observe(el);
    return () => io.disconnect();
  }, [ref]);
  return on;
}

export function Tour() {
  const t = HERO.tour;
  const root = useRef<HTMLDivElement>(null);
  const reduced = useReducedMotion();
  const onScreen = useOnScreen(root);
  const [active, setActive] = useState(0);
  const [inside, setInside] = useState(false);
  const [stopped, setStopped] = useState(false);

  const playing = !reduced && !stopped && !inside && onScreen;

  useEffect(() => {
    if (!playing) return;
    const id = window.setTimeout(() => setActive((a) => (a + 1) % STEPS.length), STEP_MS);
    return () => window.clearTimeout(id);
  }, [active, playing]);

  const step = STEPS[active];

  return (
    <div
      ref={root}
      className="tour"
      role="group"
      aria-roledescription="tour"
      aria-label={t.label}
      onMouseEnter={() => setInside(true)}
      onMouseLeave={() => setInside(false)}
      onFocus={() => setInside(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setInside(false);
      }}
    >
      <div className="tour-shot" role="img" aria-label={step.alt}>
        {SHOTS.map((shot) => {
          const on = shot === step.shot;
          const box = on ? step.box : lastBox(shot, active);
          return (
            <div
              key={shot}
              className={`tour-cam${on ? " is-on" : ""}`}
              style={{ transform: camera(box) }}
              aria-hidden="true"
            >
              <Frame shot={shot} eager={shot === "now"} alt="" />
              {on && box && (
                <span
                  key={active}
                  className="tour-spot"
                  style={{
                    left: `${box[0]}%`,
                    top: `${box[1]}%`,
                    width: `${box[2] - box[0]}%`,
                    height: `${box[3] - box[1]}%`,
                  }}
                />
              )}
            </div>
          );
        })}
      </div>

      <ol className="tour-steps">
        {STEPS.map((s, i) => (
          <li key={s.id}>
            <button
              type="button"
              aria-current={i === active ? "step" : undefined}
              onClick={() => {
                setActive(i);
                setStopped(true);
              }}
            >
              <span
                key={`${active}-${playing}`}
                className={`tour-bar${i === active && playing ? " is-running" : ""}`}
                style={{ animationDuration: `${STEP_MS}ms` }}
                aria-hidden="true"
              />
              <span className="tour-num">{String(i + 1).padStart(2, "0")}</span>
              <span className="tour-short">{s.short}</span>
            </button>
          </li>
        ))}
      </ol>

      <div className="tour-note">
        <div>
          <b>{step.title}</b>
          <p>{step.text}</p>
        </div>
        {!reduced && (
          <button type="button" className="tour-play" onClick={() => setStopped((v) => !v)}>
            {stopped ? "Play" : "Pause"}
          </button>
        )}
      </div>
    </div>
  );
}
