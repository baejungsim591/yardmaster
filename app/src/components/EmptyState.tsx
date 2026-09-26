import { Icon } from "./icons";

export function EmptyState({ title, hint }: { title: string; hint: string }) {
  return (
    <div className="rise flex h-full flex-col items-center justify-center gap-2 px-8 text-center">
      <span className="mb-1 grid h-10 w-10 place-items-center rounded-full bg-wash text-ink-3" aria-hidden>
        <Icon.Power />
      </span>
      <p className="text-[13px] font-medium text-ink">{title}</p>
      <p className="text-[11.5px] leading-snug text-ink-3 [text-wrap:balance]">{hint}</p>
    </div>
  );
}
