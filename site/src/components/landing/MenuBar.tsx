import { useId, useState } from "react";
import { INTERFACES } from "../../content";
import { Mark, ThemedShot, useTabKeys } from "../ui";

type TabId = (typeof INTERFACES.app.tabs)[number]["id"];

/**
 * Where each tab sits in the popover capture (`pop-<id>`, 400×780 CSS px), as a
 * percentage of its width. Clicking there switches the capture, as clicking the real
 * tab would. Rerun `pnpm shots landing` and check these if the popover's tab bar moves.
 */
const HOTSPOTS: Record<TabId, [left: number, right: number]> = {
  now: [2, 11],
  limits: [12, 23.5],
  sessions: [24.5, 44],
  ports: [45, 58.5],
  tokens: [59.5, 73],
  disk: [74, 84],
};

/**
 * The tray popover hanging from a macOS-style menu bar, switchable between its tabs:
 * by the list beside it or by clicking the tabs inside the capture. Every tab's
 * capture is in the page from the start (stacked, only one shown), so switching
 * never waits on a download.
 */
export function MenuBar() {
  const { menubar: m, tabs } = INTERFACES.app;
  const id = useId();
  const [active, setActive] = useState(0);
  const { refs, onKey } = useTabKeys(tabs.length, setActive, true);
  const tab = tabs[active];

  return (
    <div className="mb" role="group" aria-label={m.label}>
      <div className="mb-bar" aria-hidden="true">
        <span className="mb-menus">
          <span>File</span>
          <span>Edit</span>
          <span>View</span>
          <span>Window</span>
          <span>Help</span>
        </span>
        <span className="mb-status">
          <span className="mb-item" title={m.icon}>
            <Mark size={16} accent={false} />
            <span>3</span>
          </span>
          <span className="mb-clock">{m.clock}</span>
        </span>
      </div>

      <div className="mb-desk">
        <div className="mb-side">
          <div className="mb-tabs" role="tablist" aria-orientation="vertical" aria-label="Popover tabs">
            {tabs.map((t, i) => {
              const on = i === active;
              return (
                <button
                  key={t.id}
                  ref={(el) => {
                    refs.current[i] = el;
                  }}
                  type="button"
                  role="tab"
                  id={`${id}-t-${t.id}`}
                  aria-controls={`${id}-panel`}
                  aria-selected={on}
                  tabIndex={on ? 0 : -1}
                  onClick={() => setActive(i)}
                  onKeyDown={(e) => onKey(e, i)}
                >
                  <span className="mb-name">{t.name}</span>
                  <span className="mb-note">{t.note}</span>
                </button>
              );
            })}
          </div>
          <p className="mb-hint">{m.hint}</p>
        </div>

        <div className="mb-pop" role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-t-${tab.id}`}>
          <div className="frame mb-frame">
            {tabs.map((t, i) => (
              <div key={t.id} className={i === active ? "mb-shot is-on" : "mb-shot"} aria-hidden={i !== active}>
                <ThemedShot name={`pop-${t.id}`} alt={t.alt} />
              </div>
            ))}
            {/* The capture's own tab bar: the list beside it is the accessible way in. */}
            {tabs.map((t, i) => {
              const [l, r] = HOTSPOTS[t.id];
              return (
                <button
                  key={t.id}
                  type="button"
                  className="mb-hot"
                  style={{ left: `${l}%`, width: `${r - l}%` }}
                  tabIndex={-1}
                  aria-hidden="true"
                  onClick={() => setActive(i)}
                />
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
