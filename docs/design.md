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
| `panel` | warm paper over blur | cool graphite over blur | popover surface; alpha = `--panel-alpha` (setting, 70–100 %, default 95) |
| `surface` | warm paper | cool graphite | opaque twin of `panel` for the main window |
| `ink` / `ink-2` / `ink-3` | 20 % / 40 % / 50 % lightness | 96 % / 78 % / 66 % | text hierarchy; `ink-3` on `panel` stays ≥ 4.5:1 |
| `line`, `wash`, `wash-2`, `field`, `tile`, `raised` | black at 4.5–9 %, white 92 % | white at 5.5–10 %, white 16 % | separators, hover, inputs, glyph tiles, selected segment |
| `accent` | `oklch(66% c h)` | `oklch(80% 0.9c h)` | selection wash, focus ring, pin, LAN badge, brand mark |
| `accent-ink` | `oklch(42% …)` | `oklch(87% …)` | accent text on washes |
| `danger` | red | red | Stop, refusals |
| `live`, `db`, `docker` | green, violet, blue | same | the 6 px category dot only |
| `bar`, `bar-2` | solid greys | solid greys | the menu-bar mock in Settings only |

One accent. Its hue and chroma come from `--accent-h` / `--accent-c`, chosen by
`data-accent` on `<html>`: amber (default, the link LED on a network port, doubles as
"attention"), blue, green, violet, rose, teal, graphite (chroma 0). Lightness stays per
scheme so every preset keeps the same contrast. Anything stale (orphan, user-hidden) is
a *ghost*: lower-contrast text, a moon glyph, muted tile. Never a colour.

Scheme: `data-theme` is `light` or `dark`; the app resolves "system" with `matchMedia`
so the stylesheet has one dark block. All four attributes and `--panel-alpha` are set by
`hooks/useAppearance.ts` from `AppSettings`; nothing else touches `<html>`.

Type: `--font-sans` is the system stack (SF Pro on macOS, Segoe UI Variable on
Windows). `--font-mono` is Geist Mono (OFL 1.1, bundled via `@fontsource-variable`)
for ports, pids, memory, paths, and keys, always with tabular figures (`.tnum`). Sizes
are tokens (`text-port` … `text-badge`) multiplied by `--text-scale` (`data-text`:
small 0.92, medium 1, large 1.1); title and port weights are `font-title` /
`font-port` (`data-weight`: light 400/500, regular 500/600, bold 600/700). Components
never use a literal pixel size.

| Role | Token | Default | Notes |
|---|---|---|---|
| Port | `text-port` `font-port` mono | 15 / 600 | tracking −0.02em |
| Title | `text-title` `font-title` | 13 / 500 | tracking −0.01em, truncates, keeps ≥38 % of the row |
| Body (inputs, setting labels) | `text-body` | 12.5 | |
| UI (buttons, `dt`, menu items, section labels) | `text-ui` | 12 | section labels small-caps, +0.06em |
| Meta | `text-meta` | 12 | `ink-3`; `runtime · framework · ⎇ branch · uptime` |
| Fine print, small buttons | `text-fine` | 11.5 | |
| Badge, kbd | `text-badge` | 11 | |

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
- **Detail**: hairline `dl`; inline label editor; three compact action lines (Open · URL ·
  LAN URL · Port; folder → Finder/Explorer and every installed editor and terminal, each
  with its real app icon when the OS exposes one; explain → Copy prompt · Ask
  ‹assistant› · Search); a plain-language safety sentence computed in Rust
  (`view::safety`) beside the Stop button; Stop confirm → result → optional Force.
- **Footer**: counts · live dot / "3 s ago" / transient flash · Stop all (⌘⇧K, with
  inline confirm) · Quit.
- **Settings**: four tabs in a `Segmented` control. *General*: shortcut, notifications,
  list, launch at login, assistant and search engine for "what is this". *Appearance*:
  theme, accent `Swatches`, opacity `Slider` (live preview while dragging, saved on
  release), text size and weight, window width and height `Stepper`s with a reset.
  *Menu bar*: a mock menu-bar strip that mirrors the real glyph, icon shape, what the
  count means, pulse, attention dot. *Keys*: `Kbd` grid, filter commands, config path.
  Every row is a `Field` (label + hint left, control right); `Switch` is 26×16 with a
  10 px travel.
- **Agents section** (Now, popover and window): small-caps "Agents" label with an
  accent "1 waiting" readout; rows reuse the port row rhythm: `AgentTile` (simple-icons
  brand mark, CC0, or a prompt glyph) · title · status · meta line (`agent · project ·
  5 processes · 520 MB`) · mono ports right. Status: *waiting* is the one accent badge
  ("Waiting for you"), *working* a shimmering ink dot with the word, *idle* plain `ink-3`
  text with "for 18 minutes", *unknown* shows nothing. A row expands into folder,
  where it runs, pid and child names, detached trees, session id, and an "End session"
  action (or "Runs inside Claude Desktop; end it there."). When agents are listed the
  port list gets its "Listening" label.
- **Left behind** (below Agents): small-caps label with a `2 left behind · 210 MB`
  readout; rows use a muted `AgentTile`, the redacted command in mono `ink-2`, the state
  in `ink-3` text (never a badge), and the usual meta line and ports. A row expands into
  one explaining sentence, folder, pid, and Stop. "Stop all N" (small danger button)
  appears only for two or more sweepable rows.
- **Stop flow** (`StopFlow`, shared by End session, Stop, Stop all): danger button →
  wash strip with the consequence in one sentence, Cancel, and the same danger action →
  "Stopping…" → a `live` check line, or an `accent-ink` sentence with Leave it / Force
  stop when something ignored SIGTERM. Force is never the first action.
- **Main window**: opaque `surface` (the `panel` colour without alpha, because the
  window is not transparent), a 188 px sidebar on `wash` with nav items (icon · label ·
  mono readout: port count, total size, session count; active = accent wash, no bar),
  and the view on the right. Views start with `ViewHeader` (title in `text-port`, one
  line of context in `text-meta`, actions right). Reclaim rows: label and folder line ·
  a 6 px bar in `accent/70` on `wash-2` · mono size · session count. History rows: a
  column grid (session · agent · active · turns · tokens · size) with title, `neutral`
  tags (`+15 subagents`, `archived`), and a meta line; a row expands into a hairline
  term list (asked, id, resume, folder, version, activity, on disk, export) with Copy
  buttons for the id and the resume command. A title taken from the first prompt uses
  `ink-2`; untitled sessions use `ink-3`, never a colour. A content match adds
  "· N matches" to the meta line and up to two snippet lines (`ink-3` speaker, `ink-2`
  text, the match as a `mark` on `accent/25` in `ink`). Export is a `tint` "Save as
  Markdown" with "to Downloads, secrets masked." in `ink-3` and a ghost "Save
  unmasked"; the result is a flash in the header subtitle.
- **Clean up** (top of Reclaim): one line of controls, a what `Segmented` (Sessions ·
  Leftovers · Worktrees · All, default Sessions) · "not used for" · age
  `Segmented` (1 w · 30 d · 90 d · 6 mo · 1 y, default 30 d) · agent `Segmented` ·
  `tint` Review button right. Review shows a wash card: the summary sentence in `ink`,
  what stays and why in `ink-3`, a scrolling list of the largest items (title or
  `ink-3` untitled, a detail line from Rust such as "Codex · temporary clone" or
  "Claude Code · worktree · app", active, mono size, "and N more"), then "Restore
  any time from the archive below", Cancel, and an `accent` "Move 1.2 GB to the
  archive" (accent, not danger: nothing is lost yet). Changing a control drops the
  preview instead of running a stale one. The result is a `live` check line, or
  `accent-ink` when part of it failed.
- **Archive** (below the sizes): small-caps label with the total and a small danger
  "Empty archive"; one row per batch ("2 sessions and 1 worktree" · "archived 3 days ago · agents ·
  projects" · mono size · Restore · Delete). Delete and Empty open a wash confirm strip
  whose sentence says it cannot be undone, with Cancel focused and the danger action
  second. Only these two controls delete for good. A fine `ink-3` line names the
  archive folder.
- **Usage**: a controls line under the header (period `Segmented` Today · 7 d · 30 d ·
  All, default 7 d · agent `Segmented`). The total in mono `text-port` with the Rust
  summary in `ink-3`, beside the split (input, output, cache reads, cache writes) as
  fine `ink-3` terms over mono `ink-2` values. Codex limits in a wash card: title, "As
  of …" in `ink-3`, one row per window (label · 6 px `accent/70` meter · mono "43%
  used" · reset text); a window that reset since the snapshot greys its meter to
  `ink-3/40` and strikes the number through, and a stale snapshot adds one fine line.
  Bars in `accent/55`, today (or this month) in `accent`, a mono value over each bar
  when there are 12 or fewer, else only every fifth date under the axis, ending today;
  no gridlines, the hover title carries the exact numbers. Agents, projects, models,
  and largest sessions reuse the Reclaim row (label and second line · bar · mono value
  · note). The previous numbers dim to 60 % while another period loads.
- **States**: skeleton rows while the first scan runs; composed empty state; notices
  for errors and unsaved config.

## Icons

Hand-drawn 16 px set, 1.5 px strokes, round joins (`icons.tsx`); the settings glyph is
a real eight-tooth cog, not a sun. Runtime glyphs come from `simple-icons` and are
matched first by framework label, then by process name; unknown runtimes get a terminal
prompt. Opener icons (`OpenerIcon`) prefer the app's own icon read by Rust, then a
`simple-icons` brand glyph, then the generic editor or terminal mark.

## Brand mark

Amber power ring with a bone-white stem on graphite (`app/src-tauri/icons`, source
SVG in `notes/`). The menu-bar glyph is not an asset: `glyph.rs` rasterises the same
ring (or a dot) at 36 px with an alpha channel only, so macOS tints it as a template
image, adds a badge with a moat when something needs attention, and fades it for the
pulse. Windows and Linux get the same shape in amber. Expect a redraw when the final
name lands.
