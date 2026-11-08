import { useCallback, useEffect, useState } from "react";
import { EmptyState } from "../components/EmptyState";
import { Icon } from "../components/icons";
import { Button, IconButton, SectionLabel, Segmented, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { emptyArchive, getArchive, previewPrune, restoreArchive, runPrune } from "../lib/ipc";
import type { ArchivePayload, BatchRow, PrunePreview, PruneRequest, ReclaimResult, StorageGroup } from "../types";
import { ViewHeader } from "./ViewHeader";

/**
 * Disk used by agent session files, by agent and by project, plus the one way to free
 * it: a dry run (`previewPrune`) over sessions, leftover caches, or agent worktrees, then
 * moving exactly that plan into the app's archive (`runPrune`). Only the Archive section
 * deletes for good. Every check (live sessions, recent writes, processes inside a
 * worktree, uncommitted work, which paths may move) happens in Rust, in
 * `yardmaster_agents::prune`.
 */
export function ReclaimView({ sessions }: { sessions: SessionsState }) {
  const { data, loading, error, refresh } = sessions;
  const storage = data?.storage;
  const [archive, setArchive] = useState<ArchivePayload | null>(null);
  const [archiveError, setArchiveError] = useState<string | null>(null);

  const loadArchive = useCallback(() => {
    getArchive()
      .then((a) => {
        setArchive(a);
        setArchiveError(null);
      })
      .catch((err: unknown) => setArchiveError(String(err)));
  }, []);
  useEffect(loadArchive, [loadArchive]);

  const changed = () => {
    refresh();
    loadArchive();
  };

  return (
    <div className="flex h-full flex-col">
      <ViewHeader
        title="Reclaim"
        subtitle={
          storage
            ? `${storage.total} of agent transcripts in ${storage.sessions} session${storage.sessions === 1 ? "" : "s"}. Clean up moves old sessions, leftovers, and worktrees to an archive you can restore from.`
            : "Disk used by agent transcripts on this machine."
        }
      >
        <IconButton
          label="Scan again"
          onClick={() => {
            refresh();
            loadArchive();
          }}
        >
          <span className={loading ? "shimmer" : ""}>
            <Icon.Refresh />
          </span>
        </IconButton>
      </ViewHeader>

      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {error && <Notice>{error}</Notice>}
        {!data ? (
          <SkeletonRows count={5} />
        ) : (
          <>
            {data.rows.length > 0 && <CleanUp onChanged={changed} />}
            {data.rows.length === 0 ? (
              <EmptyState
                title="No agent sessions found"
                hint="Yardmaster reads the folders each agent keeps on disk (~/.claude, ~/.codex, …). Nothing is there yet."
              />
            ) : (
              <>
                <SectionLabel trailing={<Readout>{storage?.total}</Readout>}>By agent</SectionLabel>
                <Groups groups={storage?.by_agent ?? []} />
                <SectionLabel>Largest projects</SectionLabel>
                <Groups groups={storage?.by_project ?? []} />
              </>
            )}
            {archiveError && <Notice>{archiveError}</Notice>}
            {archive && <Archive archive={archive} onChanged={changed} />}
            <Footnotes durationMs={data.duration_ms} notes={[...data.notes, ...(archive?.notes ?? [])]} />
          </>
        )}
      </main>
    </div>
  );
}

function Notice({ children }: { children: React.ReactNode }) {
  return <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{children}</p>;
}

function Readout({ children }: { children: React.ReactNode }) {
  return <span className="tnum font-mono text-fine text-ink-3">{children}</span>;
}

/* --- clean up ------------------------------------------------------------------------ */

type What = NonNullable<PruneRequest["what"]>;
type Age = "7" | "30" | "90" | "180" | "365";

const WHATS: { value: What; label: string; title: string }[] = [
  { value: "sessions", label: "Sessions", title: "Session transcripts and their files" },
  { value: "caches", label: "Leftovers", title: "Debug logs, shell snapshots, MCP logs, and temporary files" },
  { value: "worktrees", label: "Worktrees", title: "Git worktrees agents created; only ones with nothing uncommitted" },
  { value: "all", label: "All", title: "Sessions, leftovers, and worktrees" },
];
type AgentChoice = "all" | NonNullable<PruneRequest["agent"]>;

const AGES: { value: Age; label: string; title: string }[] = [
  { value: "7", label: "1 w", title: "Not used for a week" },
  { value: "30", label: "30 d", title: "Not used for 30 days" },
  { value: "90", label: "90 d", title: "Not used for 90 days" },
  { value: "180", label: "6 mo", title: "Not used for six months" },
  { value: "365", label: "1 y", title: "Not used for a year" },
];

const AGENTS: { value: AgentChoice; label: string }[] = [
  { value: "all", label: "All agents" },
  { value: "claude-code", label: "Claude Code" },
  { value: "codex", label: "Codex" },
  { value: "gemini-cli", label: "Gemini CLI" },
  { value: "cursor", label: "Cursor" },
  { value: "pi", label: "Pi" },
  { value: "qwen-code", label: "Qwen Code" },
];

type CleanFlow =
  | { phase: "idle" }
  | { phase: "reviewing" }
  | { phase: "preview"; preview: PrunePreview }
  | { phase: "moving"; preview: PrunePreview }
  | { phase: "done"; result: ReclaimResult }
  | { phase: "failed"; message: string };

function CleanUp({ onChanged }: { onChanged: () => void }) {
  const [what, setWhat] = useState<What>("sessions");
  const [age, setAge] = useState<Age>("30");
  const [agent, setAgent] = useState<AgentChoice>("all");
  const [flow, setFlow] = useState<CleanFlow>({ phase: "idle" });
  const reset = () => setFlow({ phase: "idle" });

  const review = () => {
    setFlow({ phase: "reviewing" });
    previewPrune({ older_than_days: Number(age), what, ...(agent === "all" ? {} : { agent }) })
      .then((preview) => setFlow({ phase: "preview", preview }))
      .catch((err: unknown) => setFlow({ phase: "failed", message: String(err) }));
  };
  const move = (preview: PrunePreview) => {
    setFlow({ phase: "moving", preview });
    runPrune(preview.plan_id)
      .then((result) => {
        setFlow({ phase: "done", result });
        onChanged();
      })
      .catch((err: unknown) => setFlow({ phase: "failed", message: String(err) }));
  };
  // Changing the criteria makes a shown preview stale; drop it rather than run it.
  const pick = <T,>(set: (v: T) => void) => (v: T) => {
    set(v);
    if (flow.phase === "preview" || flow.phase === "done" || flow.phase === "failed") reset();
  };
  const busy = flow.phase === "reviewing" || flow.phase === "moving";

  return (
    <section className="mb-1">
      <SectionLabel>Clean up</SectionLabel>
      <div className="flex flex-wrap items-center gap-2 px-2.5 py-1.5">
        <Segmented label="What" value={what} options={WHATS} onChange={pick(setWhat)} />
        <span className="text-meta text-ink-2">not used for</span>
        <Segmented label="Not used for" value={age} options={AGES} onChange={pick(setAge)} />
        <Segmented label="Agent" value={agent} options={AGENTS} onChange={pick(setAgent)} />
        <span className="ml-auto">
          <Button variant="tint" icon={<Icon.Search />} onClick={review} disabled={busy}>
            {flow.phase === "reviewing" ? "Reviewing…" : "Review"}
          </Button>
        </span>
      </div>

      {(flow.phase === "preview" || flow.phase === "moving") && (
        <Preview preview={flow.preview} moving={flow.phase === "moving"} onCancel={reset} onMove={move} />
      )}
      {flow.phase === "done" && (
        <ResultLine result={flow.result} onDismiss={reset} />
      )}
      {flow.phase === "failed" && (
        <div className="rise mx-1 flex items-center gap-1.5 rounded-control bg-wash px-2 py-1.5 text-meta">
          <span className="mr-auto text-danger">{flow.message}</span>
          <Button onClick={reset}>OK</Button>
        </div>
      )}
    </section>
  );
}

function Preview({
  preview,
  moving,
  onCancel,
  onMove,
}: {
  preview: PrunePreview;
  moving: boolean;
  onCancel: () => void;
  onMove: (preview: PrunePreview) => void;
}) {
  const empty = preview.count === 0;
  return (
    <div className="rise mx-1 rounded-control bg-wash px-2 py-2 text-meta">
      <p className="px-0.5 text-ink [text-wrap:pretty]">{preview.summary}</p>
      {preview.refused && <p className="mt-0.5 px-0.5 text-ink-3 [text-wrap:pretty]">{preview.refused}</p>}
      {!empty && (
        <ul className="scroll mt-2 flex max-h-56 flex-col gap-px overflow-y-auto">
          {preview.items.map((item) => (
            <li key={item.key} className="grid grid-cols-[minmax(0,1fr)_auto_64px] items-center gap-3 rounded-row px-1.5 py-1">
              <div className="min-w-0">
                <div className={`truncate text-ui ${item.title ? "text-ink" : "text-ink-3"}`} title={item.title}>
                  {item.title}
                </div>
                <div className="truncate text-fine text-ink-3" title={item.detail}>
                  {item.detail}
                </div>
              </div>
              <span className="tnum text-right text-fine text-ink-3">{item.active ?? ""}</span>
              <span className="tnum text-right font-mono text-fine text-ink-2">{item.size}</span>
            </li>
          ))}
          {preview.more > 0 && <li className="px-1.5 py-1 text-fine text-ink-3">and {preview.more} more</li>}
        </ul>
      )}
      <div className="mt-2 flex items-center justify-end gap-1.5">
        {!empty && (
          <span className="mr-auto truncate px-0.5 text-fine text-ink-3" title={preview.archive_dir}>
            Restore any time from the archive below.
          </span>
        )}
        {moving ? (
          <span className="text-ink-2">Moving…</span>
        ) : (
          <>
            <Button onClick={onCancel}>{empty ? "OK" : "Cancel"}</Button>
            {!empty && (
              <Button variant="accent" icon={<Icon.Disk />} onClick={() => onMove(preview)} autoFocus>
                Move {preview.size} to the archive
              </Button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function ResultLine({ result, onDismiss }: { result: ReclaimResult; onDismiss: () => void }) {
  return (
    <div className="rise mx-1 flex items-center gap-1.5 rounded-control bg-wash px-2 py-1.5 text-meta">
      {result.result === "done" ? (
        <span className="mr-auto inline-flex items-center gap-1 text-live [text-wrap:pretty]">
          <Icon.Check />
          {result.message}
        </span>
      ) : (
        <span className={`mr-auto [text-wrap:pretty] ${result.result === "partial" ? "text-accent-ink" : "text-ink-2"}`}>
          {result.message}
        </span>
      )}
      <Button onClick={onDismiss}>OK</Button>
    </div>
  );
}

/* --- archive ------------------------------------------------------------------------- */

/** What is pending on the archive: one row's restore or delete, or emptying all of it. */
type ArchiveFlow =
  | { phase: "idle" }
  | { phase: "confirm"; target: string | null }
  | { phase: "working"; target: string | null; verb: string }
  | { phase: "done"; result: ReclaimResult }
  | { phase: "failed"; message: string };

function Archive({ archive, onChanged }: { archive: ArchivePayload; onChanged: () => void }) {
  const [flow, setFlow] = useState<ArchiveFlow>({ phase: "idle" });
  const reset = () => setFlow({ phase: "idle" });
  const run = (target: string | null, verb: string, action: () => Promise<ReclaimResult>) => {
    setFlow({ phase: "working", target, verb });
    action()
      .then((result) => {
        setFlow({ phase: "done", result });
        onChanged();
      })
      .catch((err: unknown) => setFlow({ phase: "failed", message: String(err) }));
  };
  const restore = (row: BatchRow) => run(row.id, "Restoring…", () => restoreArchive(row.id));
  const purge = (target: string | null) => run(target, "Deleting…", () => emptyArchive(target === null ? null : [target]));

  const count = archive.batches.length;
  const confirmAll = flow.phase === "confirm" && flow.target === null;

  return (
    <section>
      <SectionLabel
        trailing={
          count > 0 ? (
            <span className="inline-flex items-center gap-2">
              <Readout>{archive.total}</Readout>
              {flow.phase !== "confirm" && flow.phase !== "working" && (
                <Button variant="danger" size="sm" onClick={() => setFlow({ phase: "confirm", target: null })}>
                  Empty archive
                </Button>
              )}
            </span>
          ) : undefined
        }
      >
        Archive
      </SectionLabel>

      {count === 0 ? (
        <p className="px-2.5 py-1.5 text-meta text-ink-3 [text-wrap:pretty]">
          Nothing archived. What you clean up waits here until you restore it or delete it for good.
        </p>
      ) : (
        <ul className="flex flex-col gap-px">
          {archive.batches.map((b) => {
            const confirming = flow.phase === "confirm" && flow.target === b.id;
            const working = flow.phase === "working" && flow.target === b.id;
            return (
              <li key={b.id} className="rounded-row px-2.5 py-1.5 hover:bg-wash">
                <div className="grid grid-cols-[minmax(0,1fr)_76px_auto] items-center gap-3">
                  <div className="min-w-0">
                    <div className="truncate text-title font-title text-ink">{b.title}</div>
                    <div className="truncate text-meta text-ink-3" title={b.detail}>
                      {b.detail}
                    </div>
                  </div>
                  <span className="tnum text-right font-mono text-meta text-ink-2">{b.size}</span>
                  <span className="flex items-center gap-0.5">
                    {working ? (
                      <span className="text-meta text-ink-2">{flow.verb}</span>
                    ) : (
                      <>
                        <Button size="sm" onClick={() => restore(b)} disabled={flow.phase === "working" || confirming}>
                          Restore
                        </Button>
                        <Button
                          variant="danger"
                          size="sm"
                          onClick={() => setFlow({ phase: "confirm", target: b.id })}
                          disabled={flow.phase === "working" || confirming}
                        >
                          Delete
                        </Button>
                      </>
                    )}
                  </span>
                </div>
                {confirming && (
                  <Confirm
                    message={`Delete these ${b.title} (${b.size}) for good? They cannot be restored afterwards.`}
                    action="Delete"
                    onCancel={reset}
                    onConfirm={() => purge(b.id)}
                  />
                )}
              </li>
            );
          })}
        </ul>
      )}

      {confirmAll && (
        <Confirm
          message={`Delete everything in the archive (${archive.total}) for good? None of it can be restored afterwards.`}
          action={`Delete ${archive.total}`}
          onCancel={reset}
          onConfirm={() => purge(null)}
        />
      )}
      {flow.phase === "working" && flow.target === null && (
        <p className="mx-1 mt-1 rounded-control bg-wash px-2 py-1.5 text-meta text-ink-2">{flow.verb}</p>
      )}
      {flow.phase === "done" && <ResultLine result={flow.result} onDismiss={reset} />}
      {flow.phase === "failed" && (
        <div className="rise mx-1 flex items-center gap-1.5 rounded-control bg-wash px-2 py-1.5 text-meta">
          <span className="mr-auto text-danger">{flow.message}</span>
          <Button onClick={reset}>OK</Button>
        </div>
      )}
      <p className="truncate px-2.5 pt-1 text-fine text-ink-3" title={archive.dir}>
        Kept in {archive.dir}
      </p>
    </section>
  );
}

function Confirm({
  message,
  action,
  onCancel,
  onConfirm,
}: {
  message: string;
  action: string;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  return (
    <div className="rise mt-1 flex flex-wrap items-center justify-end gap-1.5 rounded-control bg-wash px-2 py-1.5 text-meta">
      <span className="mr-auto text-ink-2 [text-wrap:pretty]">{message}</span>
      <Button onClick={onCancel} autoFocus>
        Cancel
      </Button>
      <Button variant="danger" onClick={onConfirm}>
        {action}
      </Button>
    </div>
  );
}

/* --- sizes --------------------------------------------------------------------------- */

function Groups({ groups }: { groups: StorageGroup[] }) {
  return (
    <ul className="flex flex-col gap-px">
      {groups.map((g) => (
        <li key={g.label} className="grid grid-cols-[minmax(0,1fr)_120px_76px_64px] items-center gap-3 rounded-row px-2.5 py-1.5 hover:bg-wash">
          <div className="min-w-0">
            <div className="truncate text-title font-title text-ink" title={g.label}>
              {g.label}
            </div>
            {g.detail && (
              <div className="truncate text-meta text-ink-3" title={g.detail}>
                {g.detail}
              </div>
            )}
          </div>
          <div className="h-1.5 overflow-hidden rounded-full bg-wash-2" title={`${g.percent}% of the total`}>
            <div className="h-full rounded-full bg-accent/70" style={{ width: `${Math.max(g.percent, 1)}%` }} />
          </div>
          <span className="tnum text-right font-mono text-meta text-ink-2">{g.size}</span>
          <span className="tnum text-right text-meta text-ink-3">
            {g.sessions} {g.sessions === 1 ? "session" : "sessions"}
          </span>
        </li>
      ))}
    </ul>
  );
}

export function Footnotes({
  durationMs,
  notes,
  lead = "Agent files are only moved when you clean up, and only deleted from the archive.",
}: {
  durationMs: number;
  notes: string[];
  /** The sentence after the scan time. */
  lead?: string;
}) {
  return (
    <div className="px-2.5 pt-4 text-fine text-ink-3">
      <p className="tnum">
        Scanned in {(durationMs / 1000).toFixed(1)} s. {lead}
      </p>
      {notes.map((n) => (
        <p key={n} className="mt-0.5">
          {n}
        </p>
      ))}
    </div>
  );
}
