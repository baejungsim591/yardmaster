# Design system

How the tray app looks and why. Tokens live in `app/src/styles.css`; primitives in
`app/src/components/ui.tsx`; icons in `app/src/components/icons.tsx`.

## Stance

A calm instrument panel for localhost. The popover respects its platform (system font,
translucent surface, hairline separators) and earns its own identity through three
things: tabular monospace numerals with character, a runtime glyph tile on every row,
and colour used as *signal*, not decoration. Quiet by default; loud only when something
needs a decision (a server reachable from the LAN, a process that survived SIGTERM, a
refusal).

Not: dashboards, gradients, mascots, badge rainbows.

## Tokens

| Token | Light | Dark | Use |
|---|---|---|---|
| `panel` | warm paper, 94 % over blur | cool graphite, 92 % over blur | popover surface |
| `ink` / `ink-2` / `ink-3` | 22 % / 48 % / 62 % lightness | 95 % / 66 % / 50 % | text hierarchy |
| `line`, `wash`, `wash-2`, `field`, `tile` | black at 4–9 % | white at 5–9 % | separators, hover, inputs, glyph tiles |
| `accent` | amber `oklch(68% 0.17 60)` | amber `oklch(80% 0.15 72)` | selection wash, focus ring, pin, LAN badge, brand mark |
| `accent-ink` | darker amber | lighter amber | amber text on washes |
| `danger` | red | red | Stop, refusals |
| `live`, `db`, `docker` | green, violet, blue | same | the 6 px category dot only |

One accent. Amber reads as the link LED on a network port and doubles as "attention".
Anything stale (orphan, user-hidden) is a *ghost*: lower-contrast text, a moon glyph,
muted tile. Never a colour.

Type: `--font-sans` is the system stack (SF Pro on macOS, Segoe UI Variable on
Windows). `--font-mono` is Geist Mono (OFL 1.1, bundled via `@fontsource-variable`)
for ports, pids, memory, paths, and keys, always with tabular figures (`.tnum`).

| Role | Size / weight | Notes |
|---|---|---|
| Port | 15 / 600 mono | tracking −0.02em |
| Title | 13 / 500 | tracking −0.01em, truncates, keeps ≥38 % of the row |
| Meta | 11.5 / 400 | `ink-3`; `runtime · framework · ⎇ branch · uptime` |
| Section label, `dt` | 12 / 600 small-caps | tracking +0.06em, `ink-3` |
| Detail values | 11.5 (mono 11) | |
| Button | 12 / 500 (sm: 11.5) | |

Radius: panel 12, row 8, control 6, badge 4. Badges are square-ish; no pills. Motion:
150 ms ease-out on hover and press (`scale 0.97`), 180 ms `rise` for revealed content,
nothing spring-loaded; `prefers-reduced-motion` turns it all off.

## Components

- **Panel**: translucent surface, 1 px inner border, tinted shadow, 8 px transparent
  inset above for the arrow. The arrow x arrives from Rust (`window://anchor`) and is
  hidden when the popover was not opened from the tray icon.
- **Header**: brand mark (amber power glyph) + name + mono count; eye / rescan / pin /
  gear icon buttons; search field with `⌘F` hint. The field also takes commands:
  `kill 3000`, `open 5173`, `copy 8080`, `pin 3000`, `hide 5000`.
- **Row**: `RuntimeTile` (simple-icons glyph, CC0, monochrome) · port · category dot ·
  title · badges (agent, LAN) · meta · memory · pin star on hover. Selected = amber wash
  and a 2 px left bar. Right-click opens the context menu with the same actions as the
  detail panel (`lib/actions.tsx` is the single source).
- **Detail**: hairline `dl`; inline label editor; two compact action lines (Open · URL ·
  LAN URL · Port; folder → Finder/Explorer and every installed editor and terminal); a
  plain-language safety sentence computed in Rust (`view::safety`) beside the Stop
  button; Stop confirm → result → optional Force.
- **Footer**: counts · live dot / "3 s ago" / transient flash · Stop all (⌘⇧K, with
  inline confirm) · Quit.
- **Settings**: sections with small-caps titles, `Switch` (26×16, 10 px travel), `Kbd`
  grid for shortcuts, config path.
- **States**: skeleton rows while the first scan runs; composed empty state; notices
  for errors and unsaved config.

## Icons

Hand-drawn 16 px set, 1.5 px strokes, round joins (`icons.tsx`). Runtime glyphs come
from `simple-icons` and are matched first by framework label, then by process name;
unknown runtimes get a terminal prompt.

## Brand mark

Amber power ring with a bone-white stem on graphite (`app/src-tauri/icons`, source
SVG in `notes/`). The tray glyph is the same shape as a black template image so macOS
tints it. Expect a redraw when the final name lands.
