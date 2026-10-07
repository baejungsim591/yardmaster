# yardmaster.dev

The landing page. A static Vite + React + Tailwind v4 build, deployed to Cloudflare
Pages from `dist/`. Captures of the real app come from `scripts/shots.mjs`, which runs
the app's browser-only dev mode (fixture data, no Tauri) through headless Chrome.

## Develop

```bash
pnpm install
pnpm dev          # http://localhost:5180
pnpm typecheck
pnpm build        # dist/
```

## Refresh the captures

The images in `public/shots/` are the app's own UI, light and dark, at 2x. When the
app's look changes:

```bash
pnpm --dir ../app dev        # in one terminal, serves the UI with fixture data on :1420
pnpm shots                   # in another; needs Google Chrome, or CHROME=/path/to/chrome
```

## Deploy (Cloudflare Pages)

Connect the repository and use:

| Setting | Value |
|---|---|
| Root directory | `site` |
| Build command | `pnpm build` |
| Build output directory | `dist` |
| Node version | from `.node-version` (22) |

`public/_headers` sets long cache lifetimes for hashed assets and the captures. No
functions, no environment variables, no analytics.

## Dependencies

| Package | Why | License |
|---|---|---|
| `motion` | word-by-word hero, scroll-flattening capture, reveals, nav condense | MIT |
| `@phosphor-icons/react` | the eight interface icons | MIT |
| `@fontsource-variable/geist`, `-geist-mono` | self-hosted Geist, same mono the app uses | MIT (fonts OFL 1.1) |
| `simple-icons` | brand marks in the "works with" row, same source as the app | CC0 |
