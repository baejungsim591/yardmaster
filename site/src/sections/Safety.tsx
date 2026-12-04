import { H2, Lede, Reveal, Section } from "../components/ui";

const RULES = [
  {
    title: "Graceful first, force second.",
    body: "Stop means SIGTERM, wait, verify the port is free. SIGKILL only happens when you ask for it a second time: a flag in the CLI, a second click in the app, an explicit force from an agent.",
  },
  {
    title: "Protected by default.",
    body: "Databases, Docker, editors, and OS services are refused. The process identity is re-checked right before any signal, so a reused PID is never hit by mistake.",
  },
  {
    title: "Agents cannot stop each other.",
    body: "The MCP server refuses to stop a server that a different, still-running agent session started. Two agents on one machine cannot fight over port 3000 anymore.",
  },
  {
    title: "Trash before delete.",
    body: "Everything Yardmaster removes goes to the system Trash, after a preview, and is listed in the app with Put back. Nothing moves while its owner app runs, a process works inside it, or it changed in the last 10 minutes. The one exception is two owner commands, Xcode's simulator cleanup and pnpm store prune: the app shows each command and what it removes, and runs it only on a click.",
  },
];

export function Safety() {
  return (
    <Section id="safety" className="border-t border-line py-20 lg:py-28">
      <Reveal>
        <H2>Stopping and deleting go through one door each.</H2>
        <Lede className="mt-4">
          Every client, the tray app, the CLI, and the MCP server, uses the same two engines in
          the core crate. The rules below are invariants, not settings.
        </Lede>
      </Reveal>
      <div className="mt-14 grid grid-cols-1 gap-x-12 gap-y-10 md:grid-cols-2">
        {RULES.map((r, i) => (
          <Reveal key={r.title} delay={i * 0.05} className="border-t border-line pt-5">
            <h3 className="text-[19px] font-medium tracking-[-0.01em]">{r.title}</h3>
            <p className="mt-2 max-w-[48ch] text-[15px] leading-relaxed text-ink-2">{r.body}</p>
          </Reveal>
        ))}
      </div>
    </Section>
  );
}
