import { useEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "@/lib/utils";

/** Trigger + frosted menu card; closes on outside click and Escape. */
export function Popover({
  trigger,
  children,
  align = "left",
  className,
  label,
}: {
  trigger: (open: boolean) => ReactNode;
  children: (close: () => void) => ReactNode;
  align?: "left" | "right";
  className?: string;
  label: string;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);
  return (
    <div ref={ref} className="relative">
      {/* The trigger button carries aria-haspopup / aria-expanded itself. */}
      <div onClick={() => setOpen((o) => !o)} title={label}>
        {trigger(open)}
      </div>
      {open && (
        <div
          role="menu"
          className={cn("menu frost-float absolute top-[calc(100%+6px)] z-40", align === "right" ? "right-0" : "left-0 origin-top-left", className)}
        >
          {children(() => setOpen(false))}
        </div>
      )}
    </div>
  );
}
