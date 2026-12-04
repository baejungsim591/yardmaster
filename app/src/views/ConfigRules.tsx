import { useEffect, useState } from "react";
import { Button, SectionLabel } from "../components/ui";
import { listRuleBackups } from "../lib/ipc";
import type { ConfigDrift, ConfigRule, ConfigRuleDrift, RuleBackupsPayload } from "../types";
import { AgentMarks, Empty, Row, RowActions, messageOf, useOpenSet } from "./ConfigParts";

/** A dot before the drift words: the accent when the two files differ, quiet otherwise. */
function DriftMark({ drift }: { drift: ConfigRuleDrift }) {
  const differs = drift.state === "different";
  return (
    <span className="inline-flex min-w-0 shrink items-center gap-1.5 text-meta">
      <span aria-hidden className={`h-1.5 w-1.5 shrink-0 rounded-full ${differs ? "bg-accent" : "bg-ink-3/50"}`} />
      <span className={`truncate ${differs ? "text-ink-2" : "text-ink-3"}`}>{drift.label}</span>
    </span>
  );
}

/**
 * Rule files: who loads each, where, how many tokens, and how it relates to its drift
 * partner. Editable files can be edited, have drift fixed, or be restored from a backup
 * Yardmaster took; each is a rule edit with a diff first (`plan_rule_edit`).
 */
export function Rules({
  rules,
  drift,
  busy,
  reload,
  onEdit,
  onFixDrift,
  onRestore,
}: {
  rules: ConfigRule[];
  drift: ConfigDrift[];
  busy: boolean;
  /** Bumped after a change; open backup lists read again. */
  reload: number;
  onEdit: (path: string, file: string) => void;
  onFixDrift: (path: string) => void;
  onRestore: (path: string, backup: string) => void;
}) {
  const [open, toggle] = useOpenSet();
  if (rules.length === 0) return <Empty title="No rule files" hint="No CLAUDE.md, AGENTS.md, GEMINI.md, or Cursor rules were found." />;
  const fix = (path: string) => drift.find((d) => d.fixable && d.path === path);
  return (
    <>
      <SectionLabel>Rule files</SectionLabel>
      <ul className="flex flex-col gap-px">
        {rules.map((r) => {
          const fixable = fix(r.path);
          const showBackups = open.has(r.key);
          return (
            <Row key={r.key} focusKey={r.key}>
              <div className="flex min-w-0 items-baseline gap-2">
                <span className="min-w-0 shrink truncate font-mono text-title text-ink" title={r.path}>
                  {r.file}
                </span>
                {r.drift && <DriftMark drift={r.drift} />}
                {(r.editable || fixable) && (
                  <RowActions>
                    {fixable && (
                      <Button
                        size="sm"
                        disabled={busy}
                        title={
                          fixable.state === "different"
                            ? `Preview making ${fixable.left} import ${fixable.right}, so one file is loaded by both`
                            : `Preview making ${fixable.left} import ${fixable.right}, so they cannot drift apart`
                        }
                        onClick={() => onFixDrift(r.path)}
                      >
                        Fix drift…
                      </Button>
                    )}
                    {r.editable && (
                      <Button size="sm" title="Backups Yardmaster took before saving this file" onClick={() => toggle(r.key)}>
                        {showBackups ? "Hide backups" : "Backups"}
                      </Button>
                    )}
                    {r.editable && (
                      <Button size="sm" disabled={busy} title={`Edit ${r.file}; you review a diff before anything is saved`} onClick={() => onEdit(r.path, r.file)}>
                        Edit…
                      </Button>
                    )}
                  </RowActions>
                )}
              </div>
              <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-0.5 text-meta text-ink-3">
                <AgentMarks ids={r.reader_ids} labels={r.readers} className="text-ink-2" />
                <span className="truncate">{r.scope_label}</span>
                <span className="tnum" title={`${r.adds}. An estimate: characters divided by four, not a tokenizer's count.`}>
                  {r.tokens_label}
                </span>
                <span className="tnum">
                  {[`${r.lines} lines`, r.size, r.modified, r.link_to ? `link to ${r.link_to}` : ""].filter(Boolean).join(" · ")}
                </span>
              </div>
              {showBackups && <Backups path={r.path} busy={busy} reload={reload} onRestore={(name) => onRestore(r.path, name)} />}
            </Row>
          );
        })}
      </ul>
    </>
  );
}

/** The backups of one rule file, newest first, each with how restoring it would change the file. */
function Backups({ path, busy, reload, onRestore }: { path: string; busy: boolean; reload: number; onRestore: (name: string) => void }) {
  const [list, setList] = useState<RuleBackupsPayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    setError(null);
    listRuleBackups({ path })
      .then((payload) => {
        if (!cancelled) setList(payload);
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(messageOf(err));
      });
    return () => {
      cancelled = true;
    };
  }, [path, reload]);
  if (error) return <p className="pl-3 text-meta text-danger">{error}</p>;
  if (!list)
    return (
      <p className="shimmer pl-3 text-meta text-ink-3" role="status">
        Reading backups…
      </p>
    );
  return (
    <div className="rise flex flex-col gap-0.5 pt-1 pb-0.5 pl-3 text-meta">
      <p className="text-ink-3 [text-wrap:pretty]" title={list.folder}>
        {list.note}
      </p>
      {list.rows.length > 0 && (
        <ul className="flex flex-col gap-px">
          {list.rows.map((b) => (
            <li key={b.name} className="flex min-w-0 items-center gap-2 rounded-control px-1.5 py-0.5 hover:bg-wash-2" title={b.name}>
              <span className="shrink-0 tnum text-ink-2">{b.taken}</span>
              <span className="shrink-0 font-mono text-ink-3 tnum">{b.size}</span>
              <span className="min-w-0 truncate text-ink-3">{b.change}</span>
              <span className="ml-auto shrink-0">
                <Button
                  size="sm"
                  disabled={busy || b.same}
                  title={b.same ? "This backup has the same text as the file now" : "Preview the diff of putting this text back; the text it replaces is backed up too"}
                  onClick={() => onRestore(b.name)}
                >
                  Compare and restore…
                </Button>
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
