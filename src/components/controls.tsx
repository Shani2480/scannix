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
export function Card({ title, icon, children, className }: { title: string; icon?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={cn("glass-card animate-rise grid gap-3 p-3.5", className)}>
      <h3 className="eyebrow flex items-center gap-1.5 [&_svg]:size-3.5">
        {icon}
        {title}
      </h3>
      {children}
    </section>
  );
}
