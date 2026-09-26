import * as si from "simple-icons";

/*
  Icon set: 16px, 1.5px strokes, round joins, hand-drawn so every glyph shares one
  weight. Runtime glyphs come from simple-icons (CC0) and are rendered monochrome.
*/

const stroke = {
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.5,
  strokeLinecap: "round",
  strokeLinejoin: "round",
} as const;

function Svg({ children, size = 16 }: { children: React.ReactNode; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" {...stroke} aria-hidden>
      {children}
    </svg>
  );
}

export const Icon = {
  Eye: ({ off = false }: { off?: boolean }) => (
    <Svg>
      <path d="M1.5 8s2.3-4 6.5-4 6.5 4 6.5 4-2.3 4-6.5 4S1.5 8 1.5 8Z" />
      <circle cx="8" cy="8" r="2" />
      {off && <path d="M3 3l10 10" />}
    </Svg>
  ),
  Refresh: () => (
    <Svg>
      <path d="M13.2 8a5.2 5.2 0 1 1-1.5-3.7" />
      <path d="M13.2 2.8v3h-3" />
    </Svg>
  ),
  Pin: () => (
    <Svg>
      <path d="M6 2.5h4l-.6 4 2.1 2V10H4.5V8.5l2.1-2L6 2.5Z" />
      <path d="M8 10v3.5" />
    </Svg>
  ),
  Gear: () => (
    <Svg>
      <circle cx="8" cy="8" r="2" />
      <path d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1" />
    </Svg>
  ),
  Search: () => (
    <Svg>
      <circle cx="7" cy="7" r="4.2" />
      <path d="M10.2 10.2 13.5 13.5" />
    </Svg>
  ),
  Chevron: ({ open = false }: { open?: boolean }) => (
    <Svg>
      <path d={open ? "M4 6l4 4 4-4" : "M6 4l4 4-4 4"} />
    </Svg>
  ),
  Star: ({ filled = false }: { filled?: boolean }) => (
    <svg
      width="14"
      height="14"
      viewBox="0 0 16 16"
      {...stroke}
      fill={filled ? "currentColor" : "none"}
      aria-hidden
    >
      <path d="M8 1.8l1.9 3.9 4.3.6-3.1 3 .7 4.3L8 11.6l-3.8 2 .7-4.3-3.1-3 4.3-.6L8 1.8Z" />
    </svg>
  ),
  Moon: () => (
    <Svg>
      <path d="M13 9.6A5.5 5.5 0 0 1 6.4 3a5.5 5.5 0 1 0 6.6 6.6Z" />
    </Svg>
  ),
  Globe: () => (
    <Svg>
      <circle cx="8" cy="8" r="6" />
      <path d="M2 8h12M8 2c2 2.2 2 9.8 0 12M8 2C6 4.2 6 11.8 8 14" />
    </Svg>
  ),
  External: () => (
    <Svg>
      <path d="M6.5 3.5H3.5v9h9V9.5" />
      <path d="M9 3h4v4M13 3 7.5 8.5" />
    </Svg>
  ),
  Copy: () => (
    <Svg>
      <rect x="5.5" y="5.5" width="8" height="8" rx="1.5" />
      <path d="M10.5 5.5v-2a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2" />
    </Svg>
  ),
  Folder: () => (
    <Svg>
      <path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.5h4.5A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7Z" />
    </Svg>
  ),
  Terminal: () => (
    <Svg>
      <rect x="2" y="3" width="12" height="10" rx="1.5" />
      <path d="M5 6.5 7 8l-2 1.5M8.5 9.5h3" />
    </Svg>
  ),
  Code: () => (
    <Svg>
      <path d="M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5M9 3 7 13" />
    </Svg>
  ),
  Stop: () => (
    <Svg>
      <rect x="3.5" y="3.5" width="9" height="9" rx="2" />
    </Svg>
  ),
  Bolt: () => (
    <Svg>
      <path d="M9 1.5 3.5 9h4L7 14.5 12.5 7h-4L9 1.5Z" />
    </Svg>
  ),
  Close: () => (
    <Svg>
      <path d="M4 4l8 8M12 4l-8 8" />
    </Svg>
  ),
  Check: () => (
    <Svg>
      <path d="M3 8.5 6.5 12 13 4.5" />
    </Svg>
  ),
  Tag: () => (
    <Svg>
      <path d="M2.5 8.5V3.5a1 1 0 0 1 1-1h5l5 5-5.5 5.5-5.5-4.5Z" />
      <circle cx="6" cy="6" r="1" />
    </Svg>
  ),
  Power: () => (
    <Svg>
      <path d="M8 2v5" />
      <path d="M4.6 4.9a5 5 0 1 0 6.8 0" />
    </Svg>
  ),
  Sparkle: () => (
    <Svg>
      <path d="M8 2.5 9.3 6.7 13.5 8 9.3 9.3 8 13.5 6.7 9.3 2.5 8l4.2-1.3L8 2.5Z" />
    </Svg>
  ),
};

/* --- runtime glyph -------------------------------------------------------------- */

interface Glyph {
  path: string;
  title: string;
}

const byFramework: Record<string, Glyph> = {
  "Next.js": si.siNextdotjs,
  Nuxt: si.siNuxt,
  Remix: si.siRemix,
  Astro: si.siAstro,
  SvelteKit: si.siSvelte,
  Angular: si.siAngular,
  Vite: si.siVite,
  Expo: si.siExpo,
  Storybook: si.siStorybook,
  Express: si.siExpress,
  Fastify: si.siFastify,
  NestJS: si.siNestjs,
  Hono: si.siHono,
  Electron: si.siElectron,
  Django: si.siDjango,
  FastAPI: si.siFastapi,
  Flask: si.siFlask,
  Rails: si.siRubyonrails,
  Laravel: si.siLaravel,
  Symfony: si.siSymfony,
  Phoenix: si.siPhoenixframework,
  "Spring Boot": si.siSpring,
  "ASP.NET Core": si.siDotnet,
  Gin: si.siGin,
};

const byProcess: Array<[RegExp, Glyph]> = [
  [/^node/i, si.siNodedotjs],
  [/^bun/i, si.siBun],
  [/^deno/i, si.siDeno],
  [/^python/i, si.siPython],
  [/^ruby/i, si.siRuby],
  [/^php/i, si.siPhp],
  [/^java$|^java\b/i, si.siOpenjdk],
  [/^(go|gopls)$/i, si.siGo],
  [/^(cargo|rustc)/i, si.siRust],
  [/^(postgres|pg_)/i, si.siPostgresql],
  [/^(mysqld|mariadbd)/i, si.siMysql],
  [/^redis/i, si.siRedis],
  [/^mongod/i, si.siMongodb],
  [/^nginx/i, si.siNginx],
  [/^caddy/i, si.siCaddy],
  [/^ollama/i, si.siOllama],
  [/docker|com\.docker/i, si.siDocker],
  [/^dotnet/i, si.siDotnet],
  [/^(mix|beam|erl)/i, si.siElixir],
];

function findGlyph(process: string, framework: string | null): Glyph | null {
  if (framework) {
    const key = framework.replace(/\s+\d+$/, "");
    const hit = byFramework[key];
    if (hit) return hit;
  }
  for (const [re, glyph] of byProcess) {
    if (re.test(process)) return glyph;
  }
  return null;
}

/** 24px tile with the runtime or framework mark; falls back to a terminal prompt. */
export function RuntimeTile({
  process,
  framework,
  muted = false,
}: {
  process: string;
  framework: string | null;
  muted?: boolean;
}) {
  const glyph = findGlyph(process, framework);
  return (
    <span
      className={`grid h-6 w-6 shrink-0 place-items-center rounded-control bg-tile ${
        muted ? "text-ink-3" : "text-ink-2"
      }`}
      title={glyph?.title ?? process}
      aria-hidden
    >
      {glyph ? (
        <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor">
          <path d={glyph.path} />
        </svg>
      ) : (
        <svg width="13" height="13" viewBox="0 0 16 16" {...stroke}>
          <path d="M3 4.5 6.5 8 3 11.5M8 11.5h5" />
        </svg>
      )}
    </span>
  );
}
