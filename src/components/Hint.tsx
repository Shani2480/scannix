import { useCallback, useEffect, useLayoutEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Sparkles, X } from "lucide-react";
import { HINTS, pickHint, useHintAnchors, type HintId } from "@/lib/hints";
import { cn } from "@/lib/utils";
import { useApp } from "@/store";

type Side = "top" | "bottom" | "left" | "right";

/** Wait this long after a hint becomes due, so it never flashes up mid-action. */
const DELAY_MS = 1400;

function useActiveHint(): HintId | null {
  const mounted = useHintAnchors((s) => s.mounted);
  const blocked = useApp(
    (s) =>
      !s.settings.hintsEnabled ||
      s.setupOpen ||
      !!s.settingsSection ||
      s.addScannerOpen ||
      s.awaitingFlip !== null ||
      !!s.whatsNewSince ||
      !!s.progress ||
      !!s.failure ||
      !s.version,
  );
  const dismissed = useApp((s) => s.settings.dismissedHints);
  const due = blocked ? null : pickHint(mounted, dismissed);
  const [shown, setShown] = useState<HintId | null>(null);
  useEffect(() => {
    if (!due) return setShown(null);
    const t = window.setTimeout(() => setShown(due), DELAY_MS);
    return () => window.clearTimeout(t);
  }, [due]);
  return shown === due ? shown : null;
}

/**
 * Attach a feature hint to an element: `const hint = useHint("undo", "bottom")`, put `hint.ref`
 * on the element and render `hint.bubble` anywhere. `when` false keeps the hint back (e.g.
 * until there are pages to drag).
 */
export function useHint(id: HintId, side: Side = "bottom", when = true): { ref: (el: HTMLElement | null) => void; bubble: ReactNode } {
  const [el, setEl] = useState<HTMLElement | null>(null);
  const add = useHintAnchors((s) => s.add);
  const remove = useHintAnchors((s) => s.remove);
  useEffect(() => {
    if (!el || !when) return;
    add(id);
    return () => remove(id);
  }, [el, when, id, add, remove]);
  const active = useActiveHint() === id;
  const ref = useCallback((node: HTMLElement | null) => setEl(node), []);
  return { ref, bubble: active && el ? <Bubble id={id} anchor={el} side={side} /> : null };
}

function Bubble({ id, anchor, side }: { id: HintId; anchor: HTMLElement; side: Side }) {
  const dismissHint = useApp((s) => s.dismissHint);
  const [rect, setRect] = useState<DOMRect | null>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && dismissHint(id);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [dismissHint, id]);
  useLayoutEffect(() => {
    const update = () => setRect(anchor.getBoundingClientRect());
    update();
    const ro = new ResizeObserver(update);
    ro.observe(anchor);
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  }, [anchor]);
  if (!rect || rect.width === 0) return null;
  const text = HINTS.find((h) => h.id === id)!.text;
  const W = 248;
  const gap = 12;
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const cx = Math.min(vw - W / 2 - 8, Math.max(W / 2 + 8, rect.left + rect.width / 2));
  const cy = Math.min(vh - 60, Math.max(60, rect.top + rect.height / 2));
  const pos: React.CSSProperties =
    side === "bottom"
      ? { top: rect.bottom + gap, left: cx - W / 2 }
      : side === "top"
        ? { bottom: vh - rect.top + gap, left: cx - W / 2 }
        : side === "left"
          ? { top: cy, right: vw - rect.left + gap, transform: "translateY(-50%)" }
          : { top: cy, left: rect.right + gap, transform: "translateY(-50%)" };
  // The arrow points at the anchor's centre even when the bubble was nudged to stay on screen.
  const arrowX = rect.left + rect.width / 2 - (cx - W / 2);
  const arrow: React.CSSProperties =
    side === "bottom"
      ? { top: -5, left: Math.min(W - 18, Math.max(12, arrowX - 5)) }
      : side === "top"
        ? { bottom: -5, left: Math.min(W - 18, Math.max(12, arrowX - 5)) }
        : side === "left"
          ? { right: -5, top: "calc(50% - 5px)" }
          : { left: -5, top: "calc(50% - 5px)" };
  return createPortal(
    <div role="status" className="pointer-events-none fixed z-[60]" style={{ ...pos, width: W }}>
      <button
        type="button"
        aria-label={`New: ${text} Dismiss this tip.`}
        onClick={() => dismissHint(id)}
        className={cn(
          "hint-bubble animate-rise pointer-events-auto relative flex w-full items-start gap-2 rounded-[10px] bg-signal px-3 py-2.5 text-left text-[12.5px] leading-snug text-primary-foreground",
          "shadow-[0_10px_30px_-10px_var(--signal),0_2px_6px_rgb(0_0_0/0.2)] transition-[filter] hover:brightness-105",
        )}
        title="Got it: don't show this again"
      >
        <span className="absolute size-2.5 rotate-45 rounded-[2px] bg-signal" style={arrow} aria-hidden />
        <Sparkles className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        <span className="min-w-0 flex-1">
          <b className="font-semibold">New: </b>
          {text}
        </span>
        <X className="mt-0.5 size-3.5 shrink-0 opacity-70" aria-hidden />
      </button>
    </div>,
    document.body,
  );
}
