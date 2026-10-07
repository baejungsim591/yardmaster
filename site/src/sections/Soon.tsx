import { AppleLogo, LinuxLogo, WindowsLogo } from "@phosphor-icons/react";
import { H2, Lede, Reveal, Section } from "../components/ui";

const PLATFORMS = [
  { Icon: AppleLogo, name: "macOS", note: "Signed DMG, Homebrew cask" },
  { Icon: WindowsLogo, name: "Windows", note: "Installer, CLI archive" },
  { Icon: LinuxLogo, name: "Linux", note: "deb and AppImage, CLI archive" },
];

export function Soon() {
  return (
    <Section id="soon" className="border-t border-line py-20 lg:py-28">
      <div className="grid grid-cols-1 gap-10 lg:grid-cols-12">
        <Reveal className="lg:col-span-6">
          <H2>Shipping soon.</H2>
          <Lede className="mt-4">
            The tray app, the CLI, and the MCP server work today on all three platforms.
            Signed builds and a Homebrew tap arrive with the first public release.
          </Lede>
          <p className="mt-6 max-w-[52ch] text-[15px] leading-relaxed text-ink-2">
            MIT licensed. No telemetry, no accounts, and no network calls except the ones you
            trigger yourself.
          </p>
        </Reveal>
        <Reveal delay={0.05} className="lg:col-span-6">
          <ul className="grid grid-cols-1 gap-px overflow-hidden rounded-panel bg-line ring-1 ring-line sm:grid-cols-3">
            {PLATFORMS.map(({ Icon, name, note }) => (
              <li key={name} className="flex flex-col gap-4 bg-surface-2 p-6">
                <Icon size={26} className="text-ink-2" />
                <div>
                  <p className="text-[16px] font-medium">{name}</p>
                  <p className="mt-1 text-[14px] leading-relaxed text-ink-3">{note}</p>
                </div>
              </li>
            ))}
          </ul>
        </Reveal>
      </div>
    </Section>
  );
}
