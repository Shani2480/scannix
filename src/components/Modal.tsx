import { useEffect, useRef, type ReactNode } from "react";
import { cn } from "@/lib/utils";

const FOCUSABLE = 'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea, [href], [tabindex]:not([tabindex="-1"])';

/**
 * A modal card on a dimmed backdrop. Keeps Tab inside, closes on Escape (when `onClose` is
 * given) and gives focus back to whatever had it before.
 */
export function Modal({
  open,
  onClose,
  labelledBy,
  className,
  children,
}: {
  open: boolean;
  onClose?: () => void;
  labelledBy: string;
  className?: string;
  children: ReactNode;
}) {
  const card = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    if (!open) return;
    opener.current = document.activeElement as HTMLElement | null;
    const first = card.current?.querySelector<HTMLElement>("[data-autofocus]") ?? card.current?.querySelector<HTMLElement>(FOCUSABLE);
    first?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (!card.current) return;
      // Another dialog on top (e.g. Add scanner from the setup) handles its own keys.
      const top = [...document.querySelectorAll('[aria-modal="true"]')].at(-1);
      if (top && top !== card.current) return;
      if (e.key === "Escape" && closeRef.current) {
        e.preventDefault();
        e.stopPropagation();
        closeRef.current();
      } else if (e.key === "Tab") {
        const items = [...card.current.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((x) => x.offsetParent !== null);
        const [a, z] = [items[0], items.at(-1)];
        if (!card.current.contains(document.activeElement)) (e.preventDefault(), a?.focus());
        else if (e.shiftKey && document.activeElement === a) (e.preventDefault(), z?.focus());
        else if (!e.shiftKey && document.activeElement === z) (e.preventDefault(), a?.focus());
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      opener.current?.focus?.();
    };
  }, [open]);

  if (!open) return null;
  return (
    <div className="dialog-backdrop animate-fade fixed inset-0 z-50 grid place-items-center p-6" onMouseDown={(e) => e.target === e.currentTarget && onClose?.()}>
      <div ref={card} role="dialog" aria-modal="true" aria-labelledby={labelledBy} className={cn("frost-float dialog-card animate-dialog text-foreground", className)}>
        {children}
      </div>
    </div>
  );
}
