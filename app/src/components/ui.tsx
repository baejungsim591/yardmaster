import type { ReactNode } from "react";

/* Primitives shared by every view. Keep them dumb: no port logic, no IPC. */

type ButtonVariant = "ghost" | "tint" | "danger" | "accent";

export function Button({
  children,
  onClick,
  variant = "ghost",
  icon,
  title,
  disabled = false,
  autoFocus = false,
  size = "md",
}: {
  children: ReactNode;
  onClick: () => void;
  variant?: ButtonVariant;
  icon?: ReactNode;
  title?: string | undefined;
  disabled?: boolean;
  autoFocus?: boolean;
  size?: "sm" | "md";
}) {
  const tone: Record<ButtonVariant, string> = {
    ghost: "text-ink-2 hover:bg-wash hover:text-ink",
    tint: "bg-wash text-ink hover:bg-wash-2",
    danger: "text-danger hover:bg-danger/10",
    accent: "bg-accent/15 text-accent-ink hover:bg-accent/22",
  };
  return (
    <button
      type="button"
      title={title}
      disabled={disabled}
      autoFocus={autoFocus}
      onClick={onClick}
      className={`inline-flex items-center gap-1.5 rounded-control font-medium transition-[background-color,color,transform] duration-150 ease-out-quick active:scale-[0.97] disabled:opacity-40 disabled:active:scale-100 ${
        size === "sm" ? "h-6 px-1.5 text-[11.5px]" : "h-7 px-2 text-[12px]"
      } ${tone[variant]}`}
    >
      {icon && <span className="-ml-0.5 shrink-0 opacity-80">{icon}</span>}
      {children}
    </button>
  );
}

export function IconButton({
  label,
  active = false,
  onClick,
  children,
}: {
  label: string;
  active?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={active}
      onClick={onClick}
      className={`grid h-7 w-7 place-items-center rounded-control transition-[background-color,color,transform] duration-150 ease-out-quick hover:bg-wash active:scale-95 ${
        active ? "bg-accent/15 text-accent-ink" : "text-ink-2 hover:text-ink"
      }`}
    >
      {children}
    </button>
  );
}

type BadgeTone = "neutral" | "accent" | "ghost" | "danger";

export function Badge({
  children,
  tone = "neutral",
  title,
  mono = false,
}: {
  children: ReactNode;
  tone?: BadgeTone;
  title?: string;
  mono?: boolean;
}) {
  const tones: Record<BadgeTone, string> = {
    neutral: "bg-wash text-ink-2",
    accent: "bg-accent/15 text-accent-ink",
    ghost: "bg-transparent text-ink-3 line-through decoration-ink-3/60",
    danger: "bg-danger/12 text-danger",
  };
  return (
    <span
      title={title}
      className={`inline-flex h-[17px] shrink-0 items-center rounded-badge px-1.5 text-[10.5px] font-medium leading-none ${
        mono ? "font-mono tnum" : ""
      } ${tones[tone]}`}
    >
      {children}
    </span>
  );
}

/** macOS-proportioned switch: 26×16 track, 12px knob, 10px travel. */
export function Switch({
  label,
  hint,
  checked,
  disabled = false,
  onChange,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <div className={`flex items-start justify-between gap-4 py-1 ${disabled ? "opacity-50" : ""}`}>
      <div className="min-w-0">
        <div className="text-[12.5px] leading-snug text-ink">{label}</div>
        {hint && <div className="mt-0.5 text-[11px] leading-snug text-ink-3">{hint}</div>}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={`relative mt-0.5 h-4 w-[26px] shrink-0 rounded-full transition-colors duration-150 ease-out-quick ${
          checked ? "bg-accent" : "bg-ink-3/40"
        }`}
      >
        <span
          aria-hidden
          className={`absolute top-0.5 left-0.5 h-3 w-3 rounded-full bg-white shadow-[0_1px_2px_oklch(0%_0_0/0.35)] transition-transform duration-150 ease-out-quick ${
            checked ? "translate-x-[10px]" : "translate-x-0"
          }`}
        />
      </button>
    </div>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-badge bg-wash px-1 font-mono text-[10.5px] text-ink-2 shadow-[inset_0_-1px_0_var(--line)]">
      {children}
    </kbd>
  );
}

export function SectionLabel({ children, trailing }: { children: ReactNode; trailing?: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between px-2.5 pt-3 pb-1">
      <span className="small-caps text-[12px] font-semibold text-ink-3">{children}</span>
      {trailing}
    </div>
  );
}

export function Hairline() {
  return <div className="h-px bg-line" />;
}

export function SkeletonRows({ count = 4 }: { count?: number }) {
  return (
    <ul className="flex flex-col gap-1 pt-1" aria-hidden>
      {Array.from({ length: count }, (_, i) => (
        <li key={i} className="flex items-center gap-2.5 px-2.5 py-2">
          <span className="shimmer h-6 w-6 rounded-control bg-wash-2" style={{ animationDelay: `${i * 80}ms` }} />
          <span className="shimmer h-3.5 w-10 rounded bg-wash-2" style={{ animationDelay: `${i * 80}ms` }} />
          <span className="flex min-w-0 flex-1 flex-col gap-1.5">
            <span className="shimmer h-3 w-[55%] rounded bg-wash-2" style={{ animationDelay: `${i * 80}ms` }} />
            <span className="shimmer h-2.5 w-[38%] rounded bg-wash" style={{ animationDelay: `${i * 80}ms` }} />
          </span>
          <span className="shimmer h-2.5 w-9 rounded bg-wash" style={{ animationDelay: `${i * 80}ms` }} />
        </li>
      ))}
    </ul>
  );
}
