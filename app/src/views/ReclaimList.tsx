import { SectionLabel } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import type { SpacePayload } from "../types";
import type { ReclaimPage } from "./ReclaimView";

/** Left column of Reclaim: the overview, each group's targets, agent data, and the Trash. */
export function ReclaimList({
  space,
  sessions,
  page,
  onPage,
}: {
  space: SpacePayload;
  sessions: SessionsState;
  page: ReclaimPage;
  onPage: (page: ReclaimPage) => void;
}) {
  const agentSize = sessions.data?.storage.total;
  return (
    <nav aria-label="Reclaim" className="scroll flex h-full w-[220px] shrink-0 flex-col overflow-y-auto border-r border-line px-2 pt-3 pb-3">
      <Entry selected={page.kind === "overview"} label="Overview" onClick={() => onPage({ kind: "overview" })} />
      {space.groups.map((g) => (
        <section key={g.id}>
          <SectionLabel trailing={<span className="tnum whitespace-nowrap font-mono text-fine text-ink-3">{g.size}</span>}><span className="block truncate" title={g.label}>{g.label}</span></SectionLabel>
          <ul className="flex flex-col gap-px">
            {g.targets.map((t) => (
              <li key={t.id}>
                <Entry
                  selected={page.kind === "target" && page.id === t.id}
                  label={t.name}
                  size={t.size}
                  onClick={() => onPage({ kind: "target", id: t.id })}
                />
              </li>
            ))}
          </ul>
        </section>
      ))}
      <SectionLabel>Other</SectionLabel>
      <Entry
        selected={page.kind === "agents"}
        label="AI agent data"
        size={agentSize}
        onClick={() => onPage({ kind: "agents" })}
      />
      <Entry
        selected={page.kind === "trash"}
        label="Moved to the Trash"
        size={space.trash > 0 ? space.trash_label : undefined}
        onClick={() => onPage({ kind: "trash" })}
      />
    </nav>
  );
}

function Entry({
  label,
  size,
  selected,
  onClick,
}: {
  label: string;
  size?: string | undefined;
  selected: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-current={selected ? "page" : undefined}
      onClick={onClick}
      className={`flex w-full items-baseline gap-2 rounded-control px-2.5 py-1.5 text-left text-meta transition-colors duration-150 ease-out-quick ${
        selected ? "bg-accent/15 font-medium text-accent-ink" : "text-ink-2 hover:bg-wash hover:text-ink"
      }`}
    >
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {size && <span className="tnum shrink-0 font-mono text-fine text-ink-3">{size}</span>}
    </button>
  );
}
