import { useEffect, useRef, useState, type ReactNode } from "react";
import { EmptyState } from "../components/EmptyState";
import { Icon } from "../components/icons";
import { Badge, IconButton, Kbd, Segmented, SectionLabel, SkeletonRows, VendorDot } from "../components/ui";
import { copyText, listCommands, listFiles, listPrompts } from "../lib/ipc";
import type {
  ActivityRequest,
  Agent,
  CommandRunRow,
  CommandsPayload,
  Facet,
  FilesPayload,
  FileRow,
  PromptRow,
  PromptsPayload,
} from "../types";

/* Prompts, commands, and files from every agent's transcripts. Every label and every
   masked text comes from Rust (`history.rs`); this file only filters by request. */

export type ActivityKind = "prompts" | "commands" | "files";

const ALL = "";
const QUERY_DELAY_MS = 250;
const DAY_OPTIONS = [
  { value: "7", label: "7 d" },
  { value: "30", label: "30 d" },
  { value: "90", label: "90 d" },
  { value: "0", label: "All", title: "Everything still on disk" },
];

function agentKey(agent: Agent): string {
  return typeof agent === "string" ? agent : agent.other;
}

interface Filters {
  query: string;
  agent: string;
  project: string;
  days: string;
  risky: boolean;
}

const START: Filters = { query: "", agent: ALL, project: ALL, days: "30", risky: false };

function toRequest(f: Filters): ActivityRequest {
  const r: ActivityRequest = { days: Number(f.days) };
  if (f.agent) r.agent = f.agent;
  if (f.project) r.project = f.project;
  if (f.query) r.query = f.query;
  if (f.risky) r.risky_only = true;
  return r;
}

type Load<T> = { data: T | null; loading: boolean; error: string | null };

/** Runs `fetch` for the current filters (query debounced) and after every rescan. */
function useActivity<T>(fetch: (r: ActivityRequest) => Promise<T>, f: Filters, scannedAt: number | undefined): Load<T> {
  const [state, setState] = useState<Load<T>>({ data: null, loading: true, error: null });
  const [query, setQuery] = useState(f.query.trim());
  useEffect(() => {
    const q = f.query.trim();
    const t = setTimeout(() => setQuery(q), q ? QUERY_DELAY_MS : 0);
    return () => clearTimeout(t);
  }, [f.query]);
  const { agent, project, days, risky } = f;
  useEffect(() => {
    if (scannedAt === undefined) return;
    let live = true;
    setState((s) => ({ ...s, loading: true }));
    fetch(toRequest({ query, agent, project, days, risky }))
      .then((data) => {
        if (live) setState({ data, loading: false, error: null });
      })
      .catch((e: unknown) => {
        if (live) setState((s) => ({ data: s.data, loading: false, error: String(e) }));
      });
    return () => {
      live = false;
    };
  }, [fetch, query, agent, project, days, risky, scannedAt]);
  return state;
}

/** One of the three activity lists under History's "Show" control. */
export function ActivityPanel({
  kind,
  active,
  scannedAt,
  onOpenSession,
  onSummary,
}: {
  kind: ActivityKind;
  active: boolean;
  /** Last session scan; every list is read again after a rescan. */
  scannedAt: number | undefined;
  onOpenSession: (key: string) => void;
  /** The header line for this list (`798 prompts in the last 30 days`). */
  onSummary: (summary: string | null) => void;
}) {
  const [filters, setFilters] = useState<Filters>(START);
  const [flash, setFlash] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const set = (patch: Partial<Filters>) => setFilters((f) => ({ ...f, ...patch }));

  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        input.current?.focus();
      } else if (e.key === "Escape" && filters.query) {
        setFilters((f) => ({ ...f, query: "" }));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active, filters.query]);

  useEffect(() => {
    if (!flash) return;
    const t = setTimeout(() => setFlash(null), 2200);
    return () => clearTimeout(t);
  }, [flash]);

  const copy = (text: string, what: string) => {
    void copyText(text)
      .then(() => setFlash(`Copied ${what}`))
      .catch((e: unknown) => setFlash(String(e)));
  };

  const placeholder =
    kind === "prompts" ? "Search what you asked" : kind === "commands" ? "Search commands" : "Search file paths";
  const common = { filters, set, scannedAt, onOpenSession, onSummary, flash };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="px-5 pb-2">
        <label className="group relative block">
          <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-ink-3 transition-colors group-focus-within:text-ink-2">
            <Icon.Search />
          </span>
          <input
            ref={input}
            type="search"
            value={filters.query}
            onChange={(e) => set({ query: e.target.value })}
            placeholder={placeholder}
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            className="h-8 w-full rounded-control bg-field pr-9 pl-8 text-body text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
          />
          <span className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 opacity-70 transition-opacity group-focus-within:opacity-0">
            <Kbd>⌘F</Kbd>
          </span>
        </label>
      </div>
      {kind === "prompts" ? (
        <PromptsList {...common} onCopy={copy} />
      ) : kind === "commands" ? (
        <CommandsList {...common} onCopy={copy} />
      ) : (
        <FilesList {...common} />
      )}
    </div>
  );
}

interface ListProps {
  filters: Filters;
  set: (patch: Partial<Filters>) => void;
  scannedAt: number | undefined;
  onOpenSession: (key: string) => void;
  onSummary: (summary: string | null) => void;
  flash: string | null;
}

/** Agent, project, and day filters; options come from the payload's facets. */
function FilterBar({
  filters,
  set,
  agents,
  projects,
  children,
}: {
  filters: Filters;
  set: (patch: Partial<Filters>) => void;
  agents: Facet[];
  projects: Facet[];
  children?: ReactNode;
}) {
  return (
    <div className="flex flex-wrap items-center gap-1.5 px-5 pb-2">
      <Picker label="Agent" value={filters.agent} onChange={(agent) => set({ agent })} all="All agents" facets={agents} />
      <Picker
        label="Project"
        value={filters.project}
        onChange={(project) => set({ project })}
        all="All projects"
        facets={projects}
      />
      {children}
      <span className="flex-1" />
      <Segmented<string> label="Days" value={filters.days} onChange={(days) => set({ days })} options={DAY_OPTIONS} />
    </div>
  );
}

/** Native select in the field style; keeps a chosen value listed even when it has no rows. */
function Picker({
  label,
  value,
  onChange,
  all,
  facets,
}: {
  label: string;
  value: string;
  onChange: (next: string) => void;
  all: string;
  facets: Facet[];
}) {
  const listed = value === ALL || facets.some((f) => f.value === value);
  return (
    <select
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      className="h-7 max-w-[180px] truncate rounded-control bg-field px-2 text-ui text-ink outline-none transition-[background-color,box-shadow] duration-150 hover:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
    >
      <option value={ALL}>{all}</option>
      {!listed && <option value={value}>{value}</option>}
      {facets.map((f) => (
        <option key={f.value} value={f.value} title={f.detail ?? undefined}>
          {f.label}
        </option>
      ))}
    </select>
  );
}

function Notes({ detail, notes }: { detail: string | null; notes: string[] }) {
  return (
    <div className="px-2.5 pt-4 text-fine text-ink-3">
      {detail && <p className="tnum">{detail}</p>}
      {notes.map((n) => (
        <p key={n} className="mt-0.5">
          {n}
        </p>
      ))}
    </div>
  );
}

function Status({ error, flash }: { error: string | null; flash: string | null }) {
  return (
    <>
      {error && <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error}</p>}
      {flash && <p className="rise mx-2.5 mb-1 text-meta text-accent-ink">{flash}</p>}
    </>
  );
}

function useSummary(onSummary: (s: string | null) => void, summary: string | undefined, loading: boolean) {
  useEffect(() => {
    onSummary(summary === undefined ? null : loading ? `${summary} · reading…` : summary);
  }, [onSummary, summary, loading]);
}

/** Agent dot and name, then the rest of a row's facts, separated by dots. */
function Meta({ agent, label, parts, title }: { agent: Agent; label: string; parts: string[]; title?: string | undefined }) {
  return (
    <span className="flex min-w-0 items-center gap-1.5 text-meta text-ink-3" title={title}>
      <VendorDot agent={agentKey(agent)} />
      <span className="shrink-0 text-ink-2">{label}</span>
      <span className="truncate">{parts.filter(Boolean).map((p) => ` · ${p}`)}</span>
    </span>
  );
}

/* --- prompts ------------------------------------------------------------------------------ */

function PromptsList({ filters, set, scannedAt, onOpenSession, onSummary, flash, onCopy }: ListProps & {
  onCopy: (text: string, what: string) => void;
}) {
  const { data, loading, error } = useActivity<PromptsPayload>(listPrompts, filters, scannedAt);
  useSummary(onSummary, data?.summary, loading);
  return (
    <>
      <FilterBar filters={filters} set={set} agents={data?.agents ?? []} projects={data?.projects ?? []} />
      <main className="scroll flex-1 overflow-y-auto px-4 pt-1 pb-4">
        <Status error={error} flash={flash} />
        {!data ? (
          <SkeletonRows count={6} />
        ) : data.rows.length === 0 ? (
          <EmptyState
            title="No prompts"
            hint="Nothing you typed matches these filters. Try a longer time range or All agents."
          />
        ) : (
          <>
            <ul className="flex flex-col gap-px">
              {data.rows.map((r) => (
                <PromptItem key={r.id} row={r} onOpen={onOpenSession} onCopy={onCopy} />
              ))}
            </ul>
            <Notes detail={null} notes={data.notes} />
          </>
        )}
      </main>
    </>
  );
}

function PromptItem({
  row,
  onOpen,
  onCopy,
}: {
  row: PromptRow;
  onOpen: (key: string) => void;
  onCopy: (text: string, what: string) => void;
}) {
  const key = row.session_key;
  const body = (
    <>
      <span className="line-clamp-3 text-body whitespace-pre-wrap break-words text-ink">{row.text}</span>
      <Meta
        agent={row.agent}
        label={row.agent_label}
        parts={[row.project, row.age || "time not recorded", row.first_only ? "first prompt of its session" : ""]}
        title={[row.when, row.folder].filter(Boolean).join(" · ") || undefined}
      />
    </>
  );
  return (
    <li className="group flex items-start gap-1 rounded-row transition-colors duration-150 hover:bg-wash">
      {key ? (
        <button
          type="button"
          onClick={() => onOpen(key)}
          title="Open its session"
          className="flex min-w-0 flex-1 flex-col gap-0.5 rounded-row px-2.5 py-1.5 text-left"
        >
          {body}
        </button>
      ) : (
        <div className="flex min-w-0 flex-1 flex-col gap-0.5 px-2.5 py-1.5" title="Its session is no longer on disk">
          {body}
        </div>
      )}
      <span className="shrink-0 pt-1 pr-1 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
        <IconButton label="Copy prompt" onClick={() => onCopy(row.text, "prompt")}>
          <Icon.Copy />
        </IconButton>
      </span>
    </li>
  );
}

/* --- commands ----------------------------------------------------------------------------- */

function CommandsList({ filters, set, scannedAt, onOpenSession, onSummary, flash, onCopy }: ListProps & {
  onCopy: (text: string, what: string) => void;
}) {
  const { data, loading, error } = useActivity<CommandsPayload>(listCommands, filters, scannedAt);
  useSummary(onSummary, data?.summary, loading);
  return (
    <>
      <FilterBar filters={filters} set={set} agents={data?.agents ?? []} projects={data?.projects ?? []}>
        <Segmented<string>
          label="Risk"
          value={filters.risky ? "risky" : "all"}
          onChange={(v) => set({ risky: v === "risky" })}
          options={[
            { value: "all", label: "All" },
            { value: "risky", label: "Risky only", title: "Deletes, force pushes, root, pipes to a shell, …" },
          ]}
        />
      </FilterBar>
      <main className="scroll flex-1 overflow-y-auto px-4 pt-1 pb-4">
        <Status error={error} flash={flash} />
        {!data ? (
          <SkeletonRows count={6} />
        ) : data.rows.length === 0 ? (
          <EmptyState
            title={filters.risky ? "No risky commands" : "No commands"}
            hint="No shell command an agent ran matches these filters."
          />
        ) : (
          <>
            <ul className="flex flex-col gap-px">
              {data.rows.map((r) => (
                <CommandItem key={r.id} row={r} onOpen={onOpenSession} onCopy={onCopy} />
              ))}
            </ul>
            <Notes detail={data.detail} notes={data.notes} />
          </>
        )}
      </main>
    </>
  );
}

function CommandItem({
  row,
  onOpen,
  onCopy,
}: {
  row: CommandRunRow;
  onOpen: (key: string) => void;
  onCopy: (text: string, what: string) => void;
}) {
  return (
    <li className="group flex items-start gap-1 rounded-row transition-colors duration-150 hover:bg-wash">
      <button
        type="button"
        onClick={() => onOpen(row.session_key)}
        title="Open its session"
        className="flex min-w-0 flex-1 flex-col gap-0.5 rounded-row px-2.5 py-1.5 text-left"
      >
        <span className="flex min-w-0 items-start gap-1.5">
          <span className="line-clamp-2 min-w-0 flex-1 font-mono text-meta break-all text-ink">{row.text}</span>
          {row.risks.map((r) => (
            <Badge key={r} tone="danger">
              {r}
            </Badge>
          ))}
        </span>
        <Meta
          agent={row.agent}
          label={row.agent_label}
          parts={[row.project, row.tool, row.timed ? row.age : `${row.when} (session time)`]}
          title={
            row.timed
              ? [row.when, row.folder].filter(Boolean).join(" · ") || undefined
              : "This agent does not record when each command ran; the session's last activity is shown."
          }
        />
      </button>
      <span className="shrink-0 pt-1 pr-1 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
        <IconButton label="Copy command" onClick={() => onCopy(row.text, "command")}>
          <Icon.Copy />
        </IconButton>
      </span>
    </li>
  );
}

/* --- files -------------------------------------------------------------------------------- */

function FilesList({ filters, set, scannedAt, onOpenSession, onSummary, flash }: ListProps) {
  const { data, loading, error } = useActivity<FilesPayload>(listFiles, filters, scannedAt);
  useSummary(onSummary, data?.summary, loading);
  return (
    <>
      <FilterBar filters={filters} set={set} agents={data?.agents ?? []} projects={data?.projects_filter ?? []} />
      <main className="scroll flex-1 overflow-y-auto px-4 pt-1 pb-4">
        <Status error={error} flash={flash} />
        {!data ? (
          <SkeletonRows count={6} />
        ) : data.projects.length === 0 ? (
          <EmptyState title="No file changes" hint="No agent wrote or edited a file that matches these filters." />
        ) : (
          <>
            {data.projects.map((p) => (
              <section key={p.id} className="mb-1">
                <SectionLabel trailing={<span className="text-fine text-ink-3">{p.summary}</span>}>
                  <span title={p.folder ?? undefined}>{p.project}</span>
                </SectionLabel>
                <ul className="flex flex-col gap-px">
                  {p.files.map((f) => (
                    <FileItem key={f.id} row={f} onOpen={onOpenSession} />
                  ))}
                </ul>
              </section>
            ))}
            <Notes detail={data.detail} notes={data.notes} />
          </>
        )}
      </main>
    </>
  );
}

function FileItem({ row, onOpen }: { row: FileRow; onOpen: (key: string) => void }) {
  return (
    <li>
      <button
        type="button"
        onClick={() => onOpen(row.session_key)}
        title={`${row.full}\nOpen the session of the latest change`}
        className="grid w-full grid-cols-[minmax(0,1fr)_auto] items-baseline gap-3 rounded-row px-2.5 py-1 text-left transition-colors duration-150 hover:bg-wash"
      >
        <span className="min-w-0">
          <span className="block truncate font-mono text-meta text-ink">{row.path}</span>
          <span className="flex min-w-0 items-center gap-1.5 text-fine text-ink-3">
            {row.agents.map((a) => (
              <VendorDot key={agentKey(a)} agent={agentKey(a)} />
            ))}
            <span className="truncate">
              {row.agent_labels} · {row.kinds} · {row.changes}
            </span>
          </span>
        </span>
        <span className="tnum shrink-0 text-fine text-ink-3" title={row.when}>
          {row.age}
        </span>
      </button>
    </li>
  );
}
