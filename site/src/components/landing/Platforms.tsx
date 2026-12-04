import { siApple, siLinux } from "simple-icons";

/** Plain four-pane window glyph; simple-icons carries no Windows mark. */
const WINDOWS_PATH = "M2.5 2.5h9v9h-9zM12.5 2.5h9v9h-9zM2.5 12.5h9v9h-9zM12.5 12.5h9v9h-9z";

const PLATFORMS = [
  { name: "macOS", path: siApple.path },
  { name: "Windows", path: WINDOWS_PATH },
  { name: "Linux", path: siLinux.path },
];

/** "Runs on macOS, Windows, and Linux", with each mark beside its name. */
export function Platforms() {
  return (
    <div className="platforms">
      <span className="platforms-lead" id="platforms-lead">
        Runs on
      </span>
      <ul aria-labelledby="platforms-lead">
        {PLATFORMS.map((p) => (
          <li key={p.name}>
            <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
              <path d={p.path} />
            </svg>
            {p.name}
          </li>
        ))}
      </ul>
    </div>
  );
}
