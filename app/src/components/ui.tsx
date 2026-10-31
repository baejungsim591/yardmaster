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
        size === "sm" ? "h-6 px-1.5 text-fine" : "h-7 px-2 text-ui"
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
    neutral: "bg-wash-2 text-ink-2",
    accent: "bg-accent/18 text-accent-ink",
    ghost: "bg-transparent text-ink-3 shadow-[inset_0_0_0_1px_var(--line)]",
    danger: "bg-danger/12 text-danger",
  };
  return (
    <span
      title={title}
      className={`inline-flex h-[18px] shrink-0 items-center rounded-badge px-1.5 text-badge font-medium leading-none ${
        mono ? "font-mono tnum" : ""
      } ${tones[tone]}`}
    >
      {children}
    </span>
  );
}

/** Settings row: label and optional hint on the left, the control on the right. */
export function Field({
  label,
  hint,
  disabled = false,
  children,
  stack = false,
}: {
  label: string;
  hint?: string | undefined;
  disabled?: boolean;
  children: ReactNode;
  /** Put the control under the label instead of beside it (wide controls). */
  stack?: boolean;
}) {
  return (
    <div
      className={`flex gap-4 py-1 ${stack ? "flex-col gap-1.5" : "items-start justify-between"} ${
        disabled ? "opacity-50" : ""
      }`}
    >
      <div className="min-w-0">
        <div className="text-body leading-snug text-ink">{label}</div>
        {hint && <div className="mt-0.5 text-fine leading-snug text-ink-3 [text-wrap:pretty]">{hint}</div>}
      </div>
      <div className={stack ? "" : "mt-0.5 shrink-0"}>{children}</div>
    </div>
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
    <Field label={label} hint={hint} disabled={disabled}>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={`relative block h-4 w-[26px] shrink-0 rounded-full transition-colors duration-150 ease-out-quick ${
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
    </Field>
  );
}

export interface SegmentOption<T extends string> {
  value: T;
  label: ReactNode;
  title?: string;
}

/** Compact segmented control for 2–4 mutually exclusive choices. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: SegmentOption<T>[];
  onChange: (next: T) => void;
  label: string;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex rounded-control bg-wash p-0.5">
      {options.map((o) => {
        const active = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={active}
            title={o.title}
            onClick={() => onChange(o.value)}
            className={`inline-flex h-6 min-w-[34px] items-center justify-center gap-1 rounded-[4px] px-2 text-fine font-medium transition-[background-color,color,box-shadow] duration-150 ease-out-quick ${
              active
                ? "bg-raised text-ink shadow-[0_1px_2px_oklch(0%_0_0/0.18)]"
                : "text-ink-2 hover:text-ink"
            }`}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}

/** Colour swatches; each option gives its own CSS colour. */
export function Swatches<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: { value: T; color: string; title: string }[];
  onChange: (next: T) => void;
  label: string;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="flex items-center gap-1.5">
      {options.map((o) => {
        const active = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={active}
            aria-label={o.title}
            title={o.title}
            onClick={() => onChange(o.value)}
            className={`grid h-5 w-5 place-items-center rounded-full transition-transform duration-150 ease-out-quick hover:scale-110 ${
              active ? "shadow-[0_0_0_1.5px_var(--panel),0_0_0_3px_var(--ink)]" : ""
            }`}
            style={{ background: o.color }}
          >
            {active && <span className="h-1.5 w-1.5 rounded-full bg-white/90" aria-hidden />}
          </button>
        );
      })}
    </div>
  );
}

/** Range slider with a mono readout. */
export function Slider({
  value,
  min,
  max,
  step = 1,
  onChange,
  onCommit,
  format = (v) => String(v),
  label,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  onChange: (next: number) => void;
  /** Called when the pointer or key is released; use for persisting. */
  onCommit?: (next: number) => void;
  format?: (v: number) => string;
  label: string;
}) {
  const fill = `${((value - min) / (max - min)) * 100}%`;
  return (
    <span className="inline-flex items-center gap-2">
      <input
        type="range"
        className="slider w-[120px]"
        aria-label={label}
        min={min}
        max={max}
        step={step}
        value={value}
        style={{ "--slider-fill": fill } as React.CSSProperties}
        onChange={(e) => onChange(Number(e.target.value))}
        onPointerUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))}
        onKeyUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))}
      />
      <span className="tnum w-9 text-right font-mono text-fine text-ink-2">{format(value)}</span>
    </span>
  );
}

/** Number field with − / + buttons; commits on blur, Enter, and button press. */
export function Stepper({
  value,
  min,
  max,
  step = 10,
  unit,
  onChange,
  label,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  onChange: (next: number) => void;
  label: string;
}) {
  const clamp = (v: number) => Math.min(max, Math.max(min, Math.round(v)));
  const bump = (delta: number) => onChange(clamp(value + delta));
  const side =
    "grid h-6 w-6 place-items-center text-ink-2 transition-colors hover:bg-wash-2 hover:text-ink disabled:opacity-35 disabled:hover:bg-transparent";
  return (
    <span className="inline-flex h-6 items-stretch overflow-hidden rounded-control bg-wash">
      <button type="button" className={side} aria-label={`${label}: smaller`} disabled={value <= min} onClick={() => bump(-step)}>
        −
      </button>
      <input
        type="number"
        className="stepper tnum w-[46px] bg-transparent text-center font-mono text-fine text-ink outline-none"
        aria-label={label}
        min={min}
        max={max}
        step={step}
        defaultValue={value}
        key={value}
        onBlur={(e) => {
          const next = clamp(Number(e.target.value) || value);
          if (next !== value) onChange(next);
          else e.target.value = String(value);
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        }}
      />
      {unit && <span className="self-center pr-1.5 text-badge text-ink-3">{unit}</span>}
      <button type="button" className={side} aria-label={`${label}: larger`} disabled={value >= max} onClick={() => bump(step)}>
        +
      </button>
    </span>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-badge bg-wash px-1 font-mono text-badge text-ink-2 shadow-[inset_0_-1px_0_var(--line)]">
      {children}
    </kbd>
  );
}

export function SectionLabel({ children, trailing }: { children: ReactNode; trailing?: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between px-2.5 pt-3 pb-1">
      <span className="small-caps text-ui font-semibold text-ink-3">{children}</span>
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
