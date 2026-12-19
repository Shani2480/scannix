import { useEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "@/lib/utils";

const ITEMS = '[role^="menuitem"]:not(:disabled), [data-menu-focus]:not(:disabled)';

/**
 * Trigger + frosted card. Closes on outside click and Escape (focus goes back to the trigger).
 * As a menu, arrow keys, Home and End move between items and the first item gets focus.
 */
export function Popover({
  trigger,
  children,
  align = "left",
  className,
  label,
  role = "menu",
}: {
  trigger: (open: boolean) => ReactNode;
  children: (close: () => void) => ReactNode;
  align?: "left" | "right";
  className?: string;
  label: string;
  role?: "menu" | "dialog";
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLDivElement>(null);

  const close = (refocus = false) => {
    setOpen(false);
    if (refocus) ref.current?.querySelector<HTMLElement>("[aria-haspopup]")?.focus();
  };

  useEffect(() => {
    if (!open) return;
    if (role === "menu") {
      const first = card.current?.querySelector<HTMLElement>('[aria-checked="true"]') ?? card.current?.querySelector<HTMLElement>(ITEMS);
      first?.focus();
    }
    const onDown = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        close(true);
        return;
      }
      if (role !== "menu" || !card.current?.contains(document.activeElement)) return;
      if ((document.activeElement as HTMLElement).tagName === "INPUT" && e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      const items = [...card.current.querySelectorAll<HTMLElement>(ITEMS)];
      const i = items.indexOf(document.activeElement as HTMLElement);
      const go = (n: number) => {
        e.preventDefault();
        items[(n + items.length) % items.length]?.focus();
      };
      if (e.key === "ArrowDown") go(i + 1);
      else if (e.key === "ArrowUp") go(i < 0 ? items.length - 1 : i - 1);
      else if (e.key === "Home") go(0);
      else if (e.key === "End") go(items.length - 1);
    };
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open, role]);

  return (
    <div ref={ref} className="relative">
      {/* The trigger button carries aria-haspopup / aria-expanded itself. */}
      <div onClick={() => setOpen((o) => !o)} title={label}>
        {trigger(open)}
      </div>
      {open && (
        <div
          ref={card}
          role={role}
          aria-label={label}
          className={cn("menu frost-float absolute top-[calc(100%+6px)] z-40", align === "right" ? "right-0 origin-top-right" : "left-0 origin-top-left", className)}
        >
          {children(() => close(true))}
        </div>
      )}
    </div>
  );
}
