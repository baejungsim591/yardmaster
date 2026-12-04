import { useState } from "react";
import { HERO } from "../../content";
import { Frame } from "../ui";

type Win = "now" | "reclaim";

/**
 * The hero's stack of real app windows: the main window on Now and on Reclaim, and
 * the tray popover at the top right, always on top. Reclaim starts in front; pointing
 * at a window (or picking it below the stack) brings it forward. Every frame sets its
 * own aspect ratio and the capture fills it (`object-fit: cover`), so new captures
 * replace these by file name only. Geometry lives in landing.css (`.comp`).
 */
export function Composite() {
  const c = HERO.composite;
  const [front, setFront] = useState<Win>("reclaim");
  // Windows keep their places and only change order, so the window under the
  // pointer stays under it (moving them would make the one behind jump forward).
  const win = (w: Win) => `comp-win comp-${w}${w === front ? " is-front" : ""}`;

  return (
    <div className="comp-wrap">
      <div className="comp" role="group" aria-label={c.label}>
        <div className={win("now")} onMouseEnter={() => setFront("now")}>
          <Frame shot="now" eager alt={c.now} />
        </div>
        <div className={win("reclaim")} onMouseEnter={() => setFront("reclaim")}>
          <Frame shot="reclaim" eager alt={c.reclaim} />
        </div>
        <Frame className="comp-pop" shot="pop-now" eager alt={c.popover} />
      </div>
      <div className="comp-pick" role="group" aria-label="Bring a window forward">
        {(["reclaim", "now"] as const).map((w) => (
          <button key={w} type="button" aria-pressed={w === front} onClick={() => setFront(w)}>
            {c.names[w]}
          </button>
        ))}
        <span className="comp-hint">or point at a window</span>
      </div>
    </div>
  );
}
