import { HERO } from "../../content";
import { Frame, Mark } from "../ui";

/**
 * The hero's stack of real app windows: Reclaim behind, the main window on Now in
 * front, and the tray popover hanging from a drawn menu-bar strip. Every frame sets
 * its own aspect ratio and the capture fills it (`object-fit: cover`), so new
 * captures replace these by file name only. Geometry lives in landing.css (`.comp`).
 */
export function Composite() {
  const c = HERO.composite;
  return (
    <div className="comp" role="group" aria-label={c.label}>
      <div className="menubar" aria-hidden="true">
        <span className="menubar-item">
          <Mark size={15} accent={false} />
        </span>
      </div>
      <Frame className="comp-reclaim" shot="reclaim" eager alt={c.reclaim} />
      <Frame className="comp-now" shot="now" eager alt={c.now} />
      <Frame className="comp-pop" shot="popover" eager alt={c.popover} />
    </div>
  );
}
