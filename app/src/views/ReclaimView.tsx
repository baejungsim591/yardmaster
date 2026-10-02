import { EmptyState } from "../components/EmptyState";
import { Icon } from "../components/icons";
import { IconButton, SectionLabel, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import type { StorageGroup } from "../types";
import { ViewHeader } from "./ViewHeader";

/**
 * Disk used by agent session files, by agent and by project. Sizes only: nothing in
 * this view deletes or moves files (that will go through `prune_safely` in Rust).
 */
export function ReclaimView({ sessions }: { sessions: SessionsState }) {
  const { data, loading, error, refresh } = sessions;
  const storage = data?.storage;

  return (
    <div className="flex h-full flex-col">
      <ViewHeader
        title="Reclaim"
        subtitle={
          storage
            ? `${storage.total} of agent transcripts in ${storage.sessions} session${storage.sessions === 1 ? "" : "s"}. Sizes only; nothing here deletes files.`
            : "Disk used by agent transcripts on this machine."
        }
      >
        <IconButton label="Scan again" onClick={refresh}>
          <span className={loading ? "shimmer" : ""}>
            <Icon.Refresh />
          </span>
        </IconButton>
      </ViewHeader>

      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {error && <p className="mx-1 mb-2 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error}</p>}
        {!data ? (
          <SkeletonRows count={5} />
        ) : data.rows.length === 0 ? (
          <EmptyState
            title="No agent sessions found"
            hint="Claude Code keeps sessions in ~/.claude and Codex in ~/.codex. Nothing is there yet."
          />
        ) : (
          <>
            <SectionLabel trailing={<Readout>{storage?.total}</Readout>}>By agent</SectionLabel>
            <Groups groups={storage?.by_agent ?? []} />
            <SectionLabel>Largest projects</SectionLabel>
            <Groups groups={storage?.by_project ?? []} />
            <Footnotes durationMs={data.duration_ms} notes={data.notes} />
          </>
        )}
      </main>
    </div>
  );
}

function Readout({ children }: { children: React.ReactNode }) {
  return <span className="tnum font-mono text-fine text-ink-3">{children}</span>;
}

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

export function Footnotes({ durationMs, notes }: { durationMs: number; notes: string[] }) {
  return (
    <div className="px-2.5 pt-4 text-fine text-ink-3">
      <p className="tnum">Scanned in {(durationMs / 1000).toFixed(1)} s. Files are read, never changed.</p>
      {notes.map((n) => (
        <p key={n} className="mt-0.5">
          {n}
        </p>
      ))}
    </div>
  );
}
