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
    body: "Transcripts, debug logs, shell snapshots, temporary clones, and worktrees by agent and project. Clean up is a dry run first, then a move into an archive you can restore from.",
    alt: "The Reclaim view: disk used per agent and project, and an archive with a restore button.",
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

$ yardmaster prune --what all --older-than 30d
Dry run: 1.2 GB in 14 sessions, 3 caches, 2 worktrees would move
to the archive. Re-run with --yes to move them; restore any time.`;

export const MCP_SAMPLE = `$ claude mcp add yardmaster -- yardmaster-mcp

tools: list_ports · whois · get_free_port
       kill_port · wait_for_port · get_usage`;
