import { Terminal } from "../components/Terminal";
import { H2, Lede, Reveal, Section, Shot, SpotlightCard } from "../components/ui";
import { CLI_SAMPLE, MCP_SAMPLE } from "../content";

export function Ways() {
  return (
    <Section className="border-t border-line py-20 lg:py-28">
      <Reveal>
        <H2>One core, three front doors.</H2>
        <Lede className="mt-4">
          Discovery, attribution, and safe stop live in one Rust crate. The tray app, the
          CLI, and the MCP server are thin wrappers over it, so they never disagree.
        </Lede>
      </Reveal>

      <div className="mt-12 grid grid-cols-1 gap-5 lg:grid-cols-12">
        <Reveal className="lg:col-span-7">
          <SpotlightCard className="flex h-full flex-col rounded-panel bg-code text-code-ink">
            <header className="flex items-baseline justify-between border-b border-white/10 px-6 py-4">
              <h3 className="text-[17px] font-medium">CLI</h3>
              <p className="font-mono text-[13px] text-code-ink-2">yardmaster</p>
            </header>
            <Terminal text={CLI_SAMPLE} className="p-6" />
          </SpotlightCard>
        </Reveal>

        <div className="grid grid-cols-1 gap-5 sm:grid-cols-2 lg:col-span-5 lg:grid-cols-1">
          <Reveal delay={0.05}>
            <SpotlightCard className="flex h-full flex-col overflow-hidden rounded-panel bg-surface-2">
              <div className="px-6 pt-5">
                <h3 className="text-[17px] font-medium">Tray app</h3>
                <p className="mt-1.5 text-[15px] leading-relaxed text-ink-2">
                  A menu-bar count of agents and ports. One shortcut opens the popover. About
                  33 MB of memory while hidden.
                </p>
              </div>
              <div className="mt-5 h-40 overflow-hidden px-6 sm:h-48">
                <Shot
                  name="popover"
                  alt=""
                  width={800}
                  height={1200}
                  className="rounded-t-row shadow-panel ring-1 ring-line"
                />
              </div>
            </SpotlightCard>
          </Reveal>
          <Reveal delay={0.1}>
            <SpotlightCard className="flex h-full flex-col rounded-panel bg-code text-code-ink">
              <div className="px-6 pt-5">
                <h3 className="text-[17px] font-medium">MCP server</h3>
                <p className="mt-1.5 text-[15px] leading-relaxed text-code-ink-2">
                  Lets Claude Code, Codex, Cursor, and anything that speaks MCP ask for a free
                  port, find a culprit, or stop its own server.
                </p>
              </div>
              <Terminal text={MCP_SAMPLE} className="px-6 pb-6 pt-4" />
            </SpotlightCard>
          </Reveal>
        </div>
      </div>
    </Section>
  );
}
