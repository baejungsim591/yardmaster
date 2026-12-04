import { H2, Lede, Reveal, Section } from "../components/ui";

interface Item {
  title: string;
  body: string;
}

interface Group {
  status: string;
  tone: "done" | "later";
  items: Item[];
}

const GROUPS: Group[] = [
  {
    status: "Shipped",
    tone: "done",
    items: [
      { title: "Now", body: "Live sessions, their footprint, and what ended sessions left behind." },
      { title: "Reclaim", body: "Package caches, Xcode, Android, models, build output, and agent data. Preview, Trash, Put back, growth chart, optional auto clean." },
      { title: "History", body: "Cross-agent session browser, full-text search, Markdown export, resume." },
      { title: "Usage", body: "Tokens per day, agent, project, model, session. Codex plan limits and alerts." },
      {
        title: "Config",
        body: "Skills, MCP servers, rules files, hooks, and permissions across every tool. Copy a server or share a skill through each agent's own command.",
      },
      {
        title: "Hygiene",
        body: "Credentials left in transcripts and configs, masked. Per-session audit of commands run and files written.",
      },
      {
        title: "MCP health check",
        body: "Start a server once on your click and see whether it answers, which tools it offers, or why it fails.",
      },
      {
        title: "Install skills",
        body: "Add a skill from GitHub by its owner/repo name, after a preview of SKILL.md and every file. Nothing runs.",
      },
      {
        title: "Edit rules",
        body: "Edit CLAUDE.md, AGENTS.md, and GEMINI.md in one place and fix drift in a click, with a diff and a backup first.",
      },
    ],
  },
  {
    status: "Later, opt in",
    tone: "later",
    items: [
      {
        title: "Ask your history",
        body: "Plain-language questions across every session: which one changed the auth middleware, and what did it decide?",
      },
      {
        title: "Session summaries",
        body: "One paragraph for a three-hour transcript, written with your own API key or a local model.",
      },
      {
        title: "Explain this process",
        body: "What an unknown listener is, who started it, and whether stopping it is safe, in a sentence.",
      },
    ],
  },
];

const TONES = {
  done: "text-ink",
  later: "text-accent-ink",
};

export function Roadmap() {
  return (
    <Section id="roadmap" className="border-t border-line py-20 lg:py-28">
      <Reveal>
        <H2>What ships next.</H2>
        <Lede className="mt-4">
          The model-backed features stay off by default. Your transcripts never leave the
          machine unless you point them at a provider yourself.
        </Lede>
      </Reveal>

      <div className="mt-14 flex flex-col gap-12">
        {GROUPS.map((g, gi) => (
          <Reveal key={g.status} delay={gi * 0.05} className="grid grid-cols-1 gap-6 md:grid-cols-12">
            <h3 className={`text-[17px] font-medium md:col-span-3 ${TONES[g.tone]}`}>{g.status}</h3>
            <ul className="grid grid-cols-1 gap-x-10 gap-y-7 sm:grid-cols-2 md:col-span-9">
              {g.items.map((it) => (
                <li key={it.title}>
                  <p className="text-[16px] font-medium">{it.title}</p>
                  <p className="mt-1 text-[15px] leading-relaxed text-ink-2">{it.body}</p>
                </li>
              ))}
            </ul>
          </Reveal>
        ))}
      </div>
    </Section>
  );
}
