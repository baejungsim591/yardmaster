import { Mark } from "../components/ui";

export function Footer() {
  return (
    <footer className="relative overflow-hidden border-t border-line">
      <div className="mx-auto flex w-full max-w-[1200px] flex-col gap-10 px-5 pb-6 pt-12 sm:px-8">
        <div className="flex flex-col justify-between gap-6 sm:flex-row sm:items-end">
          <p className="flex items-center gap-2.5 text-[16px] font-medium">
            <Mark size={24} />
            Yardmaster
          </p>
          <p className="max-w-[44ch] text-[14px] leading-relaxed text-ink-3 sm:text-right">
            Mission control for the AI coding agents on your machine. Open source under the
            MIT license.
          </p>
        </div>
        <p
          aria-hidden
          className="select-none text-center font-medium leading-[0.8] tracking-[-0.05em] text-ink/[0.06] [font-size:clamp(4rem,17vw,15rem)]"
        >
          Yardmaster
        </p>
      </div>
    </footer>
  );
}
