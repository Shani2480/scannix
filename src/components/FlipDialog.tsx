import { useEffect, useRef, useState } from "react";
import { ArrowRight } from "lucide-react";
import { plural } from "@/lib/utils";
import { useApp } from "@/store";
import { SettingRow, Switch } from "./controls";

/** The stack turning over: front sheet (with text) rotates to show its back. */
function FlipIllustration() {
  return (
    <svg viewBox="0 0 260 120" className="w-full" aria-hidden>
      <defs>
        <marker id="flip-arrow" viewBox="0 0 10 10" refX="6" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
          <path d="M0 0 L10 5 L0 10 z" fill="var(--signal)" />
        </marker>
      </defs>
      {/* Pass 1: fronts up */}
      <g transform="translate(22 18)">
        <rect x="6" y="6" width="58" height="80" rx="5" fill="var(--card)" stroke="var(--hairline)" />
        <rect x="0" y="0" width="58" height="80" rx="5" fill="var(--card)" stroke="var(--hairline)" />
        <g fill="currentColor" opacity="0.4">
          <rect x="9" y="12" width="30" height="4" rx="2" />
          <rect x="9" y="22" width="40" height="3" rx="1.5" />
          <rect x="9" y="29" width="36" height="3" rx="1.5" />
          <rect x="9" y="36" width="40" height="3" rx="1.5" />
        </g>
        <text x="29" y="72" textAnchor="middle" fontSize="13" fontWeight="600" fill="currentColor" fontFamily="var(--font-mono)">1</text>
      </g>
      <path d="M100 58 C 118 28, 142 28, 160 58" fill="none" stroke="var(--signal)" strokeWidth="2.5" strokeDasharray="5 4" markerEnd="url(#flip-arrow)" className="animate-flow" />
      {/* Pass 2: backs up, last sheet on top */}
      <g transform="translate(176 18)">
        <rect x="6" y="6" width="58" height="80" rx="5" fill="var(--card)" stroke="var(--hairline)" />
        <rect x="0" y="0" width="58" height="80" rx="5" fill="color-mix(in oklch, var(--detect) 18%, var(--card))" stroke="var(--hairline)" />
        <text x="29" y="72" textAnchor="middle" fontSize="13" fontWeight="600" fill="currentColor" fontFamily="var(--font-mono)">2</text>
      </g>
    </svg>
  );
}

export function FlipDialog() {
  const { awaitingFlip, prefs, setPref, continueDuplex, discardDuplex } = useApp();
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const card = useRef<HTMLDivElement>(null);

  useEffect(() => setConfirmDiscard(false), [awaitingFlip]);

  // Keep keyboard focus inside the dialog while it is open.
  useEffect(() => {
    if (awaitingFlip === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || !card.current) return;
      const items = [...card.current.querySelectorAll<HTMLElement>("button:not(:disabled)")];
      const [first, last] = [items[0], items.at(-1)];
      if (e.shiftKey && document.activeElement === first) (e.preventDefault(), last?.focus());
      else if (!e.shiftKey && document.activeElement === last) (e.preventDefault(), first?.focus());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [awaitingFlip]);

  if (awaitingFlip === null) return null;
  return (
    <div className="dialog-backdrop animate-fade fixed inset-0 z-50 grid place-items-center p-6" role="dialog" aria-modal aria-labelledby="flip-title">
      <div ref={card} className="frost-float dialog-card animate-dialog grid w-full max-w-[440px] gap-4 p-5 text-foreground">
        <div className="grid gap-1">
          <span className="eyebrow">Two-sided scan · fronts done</span>
          <h2 id="flip-title" className="font-heading text-[22px] leading-tight font-semibold">
            Turn the stack over
          </h2>
          <p className="text-[13px] text-muted-foreground">
            {plural(awaitingFlip, "front")} scanned. Take the pages out, turn the whole stack over without reordering it, and put it back in the feeder.
          </p>
        </div>
        <div className="rounded-[10px] bg-foreground/[.03] px-3 py-2 text-muted-foreground">
          <FlipIllustration />
        </div>
        <div className="grid gap-3">
          <SettingRow title="Backs come in last page first" hint="Usual when the stack is turned over. Scannix reverses them.">
            <Switch label="Backs come in last page first" checked={prefs.reverseEven} onChange={(v) => setPref("reverseEven", v)} />
          </SettingRow>
          <SettingRow title="Backs come out upside down" hint="Turned over the short edge. Scannix rotates them.">
            <Switch label="Backs come out upside down" checked={prefs.rotateEven180} onChange={(v) => setPref("rotateEven180", v)} />
          </SettingRow>
        </div>
        <div className="flex items-center gap-2 pt-1">
          <button
            type="button"
            onClick={() => (confirmDiscard ? void discardDuplex() : setConfirmDiscard(true))}
            onBlur={() => setConfirmDiscard(false)}
            className={
              confirmDiscard
                ? "h-9 rounded-lg bg-destructive/12 px-3 text-[13px] font-medium text-destructive"
                : "h-9 rounded-lg px-3 text-[13px] text-muted-foreground transition-colors hover:bg-destructive/10 hover:text-destructive"
            }
          >
            {confirmDiscard ? `Discard ${plural(awaitingFlip, "front")}?` : "Discard fronts"}
          </button>
          <button
            type="button"
            autoFocus
            onClick={() => void continueDuplex()}
            className="cta-glow ml-auto flex h-10 items-center gap-2 rounded-lg bg-primary px-5 text-sm font-medium text-primary-foreground hover:brightness-110"
          >
            Scan the backs <ArrowRight className="size-4" />
          </button>
        </div>
      </div>
    </div>
  );
}
