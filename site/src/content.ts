// Every sentence on the landing page lives here, so a copy fix is one file. Inline
// `backticks` render as code (see `Rich` in components/ui.tsx). Facts come from
// README.md and the docs pages under src/content/docs/docs/; never claim beyond them.

export const GITHUB = "https://github.com/bartan34/yardmaster";

export const LINKS = {
  docs: "/docs/",
  github: GITHUB,
  changelog: `${GITHUB}/blob/main/CHANGELOG.md`,
  releases: `${GITHUB}/releases`,
  download: `${GITHUB}/releases/latest`,
  install: "/docs/getting-started/install/",
  mcpDocs: "/docs/reference/mcp/",
  safety: "/docs/safety/",
  architecture: `${GITHUB}/blob/main/docs/architecture.md`,
  contributing: `${GITHUB}/blob/main/CONTRIBUTING.md`,
  goodFirstIssues: `${GITHUB}/labels/good%20first%20issue`,
  discussions: `${GITHUB}/discussions`,
  security: `${GITHUB}/security/policy`,
  license: `${GITHUB}/blob/main/LICENSE`,
  editThisPage: `${GITHUB}/edit/main/site/src/content.ts`,
  docsSource: `${GITHUB}/tree/main/site/src/content/docs/docs`,
} as const;

/* ---------- hero ---------- */

export const HERO = {
  kicker: "Open source · Pre-release",
  titleStart: "Mission control for the AI coding agents",
  titleEnd: "on your machine.",
  lede: "Yardmaster shows which AI coding agents are running, which one is waiting for you, and the ports, tokens, and disk each of them uses.",
  facts: ["MIT", "No telemetry", "No account", "Cleans into the Trash"],
  composite: {
    label: "The Yardmaster app: the Now window, the Reclaim window behind it, and the tray popover under the menu-bar icon.",
    now: "The main window on Now: three agent sessions, one waiting for you, two processes left behind, and the ports they listen on.",
    reclaim: "The Reclaim window: disk used by agent data, per agent and per project.",
    popover: "The tray popover: the same agent sessions, processes left behind, and listening ports in a small panel.",
  },
};

/* ---------- install ---------- */

export type InstallId = "brew" | "app" | "cargo" | "releases";

export interface InstallOption {
  id: InstallId;
  label: string;
  /** What Copy puts on the clipboard. Absent for Releases, which is a link. */
  command?: string;
}

export const INSTALL: InstallOption[] = [
  { id: "brew", label: "Homebrew", command: "brew install bartan34/tap/yardmaster" },
  { id: "app", label: "App", command: "brew install --cask bartan34/tap/yardmaster-app" },
  {
    id: "cargo",
    label: "Cargo",
    command: "cargo install --git https://github.com/bartan34/yardmaster yardmaster-cli yardmaster-mcp",
  },
  { id: "releases", label: "Releases" },
];

export const RELEASES_NOTE = "Unsigned for now";

/* ---------- works with ---------- */

export const WORKS_WITH = {
  title: "Reads the sessions of nine agents",
  body: "Copilot CLI, Aider, Windsurf, Zed, and other tools get their ports and processes attributed by name.",
};

/* ---------- do it yourself, or ask your agent ---------- */

export interface AgentPair {
  /** What you do yourself, in the app. */
  you: string;
  /** The same thing in a terminal. */
  cli: string;
  /** What you might type to your agent. */
  prompt: string;
  /** The MCP tools it calls. */
  tools: string[];
  note?: string;
}

export const ASK = {
  kicker: "Through the MCP server",
  title: "Do it yourself, or ask your agent.",
  lead: "Yardmaster ships an MCP server. The agent that left a server running or a key in a config file can look it up and help fix it, with the same facts and the same rules you get in the app.",
  youLabel: "You",
  youSub: "The app, or `yardmaster` in a terminal",
  agentLabel: "Your agent",
  agentSub: "Through `yardmaster-mcp`",
  pairs: [
    {
      you: "Now shows who holds each port: project, framework, branch, and the session that started it. Stop is graceful; force is a second click.",
      cli: "yardmaster whois 3000",
      prompt: "Port 3000 is taken. Who has it, and can you stop it if it's ours?",
      tools: ["whois", "kill_port"],
      note: "Graceful first. It refuses databases, editors, and servers another live agent session started.",
    },
    {
      you: "Now lists what ended sessions left running, with the ports and memory they hold.",
      cli: "yardmaster sweep",
      prompt: "Before you finish, stop anything you left running.",
      tools: ["my_footprint", "kill_port"],
    },
    {
      you: "Hygiene scans transcripts and config files for credentials agents left behind.",
      cli: "yardmaster hygiene",
      prompt: "Check the agent config files for leaked keys before I commit.",
      tools: ["check_secrets"],
      note: "A kind, a fingerprint, and a masked preview. Never the value.",
    },
    {
      you: "Usage shows each plan limit and when its window resets.",
      cli: "yardmaster limits",
      prompt: "How much of my Claude Code limit is left?",
      tools: ["get_limits"],
    },
  ] satisfies AgentPair[],
  connectLabel: "Connect it",
  connect: "claude mcp add yardmaster -- yardmaster-mcp",
  othersStart: "Codex, Gemini CLI, OpenCode, and others: see the",
  othersLink: "MCP docs",
  noWrites: "The server has no write tools. It cannot change config, install skills, or edit rules.",
};

/* ---------- features ---------- */

export interface Fact {
  term: string;
  text: string;
}

export interface AskLine {
  prompt: string;
  tools: string[];
  note?: string;
}

export type Figure =
  | { kind: "shot"; shot: string; alt: string; caption: string }
  | { kind: "pending"; title: string; detail: string; sample?: string; caption: string };

export interface Feature {
  id: string;
  name: string;
  kbd: string;
  question: string;
  lead: string;
  facts: Fact[];
  ask: AskLine;
  docs: { href: string; label: string };
  figure: Figure;
  /** Copy on the right, figure on the left. */
  flip?: boolean;
}

export const FEATURES: Feature[] = [
  {
    id: "now",
    name: "Now",
    kbd: "⌘1",
    question: "Which agent is waiting for me?",
    lead: "Every agent session on the machine in one list, marked working, waiting for you, or idle. Each row shows what that session holds: its project and worktree, its processes and memory, the ports it opened. When a session ends, whatever it left running shows up as left behind.",
    facts: [
      {
        term: "Sessions",
        text: "Live for Claude Code, Codex, Gemini CLI, OpenCode, Pi, Qwen Code, Kimi Code, and `cursor-agent`.",
      },
      {
        term: "Ports",
        text: "Each listening port with its project, framework, git branch, and the session that started it.",
      },
      { term: "Stop", text: "A session, a port, or every leftover. Graceful first; force only when you ask." },
    ],
    ask: { prompt: "Is the server on 5173 ours? Reuse it if it is.", tools: ["whois"] },
    docs: { href: "/docs/features/now/", label: "Docs: Now and ports" },
    figure: {
      kind: "shot",
      shot: "now",
      alt: "The Now window: three agent sessions, one marked Waiting for you, two processes left behind, and the listening ports with their projects.",
      caption: "Now, in the main window. The tray popover shows the same list.",
    },
  },
  {
    id: "usage",
    name: "Tokens and limits",
    kbd: "⌘4",
    question: "How much is left before I hit the limit?",
    lead: "Tokens per day, agent, project, model, and session, counted from the files each agent writes. Plan limits sit above them, with the time each window resets. Yardmaster counts tokens and never shows prices.",
    facts: [
      { term: "Tokens", text: "By day, agent, project, model, provider, or session, for today, 7 days, 30 days, or all." },
      {
        term: "Limits",
        text: "Claude Code, Codex, Cursor, and Gemini. Claude Code's are read with its own sign-in unless you choose Status line only; Cursor and Gemini stay off until you turn them on.",
      },
      { term: "Alerts", text: "A notification at 80 and 95 percent of a limit, with the percentage and nothing else." },
    ],
    ask: {
      prompt: "How many tokens did this project use this week?",
      tools: ["get_usage"],
    },
    docs: { href: "/docs/features/usage/", label: "Docs: Usage and limits" },
    figure: {
      kind: "shot",
      shot: "usage",
      alt: "The Usage view: a Codex plan limit card, tokens per day as bars, and lists by agent and project.",
      caption: "Usage for seven days, with a plan limit above the chart.",
    },
    flip: true,
  },
  {
    id: "reclaim",
    name: "Reclaim",
    kbd: "⌘2",
    question: "What is filling my disk, and can I get it back?",
    lead: "Package caches, Xcode data, Android tooling, toolchains, editor caches, local models, build output in the folders agents worked in, and the transcripts and worktrees they leave behind. Each is measured and marked safe to remove, review first, or clean up elsewhere.",
    facts: [
      {
        term: "Trash",
        text: "Files Yardmaster removes go to the system Trash, so you can put them back. Simulators and the pnpm store are cleaned by their own tool, after a preview.",
      },
      {
        term: "Refusals",
        text: "Nothing moves while its app runs, a process works inside it, or it was written in the last 10 minutes.",
      },
      { term: "Growth", text: "Size history per target, a map of the disk, and auto clean, which is off until you choose targets." },
    ],
    ask: {
      prompt: "What's filling my disk?",
      tools: ["disk_footprint"],
      note: "Read-only. Cleaning stays with you and is never available over MCP.",
    },
    docs: { href: "/docs/features/reclaim/", label: "Docs: Reclaim" },
    figure: {
      kind: "shot",
      shot: "reclaim",
      alt: "The Reclaim view: agent data by agent and by project, with sizes.",
      caption: "Reclaim. This capture is from an older build and will be replaced.",
    },
  },
  {
    id: "hygiene",
    name: "Hygiene",
    kbd: "⌘6",
    question: "Did an agent leave a key lying around?",
    lead: "Agents paste tokens into transcripts and write them into config files. Hygiene finds them and tells you where they are without showing them: the kind, the key name, a fingerprint, and a masked preview.",
    facts: [
      { term: "Scan", text: "Transcripts, tool output, edit snapshots, and config files. The value never leaves the scanner." },
      { term: "Schedule", text: "An optional scheduled scan that notifies you with a count, never with credential text." },
      {
        term: "Audit",
        text: "Per session: commands, files written, and flags for deletes, force pushes, and pipes to a shell.",
      },
    ],
    ask: {
      prompt: "What did that last session run, and was any of it risky?",
      tools: ["audit_session"],
    },
    docs: { href: "/docs/features/hygiene/", label: "Docs: Hygiene" },
    figure: {
      kind: "pending",
      title: "Screenshot coming: Hygiene",
      detail: "Secrets · Risks · Audit. A finding's preview reads like",
      sample: "export GH_TOKEN=***",
      caption: "Hygiene. Capture pending; the preview above is a sample.",
    },
    flip: true,
  },
  {
    id: "config",
    name: "Config",
    kbd: "⌘5",
    question: "What does each agent actually load?",
    lead: "MCP servers, skills, rule files, hooks, and permissions, agent by agent. See where Claude Code and Codex disagree, and bring them in line without hand-editing anyone's config.",
    facts: [
      {
        term: "MCP",
        text: "Start a server once to check it and list its tools. Copy it to other agents through each agent's own `mcp add`, after a dry run.",
      },
      { term: "Skills", text: "Install from GitHub after a preview of every file, share by symlink, update with a diff." },
      { term: "Rules", text: "Drift between CLAUDE.md, AGENTS.md, and GEMINI.md, fixed after a diff and a backup." },
    ],
    ask: {
      prompt: "Why does Codex ignore our AGENTS.md?",
      tools: ["check_rules", "doctor"],
      note: "Agents can diagnose with `doctor`, `check_rules`, and `check_skills`. They report the fix; the change happens in the app or the CLI.",
    },
    docs: { href: "/docs/features/config/", label: "Docs: Config" },
    figure: {
      kind: "pending",
      title: "Screenshot coming: Config",
      detail: "Overview · Budget · MCP · Skills · Rules · Hooks · Permissions",
      caption: "Config. Capture pending.",
    },
  },
  {
    id: "history",
    name: "History",
    kbd: "⌘3",
    question: "How did we fix this last month?",
    lead: "Every session from every agent in one list, newest first. Search what you asked and what came back, read the transcript, and pick up where you left off.",
    facts: [
      { term: "Search", text: "Full text across prompts and replies, with secrets masked in the snippets." },
      { term: "Export", text: "A session as Markdown, secrets masked unless you choose otherwise." },
      { term: "Resume", text: "The exact command to continue a session. Yardmaster shows it and does not run it." },
    ],
    ask: {
      prompt: "How did we fix the flaky checkout test last month?",
      tools: ["search_history"],
    },
    docs: { href: "/docs/features/history/", label: "Docs: History" },
    figure: {
      kind: "shot",
      shot: "history",
      alt: "The History view: sessions from Claude Code and Codex, newest first, with turns, tokens, and size.",
      caption: "History, across agents.",
    },
    flip: true,
  },
];

/* ---------- interfaces ---------- */

export const INTERFACES = {
  kicker: "Interfaces",
  title: "One core, three ways in.",
  lead: "The tray app, the CLI, and the MCP server sit on the same Rust core. They show the same facts and keep the same rules.",
  app: {
    bin: "Yardmaster.app",
    title: "The tray app",
    body: "A count in the menu bar, a popover for a glance, and a main window with a tab per feature. Notifications when an agent needs you, a server is left behind, or a limit passes 80 percent.",
    alt: "The tray popover with agent sessions, processes left behind, and listening ports.",
  },
  cli: {
    bin: "yardmaster",
    title: "The CLI",
    body: "Every command takes `--json`. Anything that changes files prints a dry run first and needs `--yes`.",
    sample: [
      ["yardmaster now", "live sessions"],
      ["yardmaster whois 3000", "who holds a port"],
      ["yardmaster usage --by project", ""],
      ["yardmaster reclaim", "read-only"],
      ["yardmaster hygiene", "masked"],
    ] as const,
  },
  mcp: {
    bin: "yardmaster-mcp",
    title: "The MCP server",
    body: "Sixteen tools that give your agents the same view. None of them changes a file.",
    note: "`kill_port` is the one tool that acts. It is graceful unless the agent passes `force`, and it refuses protected processes and servers another live agent session started.",
  },
};

/** The server's tools, as `crates/mcp/src/` registers them. `kill_port` is the one that acts. */
export const MCP_TOOLS = [
  "list_ports",
  "whois",
  "get_free_port",
  "wait_for_port",
  "kill_port",
  "my_footprint",
  "disk_footprint",
  "get_usage",
  "get_limits",
  "get_config",
  "audit_session",
  "doctor",
  "check_secrets",
  "check_rules",
  "check_skills",
  "search_history",
];

/* ---------- safe by design ---------- */

export const SAFETY = {
  kicker: "Safe by design",
  title: "Rules the code keeps, each in one place you can read.",
  lead: "A tool that can stop processes and move files should be easy to audit. These are the rules.",
  rules: [
    {
      title: "One way to stop a process",
      body: "Every stop goes through one engine. Protected processes such as databases and editors are refused, the target is checked again, then it gets SIGTERM, a wait, and a check. Force happens only when you ask. The MCP server also refuses servers another live agent session started.",
    },
    {
      title: "The Trash, not delete",
      body: "Files Yardmaster removes go to the system Trash, so you can put them back. Simulators and the pnpm store are cleaned by their own tool, after a preview. Live sessions, running apps, and anything written in the last 10 minutes stay where they are.",
    },
    {
      title: "Agents change through their own tools",
      body: "To change what an agent loads, Yardmaster runs that agent's own CLI, such as `claude mcp add`, after a dry run, then reads the result back. The one exception is Claude Code's status line setting, changed when you click Set up, with a backup and an exact undo.",
    },
    {
      title: "Secrets stay masked",
      body: "A credential appears as its kind, key name, fingerprint, and a masked preview. The value is never shown, logged, or stored.",
    },
    {
      title: "No telemetry, no account",
      body: "The app reads Claude Code's plan limits with Claude Code's own sign-in, unless you choose Status line only in Settings. Cursor and Gemini limits, Codex reset credits, GitHub skill search and install, and checks of remote MCP servers stay off until you turn them on.",
    },
  ],
  linkSafety: "Safety and privacy, in full",
  linkArch: "Architecture notes",
};

/* ---------- open source ---------- */

export const OSS = {
  kicker: "Open source",
  title: "MIT licensed. Built in the open.",
  lead: "The code, the docs, and this website live in one repository. Read how a feature works before you trust it, fix a sentence in the docs, or pick up an issue.",
  items: [
    {
      title: "Contribute",
      body: "Start with CONTRIBUTING.md. Small, focused pull requests are the easiest to review.",
      link: { href: LINKS.contributing, label: "CONTRIBUTING.md" },
    },
    {
      title: "Fix the docs",
      body: "Every docs page has an edit link. The site lives in `site/`, so a fix needs no Rust build.",
      link: { href: LINKS.docsSource, label: "The docs on GitHub" },
    },
    {
      title: "Report a vulnerability privately",
      body: "Use GitHub's private reporting, as the security policy describes. Please do not open a public issue.",
      link: { href: LINKS.security, label: "Security policy" },
    },
  ],
  wallTitle: "Contributors",
  wallNote: "placeholder: filled from the repository's contributor list.",
};

/* ---------- closing ---------- */

export const CLOSING = {
  title: "See what your agents are up to.",
  note: "Pre-release. Builds are not signed yet, so macOS warns on first launch.",
  noteLink: "How to open it",
};
