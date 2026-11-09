import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Icon } from "../components/icons";
import { Button, SectionLabel, Segmented, SkeletonRows } from "../components/ui";
import type { SessionsState } from "../hooks/useSessions";
import { auditSession, previewPrune, runPrune, scanSecrets } from "../lib/ipc";
import type {
  ActionRow,
  AuditPayload,
  PrunePreview,
  ReclaimResult,
  SecretGroupRow,
  SecretsPayload,
  SecretsRequest,
  SessionRow,
} from "../types";
import { ViewHeader } from "./ViewHeader";

type Section = "secrets" | "audit";
type AgentChoice = "all" | NonNullable<SecretsRequest["agent"]>;

const SECTIONS: { value: Section; label: string; title: string }[] = [
  { value: "secrets", label: "Secrets", title: "Credentials found in transcripts, tool output, edit snapshots, and config files" },
  { value: "audit", label: "Audit", title: "What one session ran, wrote, read, and fetched" },
];

const AGENTS: { value: AgentChoice; label: string }[] = [
  { value: "all", label: "All" },
  { value: "claude-code", label: "Claude Code" },
  { value: "codex", label: "Codex" },
  { value: "gemini-cli", label: "Gemini CLI" },
  { value: "open-code", label: "OpenCode" },
  { value: "antigravity", label: "Antigravity" },
  { value: "pi", label: "Pi" },
  { value: "qwen-code", label: "Qwen Code" },
  { value: "kimi-code", label: "Kimi Code" },
];

/** Rows shown in the audit session picker. */
const PICKER_ROWS = 50;

/**
 * What agents leaked and what they did. Transcripts are never edited; a chat that holds a
 * credential can be moved, whole, into the Reclaim archive (dry run first).
 * Every label is made in Rust (`hygiene_view.rs`).
 */
export function HygieneView({ sessions, onOpenHistory }: { sessions: SessionsState; onOpenHistory: (key: string) => void }) {
  const [section, setSection] = useState<Section>("secrets");
  const [agent, setAgent] = useState<AgentChoice>("all");

  return (
    <div className="flex h-full flex-col">
      <ViewHeader title="Hygiene" subtitle="What your agents leaked and what they did. Nothing is edited; a chat can be moved to the archive." />
      <div className="flex flex-wrap items-center gap-2 px-5 pb-2">
        <Segmented label="Section" value={section} options={SECTIONS} onChange={setSection} />
        {section === "secrets" && <Segmented label="Agent" value={agent} options={AGENTS} onChange={setAgent} />}
      </div>
      <main className="scroll flex-1 overflow-y-auto px-4 pb-4">
        {section === "secrets" ? (
          <Secrets agent={agent} onOpenHistory={onOpenHistory} />
        ) : (
          <Audit sessions={sessions} />
        )}
      </main>
    </div>
  );
}

/* --- secrets ------------------------------------------------------------------------- */

type ScanState =
  | { status: "idle" }
  | { status: "scanning" }
  | { status: "done"; agent: AgentChoice; payload: SecretsPayload }
  | { status: "error"; message: string };

function Secrets({ agent, onOpenHistory }: { agent: AgentChoice; onOpenHistory: (key: string) => void }) {
  const [state, setState] = useState<ScanState>({ status: "idle" });
  const [preview, setPreview] = useState<PrunePreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<ReclaimResult | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  /** Dry run for these chats; nothing moves until the user confirms. */
  const review = (ids: string[]) => {
    setBusy(true);
    setResult(null);
    setFailure(null);
    previewPrune({ what: "sessions", ids })
      .then(setPreview)
      .catch((e: unknown) => setFailure(String(e)))
      .finally(() => setBusy(false));
  };

  const move = (plan: PrunePreview) => {
    setBusy(true);
    runPrune(plan.plan_id)
      .then((r) => {
        setResult(r);
        setPreview(null);
        scan(true);
      })
      .catch((e: unknown) => setFailure(String(e)))
      .finally(() => setBusy(false));
  };

  const scan = (keepResult = false) => {
    if (!keepResult) {
      setResult(null);
      setPreview(null);
      setFailure(null);
    }
    setState({ status: "scanning" });
    const request: SecretsRequest = agent === "all" ? {} : { agent };
    scanSecrets(request)
      .then((payload) => setState({ status: "done", agent, payload }))
      .catch((e: unknown) => setState({ status: "error", message: String(e) }));
  };

  if (state.status === "scanning") return <SkeletonRows count={4} />;

  if (state.status !== "done") {
    return (
      <div className="rise flex h-64 flex-col items-center justify-center gap-2 px-8 text-center">
        <span className="mb-1 grid h-10 w-10 place-items-center rounded-full bg-wash text-ink-3" aria-hidden>
          <Icon.Shield />
        </span>
        <p className="text-title font-medium text-ink">Look for credentials</p>
        <p className="text-meta leading-snug text-ink-3 [text-wrap:balance]">
          Reads every transcript and config file on this machine, about a second.
        </p>
        {state.status === "error" && (
          <p className="rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{state.message}</p>
        )}
        <div className="mt-1">
          <Button variant="accent" onClick={scan}>
            Scan now
          </Button>
        </div>
      </div>
    );
  }

  const { payload } = state;
  const chats = chatIds(payload);
  const stale = state.agent !== agent;
  return (
    <div className={`transition-opacity duration-150 ${stale ? "opacity-60" : ""}`}>
      <div className="flex items-end gap-3 px-2.5 pt-2 pb-1">
        <div className="min-w-0 flex-1">
          <div className="text-title font-medium text-ink">{payload.summary}</div>
          <div className="tnum text-meta text-ink-3">{payload.detail}</div>
        </div>
        {chats.ids.length > 0 && (
          <Button
            size="sm"
            disabled={busy || preview !== null}
            onClick={() => review(chats.ids)}
            title="Dry run first; nothing moves until you confirm"
          >
            Archive all {chats.ids.length} chats with findings
          </Button>
        )}
        <Button size="sm" onClick={() => scan()} title={stale ? "Scan again for the selected agent" : "Scan again"}>
          {stale ? "Scan again for this agent" : "Scan again"}
        </Button>
      </div>
      {chats.skipped > 0 && chats.ids.length > 0 && (
        <p className="px-2.5 text-fine text-ink-3">
          {count(chats.skipped, "place")} in config files or outside a chat stay as they are; only whole chats can be archived.
        </p>
      )}
      {preview && <ArchiveReview preview={preview} busy={busy} onCancel={() => setPreview(null)} onMove={move} />}
      {result && (
        <p className="rise mx-1 mt-1 rounded-control bg-wash px-2 py-1.5 text-meta text-ink [text-wrap:pretty]">
          {result.message}
          {result.result !== "nothing" && " The archive still holds the chat until you empty it in Reclaim, under Archive."}
        </p>
      )}
      {failure && <p className="mx-1 mt-1 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{failure}</p>}
      {payload.groups.length === 0 ? (
        <p className="px-2.5 pt-4 text-meta text-ink-3">Nothing that looks like a credential was found.</p>
      ) : (
        <ul className="flex flex-col gap-px pt-1">
          {payload.groups.map((g) => (
            <GroupRow key={g.key} group={g} onOpenHistory={onOpenHistory} busy={busy || preview !== null} onArchive={(id) => review([id])} />
          ))}
        </ul>
      )}
      <div className="px-2.5 pt-4 text-fine text-ink-3">
        <p>Previews mask the credential; the app never shows the value.</p>
        {payload.notes.map((n) => (
          <p key={n} className="mt-0.5">
            {n}
          </p>
        ))}
      </div>
    </div>
  );
}

/**
 * A finding's chat: `SecretHitRow.session_key` is `agent:id`; the id after the first colon is
 * what `PruneRequest.ids` takes. Hits without a key (config files) are not chats.
 */
function sessionId(key: string | null): string | null {
  if (!key) return null;
  const i = key.indexOf(":");
  return i >= 0 && i < key.length - 1 ? key.slice(i + 1) : null;
}

/**
 * Distinct chat ids across every group (`session_keys` covers hits beyond the listed
 * ones), and how many listed hits are not in a chat.
 */
function chatIds(payload: SecretsPayload): { ids: string[]; skipped: number } {
  const ids = new Set<string>();
  let skipped = 0;
  for (const g of payload.groups) {
    for (const key of g.session_keys) {
      const id = sessionId(key);
      if (id) ids.add(id);
    }
    for (const h of g.hits) if (!h.session_key) skipped += 1;
  }
  return { ids: [...ids], skipped };
}

function ArchiveReview({
  preview,
  busy,
  onCancel,
  onMove,
}: {
  preview: PrunePreview;
  busy: boolean;
  onCancel: () => void;
  onMove: (preview: PrunePreview) => void;
}) {
  const empty = preview.count === 0;
  return (
    <div className="rise mx-1 mt-1 rounded-control bg-wash px-2 py-2 text-meta">
      <p className="px-0.5 text-ink [text-wrap:pretty]">{preview.summary}</p>
      {preview.refused && <p className="mt-0.5 px-0.5 text-ink-3 [text-wrap:pretty]">{preview.refused}</p>}
      {!empty && (
        <ul className="scroll mt-2 flex max-h-40 flex-col gap-px overflow-y-auto">
          {preview.items.map((item) => (
            <li key={item.key} className="grid grid-cols-[minmax(0,1fr)_64px] items-center gap-3 rounded-row px-1.5 py-1">
              <div className="min-w-0">
                <div className="truncate text-ui text-ink" title={item.title}>
                  {item.title}
                </div>
                <div className="truncate text-fine text-ink-3">{item.detail}</div>
              </div>
              <span className="tnum text-right font-mono text-fine text-ink-2">{item.size}</span>
            </li>
          ))}
          {preview.more > 0 && <li className="px-1.5 py-1 text-fine text-ink-3">and {preview.more} more</li>}
        </ul>
      )}
      {!empty && (
        <p className="mt-2 px-0.5 text-fine text-ink-3 [text-wrap:pretty]">
          The chat moves whole into the archive; the credential inside stays there until you empty the archive in Reclaim.
          Restore any time from the same place.
        </p>
      )}
      <div className="mt-2 flex items-center justify-end gap-1.5">
        {busy ? (
          <span className="text-ink-2">Working…</span>
        ) : (
          <>
            <Button onClick={onCancel}>{empty ? "OK" : "Cancel"}</Button>
            {!empty && (
              <Button variant="accent" onClick={() => onMove(preview)} autoFocus>
                Move {preview.size} to the archive
              </Button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

/** `1 place`, `3 places`. */
function count(n: number, noun: string): string {
  return `${n} ${noun}${n === 1 ? "" : "s"}`;
}

function GroupRow({
  group,
  onOpenHistory,
  busy,
  onArchive,
}: {
  group: SecretGroupRow;
  onOpenHistory: (key: string) => void;
  busy: boolean;
  onArchive: (id: string) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <li className="rounded-row hover:bg-wash">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        className="flex w-full items-center gap-3 px-2.5 py-1.5 text-left"
      >
        <div className="min-w-0 flex-1">
          <div className="text-fine text-ink-3">{group.kind}</div>
          <div className="flex items-baseline gap-2">
            <span className="truncate text-title font-title text-ink">{group.label}</span>
            {group.key_name && group.key_name !== group.label && (
              <span className="truncate font-mono text-meta text-ink-3">{group.key_name}</span>
            )}
            <span className={`text-fine font-medium ${group.confidence === "high" ? "text-accent-ink" : "text-ink-3"}`}>
              {group.confidence}
            </span>
          </div>
        </div>
        <span className="tnum shrink-0 font-mono text-meta text-ink-3">
          {count(group.places, "place")} · {count(group.sessions, "session")} · {count(group.files, "file")}
        </span>
      </button>
      {open && (
        <ul className="flex flex-col gap-1.5 px-2.5 pb-2">
          {group.hits.map((h) => (
            <li key={h.key} className="flex flex-col gap-0.5 border-l border-line pl-2.5">
              <div className="flex items-baseline gap-2 text-meta">
                <span className="text-ink-2">{h.where}</span>
                <span className="min-w-0 truncate font-mono text-ink-3" title={h.path}>
                  {h.file}:{h.line}
                </span>
                {h.session_key && (
                  <span className="ml-auto flex shrink-0 gap-1.5">
                    {sessionId(h.session_key) && (
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={() => onArchive(sessionId(h.session_key) ?? "")}
                        title="Dry run first; the whole chat moves to the archive"
                      >
                        Archive this chat
                      </Button>
                    )}
                    <Button size="sm" onClick={() => onOpenHistory(h.session_key ?? "")} title={h.session_label ?? "Open the session list"}>
                      Open in History
                    </Button>
                  </span>
                )}
              </div>
              {h.session_label && <div className="truncate text-fine text-ink-3">{h.session_label}</div>}
              <div className="break-all font-mono text-meta text-ink-2">{h.preview}</div>
            </li>
          ))}
          {group.more > 0 && <li className="pl-2.5 text-fine text-ink-3">and {group.more} more places</li>}
        </ul>
      )}
    </li>
  );
}

/* --- audit --------------------------------------------------------------------------- */

type AuditState =
  | { status: "idle" }
  | { status: "loading"; key: string }
  | { status: "done"; key: string; payload: AuditPayload }
  | { status: "error"; key: string; message: string };

function Audit({ sessions }: { sessions: SessionsState }) {
  const { data, error } = sessions;
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<string | null>(null);
  const [audit, setAudit] = useState<AuditState>({ status: "idle" });

  const rows = useMemo(() => data?.rows ?? [], [data]);
  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    const match = (r: SessionRow) =>
      !q || [r.display.title, r.display.prompt ?? "", r.display.project, r.display.agent].join(" ").toLowerCase().includes(q);
    return rows.filter(match);
  }, [rows, query]);

  useEffect(() => {
    if (!picked) return;
    let cancelled = false;
    setAudit({ status: "loading", key: picked });
    auditSession(picked)
      .then((payload) => {
        if (!cancelled) setAudit({ status: "done", key: picked, payload });
      })
      .catch((e: unknown) => {
        if (!cancelled) setAudit({ status: "error", key: picked, message: String(e) });
      });
    return () => {
      cancelled = true;
    };
  }, [picked]);

  if (!data) return error ? <p className="mx-1 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{error}</p> : <SkeletonRows count={5} />;

  return (
    <>
      <div className="pb-1">
        <label className="block">
          <span className="sr-only">Find a session</span>
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Pick a session: search titles, prompts, and folders"
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            className="h-8 w-full rounded-control bg-field px-2.5 text-body text-ink outline-none transition-[background-color,box-shadow] duration-150 placeholder:text-ink-3 focus:bg-wash-2 focus:shadow-[0_0_0_1px_color-mix(in_oklch,var(--accent)_45%,transparent)]"
          />
        </label>
      </div>
      <ul className="flex max-h-56 flex-col gap-px overflow-y-auto" aria-label="Sessions">
        {visible.slice(0, PICKER_ROWS).map((r) => {
          const active = r.key === picked;
          return (
            <li key={r.key}>
              <button
                type="button"
                aria-pressed={active}
                onClick={() => setPicked(r.key)}
                className={`grid w-full grid-cols-[88px_minmax(0,1fr)_120px_80px] items-center gap-3 rounded-row px-2.5 py-1 text-left ${
                  active ? "bg-accent/15" : "hover:bg-wash"
                }`}
              >
                <span className="truncate text-meta text-ink-3">{r.display.agent}</span>
                <span className="truncate text-ui text-ink">{r.display.title}</span>
                <span className="truncate text-meta text-ink-3">{r.display.project}</span>
                <span className="truncate text-right text-meta text-ink-3">{r.display.active ?? ""}</span>
              </button>
            </li>
          );
        })}
        {visible.length === 0 && <li className="px-2.5 py-2 text-meta text-ink-3">No session matches.</li>}
      </ul>
      {visible.length > PICKER_ROWS && (
        <p className="px-2.5 pt-1 text-fine text-ink-3">Showing {PICKER_ROWS} of {visible.length}; narrow the search.</p>
      )}

      {audit.status === "loading" && <SkeletonRows count={3} />}
      {audit.status === "error" && (
        <p className="mx-1 mt-3 rounded-control bg-danger/10 px-2.5 py-1.5 text-meta text-danger">{audit.message}</p>
      )}
      {audit.status === "done" && <AuditDetail audit={audit.payload} />}
      {audit.status === "idle" && <p className="px-2.5 pt-4 text-meta text-ink-3">Pick a session to see what it did.</p>}
    </>
  );
}

function AuditDetail({ audit }: { audit: AuditPayload }) {
  return (
    <div className="rise">
      <section className="px-2.5 pt-3 pb-1">
        <div className="truncate text-title font-medium text-ink" title={audit.title}>
          {audit.title}
        </div>
        <div className="text-meta text-ink-3">{audit.header}</div>
        <dl className="flex flex-wrap gap-x-5 gap-y-1 pt-2">
          {audit.counts.map((s) => (
            <div key={s.label}>
              <dt className="text-fine text-ink-3">{s.label}</dt>
              <dd className="tnum font-mono text-meta text-ink-2">{s.value}</dd>
            </div>
          ))}
        </dl>
      </section>

      {audit.risky.length > 0 && (
        <>
          <SectionLabel>Worth a look</SectionLabel>
          <ul className="flex flex-col gap-px">
            {audit.risky.map((a) => (
              <ActionLine key={a.key} action={a} showRisks />
            ))}
          </ul>
        </>
      )}

      <List title="Commands" empty="No commands ran.">
        {audit.commands.map((c) => (
          <li key={c.text} className="flex items-baseline gap-3 rounded-row px-2.5 py-1 hover:bg-wash">
            <span className="tnum w-8 shrink-0 text-right font-mono text-meta text-ink-3">{c.count}×</span>
            <span className="min-w-0 break-all font-mono text-meta text-ink-2">{c.text}</span>
          </li>
        ))}
      </List>
      <Paths title="Files written" items={audit.files_written} />
      <Paths title="Files read" items={audit.files_read} />
      <Paths title="URLs" items={audit.urls} />

      <details className="group pt-3">
        <summary className="flex cursor-pointer list-none items-baseline justify-between px-2.5 pb-1">
          <span className="text-ui font-semibold text-ink-2">All actions</span>
          <span className="tnum font-mono text-fine text-ink-3">{audit.actions.length}</span>
        </summary>
        <ul className="flex flex-col gap-px">
          {audit.actions.map((a) => (
            <ActionLine key={a.key} action={a} />
          ))}
        </ul>
      </details>
    </div>
  );
}

function List({ title, empty, children }: { title: string; empty: string; children: ReactNode[] }) {
  return (
    <>
      <SectionLabel>{title}</SectionLabel>
      {children.length === 0 ? <p className="px-2.5 text-meta text-ink-3">{empty}</p> : <ul className="flex flex-col gap-px">{children}</ul>}
    </>
  );
}

function Paths({ title, items }: { title: string; items: string[] }) {
  return (
    <List title={title} empty="None.">
      {items.map((p) => (
        <li key={p} className="break-all rounded-row px-2.5 py-1 font-mono text-meta text-ink-2 hover:bg-wash">
          {p}
        </li>
      ))}
    </List>
  );
}

function ActionLine({ action, showRisks = false }: { action: ActionRow; showRisks?: boolean }) {
  return (
    <li className="grid grid-cols-[40px_64px_minmax(0,1fr)] items-baseline gap-3 rounded-row px-2.5 py-1 hover:bg-wash">
      <span className="tnum font-mono text-fine text-ink-3">{action.time}</span>
      <span className="truncate text-meta text-ink-3" title={action.tool}>
        {action.kind}
      </span>
      <span className="min-w-0 break-all font-mono text-meta text-ink-2">
        {action.detail ?? action.tool}
        {(showRisks || action.risks.length > 0) && action.risks.length > 0 && (
          <span className="ml-2 font-sans text-fine text-accent-ink">{action.risks.join(" · ")}</span>
        )}
      </span>
    </li>
  );
}
