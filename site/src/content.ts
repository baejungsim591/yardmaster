export type PillarId = "now" | "reclaim" | "history" | "usage";

export interface Pillar {
  id: PillarId;
  name: string;
  question: string;
  body: string;
  alt: string;
}

export const PILLARS: Pillar[] = [
  {
    id: "now",
    name: "Now",
    question: "Which agent is waiting for me?",
    body: "Every live session with its status, and everything it holds: processes, ports, memory, worktrees. End a session, or sweep what an ended one left behind.",
    alt: "The Now view: three agent sessions, two left-behind processes, and the ports they listen on.",
  },
  {
    id: "reclaim",
    name: "Reclaim",
    question: "What is eating my disk?",
    body: "Package caches, Xcode and Android data, old toolchains, local models, build folders, and agent transcripts and worktrees. Each item is Safe, Review, or left to its owner. Clean up is a preview first, then a move to the Trash.",
    alt: "The Reclaim view: disk used per target with Safe and Review items, a growth chart, and the Trash list with Put back.",
  },
  {
    id: "history",
    name: "History",
    question: "Where was that conversation?",
    body: "Sessions from every agent in one list. Full-text search across prompts and replies, Markdown export with secrets masked, and the exact command to resume.",
    alt: "The History view: a list of past sessions across agents with turns, tokens, and size.",
  },
  {
    id: "usage",
    name: "Usage",
    question: "How many tokens this week?",
    body: "Tokens per day, agent, project, model, and session, read from the files agents keep on disk. Codex plan limits with their age. No vendor endpoint is ever called.",
    alt: "The Usage view: tokens per day as bars, split by agent and project, with Codex plan limits.",
  },
];

export const CLI_SAMPLE = `$ yardmaster now
┌─────────────┬────────────┬──────────────────────┬─────────┬────────┬───────┐
│ AGENT       ┆ PROJECT    ┆ TITLE                ┆ STATUS  ┆ MEM    ┆ PORTS │
╞═════════════╪════════════╪══════════════════════╪═════════╪════════╪═══════╡
│ Claude Code ┆ storefront ┆ Add a health check   ┆ waiting ┆ 612 MB ┆ 5173  │
│ Codex       ┆ storefront ┆ Fix flaky checkout   ┆ working ┆ 380 MB ┆       │
│ Claude Code ┆ yardmaster ┆ Research comparables ┆ idle    ┆ 270 MB ┆       │
└─────────────┴────────────┴──────────────────────┴─────────┴────────┴───────┘
3 agent sessions running, 1 waiting for you

$ yardmaster reclaim
Macintosh HD · 51.2 GB free of 460.4 GB
…
Safe to remove 27.1 GB · Review first 45.6 GB · Clean up elsewhere 82.0 GB · measured in 12.4 s

Nothing was moved. \`yardmaster reclaim --clean\` plans moving the safe items to the Trash.`;

export const MCP_SAMPLE = `$ claude mcp add yardmaster -- yardmaster-mcp

tools: list_ports · whois · get_free_port
       kill_port · wait_for_port · get_usage
       disk_footprint (read-only)`;
