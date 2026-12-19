import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export interface SegOption<T extends string | number> {
  value: T;
  label: ReactNode;
  icon?: ReactNode;
  disabled?: boolean;
  title?: string;
}

/** 2–4 exclusive choices; the chosen one is a raised card. */
export function SegTrack<T extends string | number>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: SegOption<T>[];
  onChange: (v: T) => void;
  label: string;
}) {
  return (
    <div className="seg-track" role="group" aria-label={label}>
      {options.map((o) => (
        <button
          key={String(o.value)}
          type="button"
          aria-pressed={o.value === value}
          disabled={o.disabled}
          title={o.title}
          onClick={() => onChange(o.value)}
          className="min-w-0 px-1"
        >
          {o.icon}
          <span className="truncate">{o.label}</span>
        </button>
      ))}
    </div>
  );
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return <button type="button" role="switch" aria-checked={checked} aria-label={label} className="switch-glow" onClick={() => onChange(!checked)} />;
}

/** Label + hint on the left, control on the right. */
export function SettingRow({ title, hint, children }: { title: ReactNode; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="setting-row">
      <div className="text min-w-0">
        <div className="text-[13px]">{title}</div>
        {hint && <small>{hint}</small>}
      </div>
      {children}
    </div>
  );
}

/** Slider with a mono readout; the native range input keeps it accessible. */
export function Slider({
  value,
  min,
  max,
  step,
  onChange,
  format,
  label,
}: {
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (v: number) => void;
  format: (v: number) => string;
  label: string;
}) {
  const pct = ((value - min) / (max - min)) * 100;
  return (
    <div className="slider">
      <div className="rail" style={{ ["--v" as string]: `${pct}%` }}>
        <div className="fill" />
        <div className="knob" />
        <input
          type="range"
          aria-label={label}
          min={min}
          max={max}
          step={step}
          value={value}
          onChange={(e) => onChange(Number(e.target.value))}
          className="absolute inset-[-8px_-9px] h-[22px] w-[calc(100%+18px)] cursor-pointer opacity-0"
        />
      </div>
      <output>{format(value)}</output>
    </div>
  );
}

/** Inspector card: eyebrow title + content. */
export function Card({ title, icon, children, className, action }: { title: string; icon?: ReactNode; children: ReactNode; className?: string; action?: ReactNode }) {
  return (
    <section className={cn("glass-card animate-rise grid gap-3 p-3.5", className)}>
      <div className="flex min-w-0 items-center gap-2">
        <h3 className="eyebrow flex shrink-0 items-center gap-1.5 [&_svg]:size-3.5">
          {icon}
          {title}
        </h3>
        {action && <div className="ml-auto flex min-w-0 justify-end">{action}</div>}
      </div>
      {children}
    </section>
  );
}

type Look = "system" | "light" | "dark";

const LOOKS: { value: Look; label: string; bar: string; tab: string; body: string }[] = [
  { value: "light", label: "Light", bar: "oklch(.95 .009 265)", tab: "oklch(.99 0 0)", body: "oklch(.972 .007 265)" },
  { value: "dark", label: "Dark", bar: "oklch(.135 .017 268)", tab: "oklch(.2 .02 268)", body: "oklch(.16 .018 268)" },
];

function MiniWindow({ look }: { look: (typeof LOOKS)[number] }) {
  return (
    <span className="mini-win" style={{ background: look.body }}>
      <span style={{ background: look.bar }} />
      <span style={{ background: look.tab, width: "46%", borderTopRightRadius: 4 }} />
      <span className="relative">
        <span className="absolute top-1.5 left-2 h-[22px] w-[16px] rounded-[2px] bg-white/90 shadow-[0_0_0_1px_rgb(0_0_0/0.15)]" />
        <span className="absolute top-1.5 left-[30px] h-[22px] w-[16px] rounded-[2px] bg-white/90 shadow-[0_0_0_1px_rgb(0_0_0/0.15)]" />
        <span className="absolute right-2 bottom-1.5 h-1.5 w-7 rounded-full" style={{ background: "var(--signal)" }} />
      </span>
    </span>
  );
}

/** Theme picker: each choice shows a tiny window in its own colours (Auto shows both halves). */
export function LookPicker({ value, onChange }: { value: Look; onChange: (v: Look) => void }) {
  return (
    <div className="grid grid-cols-3 gap-2" role="group" aria-label="Theme">
      <button type="button" className="look-pick" aria-pressed={value === "system"} onClick={() => onChange("system")}>
        <span className="relative block overflow-hidden rounded-[var(--r-control)]">
          <MiniWindow look={LOOKS[0]} />
          <span className="absolute inset-y-0 right-0 w-1/2 overflow-hidden">
            <span className="absolute inset-y-0 right-0 w-[200%]">
              <MiniWindow look={LOOKS[1]} />
            </span>
          </span>
        </span>
        Auto
      </button>
      {LOOKS.map((l) => (
        <button key={l.value} type="button" className="look-pick" aria-pressed={value === l.value} onClick={() => onChange(l.value)}>
          <MiniWindow look={l} />
          {l.label}
        </button>
      ))}
    </div>
  );
}
