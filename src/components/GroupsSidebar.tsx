import { createContext, useContext, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ChevronRight, CopyX, FileStack, Merge, Plus, RotateCcw, SquareDashed, Trash2, X } from "lucide-react";
import { commands, type DocumentGroup, type PageDocument } from "@/lib/bindings";
import { cn, pageUrl } from "@/lib/utils";
import { editsKey } from "@/lib/edits";
import { useApp } from "@/store";
import { useHint } from "./Hint";

/** Where a dragged page would land: `index` in the group as it is now (before the page leaves). */
interface Drop {
  group: string;
  index: number;
}

interface DragApi {
  dragging: string | null;
  drop: Drop | null;
  begin: (e: React.PointerEvent, page: PageDocument) => void;
  /** A drag just ended on this element: swallow the click that follows. */
  swallowClick: () => boolean;
}

const DragContext = createContext<DragApi | null>(null);

/** Pointer-driven page dragging (the webview's native drag and drop is unreliable). */
function useDragPages(list: React.RefObject<HTMLDivElement | null>) {
  const movePage = useApp((s) => s.movePage);
  const [drag, setDrag] = useState<{ id: string; x: number; y: number; src: string } | null>(null);
  const [drop, setDrop] = useState<Drop | null>(null);
  const swallowUntil = useRef(0);

  const hitTest = (x: number, y: number): Drop | null => {
    const el = document.elementFromPoint(x, y);
    const thumb = el?.closest<HTMLElement>("[data-thumb]");
    if (thumb) {
      const r = thumb.getBoundingClientRect();
      const index = Number(thumb.dataset.index) + (x > r.left + r.width / 2 ? 1 : 0);
      return { group: thumb.dataset.group!, index };
    }
    const card = el?.closest<HTMLElement>("[data-group-drop]");
    if (card) return { group: card.dataset.groupDrop!, index: Number(card.dataset.count) };
    return null;
  };

  const begin = (e: React.PointerEvent, page: PageDocument) => {
    if (e.button !== 0 || useApp.getState().progress) return;
    const start = { x: e.clientX, y: e.clientY };
    const src = pageUrl(page.id, "thumb", editsKey(page.edits));
    let dragging = false;
    let target: Drop | null = null;
    const move = (ev: PointerEvent) => {
      if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 5) return;
      dragging = true;
      target = hitTest(ev.clientX, ev.clientY);
      setDrag({ id: page.id, x: ev.clientX, y: ev.clientY, src });
      setDrop(target);
      // Scroll the list when dragging near its top or bottom edge.
      const r = list.current?.getBoundingClientRect();
      if (r && ev.clientY < r.top + 36) list.current!.scrollBy(0, -14);
      else if (r && ev.clientY > r.bottom - 36) list.current!.scrollBy(0, 14);
    };
    const end = (commit: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", key, true);
      if (dragging) {
        swallowUntil.current = Date.now() + 80;
        if (commit && target) void movePage(page.id, target.group, target.index);
      }
      setDrag(null);
      setDrop(null);
    };
    const up = () => end(true);
    const key = (ev: KeyboardEvent) => {
      if (ev.key === "Escape" && dragging) {
        ev.stopPropagation();
        end(false);
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("keydown", key, true);
  };

  const api: DragApi = { dragging: drag?.id ?? null, drop, begin, swallowClick: () => Date.now() < swallowUntil.current };
  const ghost =
    drag &&
    createPortal(
      <div className="pointer-events-none fixed z-[70]" style={{ left: drag.x - 26, top: drag.y - 34 }}>
        <img src={drag.src} alt="" className="w-[52px] -rotate-6 rounded-[6px] shadow-[0_12px_28px_-8px_rgb(0_0_0/0.5),0_0_0_2px_var(--signal)]" />
      </div>,
      document.body,
    );
  return { api, ghost };
}

function Thumb({ page, group, index, selected, onClick }: { page: PageDocument; group: string; index: number; selected: boolean; onClick: () => void }) {
  const deletePage = useApp((s) => s.deletePage);
  const scanning = useApp((s) => !!s.progress);
  const drag = useContext(DragContext)!;
  const portrait = page.edits.quarterTurns % 2 === 0 ? page.heightPx >= page.widthPx : page.widthPx >= page.heightPx;
  const dropBefore = drag.drop?.group === group && drag.drop.index === index;
  const dropAfter = drag.drop?.group === group && drag.drop.index === index + 1;
  return (
    <div className="group/item relative" data-thumb data-group={group} data-index={index}>
      {(dropBefore || dropAfter) && (
        <span className={cn("absolute top-0 bottom-0 z-10 w-[3px] rounded-full bg-signal shadow-[0_0_8px_var(--signal)]", dropBefore ? "-left-[5px]" : "-right-[5px]")} aria-hidden />
      )}
      <button
        type="button"
        onClick={() => !drag.swallowClick() && onClick()}
        onPointerDown={(e) => drag.begin(e, page)}
        title={`Page ${index + 1}${page.side === "back" ? " (back)" : ""} · drag to move`}
        aria-current={selected ? "true" : undefined}
        className={cn(
          "group/thumb relative block w-full overflow-hidden rounded-[7px] bg-[var(--viewport)] outline-offset-2 transition-[box-shadow,transform,opacity] duration-150",
          "shadow-[0_0_0_1px_var(--hairline)] hover:-translate-y-px",
          selected && "shadow-[0_0_0_2px_var(--signal),0_6px_16px_-8px_var(--signal)]",
          drag.dragging === page.id && "opacity-35",
          portrait ? "aspect-[210/297]" : "aspect-[297/210]",
        )}
      >
        <img src={pageUrl(page.id, "thumb", editsKey(page.edits))} alt={`Page ${index + 1}`} draggable={false} className="animate-blip size-full object-contain" loading="lazy" />
        <span className="absolute bottom-1 left-1 rounded-[4px] bg-black/55 px-1 font-mono text-[10px] leading-4 text-white tabular-nums">{index + 1}</span>
      </button>
      {!scanning && (
        <button
          type="button"
          aria-label={`Delete page ${index + 1}`}
          title="Delete page (Delete)"
          onClick={() => void deletePage(page.id)}
          className="absolute top-1 right-1 grid size-5 place-items-center rounded-[5px] bg-black/60 text-white opacity-0 transition-opacity group-hover/item:opacity-100 focus-visible:opacity-100 hover:bg-red-600"
        >
          <X className="size-3" />
        </button>
      )}
    </div>
  );
}

function GroupCard({
  group,
  prev,
  active,
  pages,
  hintRef,
}: {
  group: DocumentGroup;
  prev: DocumentGroup | null;
  active: boolean;
  pages: PageDocument[];
  hintRef?: (el: HTMLElement | null) => void;
}) {
  const { selectedPage, selectPage, edit, deleteGroup, mergeGroup } = useApp();
  const scanning = useApp((s) => !!s.progress);
  const drag = useContext(DragContext)!;
  const [open, setOpen] = useState(true);
  const [renaming, setRenaming] = useState(false);
  const isDropEnd = drag.drop?.group === group.id && drag.drop.index === pages.length && (!pages.length || !open);

  const commit = (name: string) => {
    setRenaming(false);
    if (name.trim() && name.trim() !== group.name) void edit(() => commands.renameGroup(group.id, name));
  };

  return (
    <section
      data-group-drop={group.id}
      data-count={pages.length}
      className={cn(
        "group/card glass-card animate-rise relative overflow-hidden transition-[border-color,box-shadow,background-color] duration-150",
        active && "border-[color-mix(in_oklch,var(--signal)_45%,transparent)]",
        isDropEnd && "border-signal bg-signal-soft",
      )}
    >
      {active && <span className="absolute top-3 bottom-3 left-0 w-[3px] rounded-r-full bg-signal" aria-hidden />}
      <header className="flex h-10 items-center gap-1 pr-2 pl-2" onClick={() => !active && void edit(() => commands.setActiveGroup(group.id))}>
        <button
          type="button"
          className="icon-btn size-6"
          aria-label={open ? `Collapse ${group.name}` : `Expand ${group.name}`}
          aria-expanded={open}
          onClick={(e) => {
            e.stopPropagation();
            setOpen((o) => !o);
          }}
        >
          <ChevronRight className={cn("size-3.5 transition-transform duration-200", open && "rotate-90")} />
        </button>
        {renaming ? (
          <input
            autoFocus
            defaultValue={group.name}
            aria-label="Group name"
            className="field h-7 min-w-0 flex-1 px-1.5"
            onClick={(e) => e.stopPropagation()}
            onBlur={(e) => commit(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") commit(e.currentTarget.value);
              if (e.key === "Escape") setRenaming(false);
            }}
          />
        ) : (
          <button
            type="button"
            className={cn("min-w-0 flex-1 truncate rounded-[5px] text-left text-[13px]", active ? "font-medium" : "text-muted-foreground")}
            aria-label={`${group.name}${active ? ", new scans land here" : ", make active"}. F2 to rename`}
            onDoubleClick={(e) => {
              e.stopPropagation();
              setRenaming(true);
            }}
            onKeyDown={(e) => {
              if (e.key === "F2") {
                e.preventDefault();
                setRenaming(true);
              }
            }}
            title="Double-click or F2 to rename"
          >
            {group.name}
          </button>
        )}
        {prev && !scanning && (
          <button
            type="button"
            aria-label={`Merge ${group.name} into ${prev.name}`}
            title={`Merge into ${prev.name}`}
            onClick={(e) => {
              e.stopPropagation();
              void mergeGroup(group.id);
            }}
            className="icon-btn size-6 opacity-0 group-hover/card:opacity-100 focus-visible:opacity-100"
          >
            <Merge className="size-3.5" />
          </button>
        )}
        {!scanning && (
          <button
            type="button"
            aria-label={`Delete ${group.name}`}
            title="Delete group (can be undone)"
            onClick={(e) => {
              e.stopPropagation();
              void deleteGroup(group.id);
            }}
            className="icon-btn size-6 opacity-0 group-hover/card:opacity-100 focus-visible:opacity-100 hover:!text-destructive"
          >
            <Trash2 className="size-3.5" />
          </button>
        )}
        <span className={cn("rounded-full px-2 py-px font-mono text-[11px] tabular-nums", active ? "bg-signal-soft text-foreground" : "bg-foreground/[.06] text-muted-foreground")}>
          {pages.length}
        </span>
      </header>
      {open && (
        <div className="px-2.5 pb-2.5">
          {pages.length ? (
            <div ref={hintRef} className="grid grid-cols-2 gap-2">
              {pages.map((p, i) => (
                <Thumb key={p.id} page={p} group={group.id} index={i} selected={p.id === selectedPage} onClick={() => selectPage(p.id)} />
              ))}
            </div>
          ) : (
            <div className="grid place-items-center gap-1 rounded-[8px] border border-dashed border-[var(--hairline)] py-4 text-center text-[11.5px] text-muted-foreground">
              <FileStack className="size-4 opacity-60" />
              {drag.dragging ? "Drop here" : active ? "New scans land here" : "Empty"}
            </div>
          )}
        </div>
      )}
    </section>
  );
}

/** A bin of pages set aside while scanning (blanks, possible duplicates): restorable. */
function SetAside({
  pages,
  title,
  note,
  icon,
  alt,
  hintRef,
  caption,
  clear,
}: {
  pages: PageDocument[];
  title: string;
  note: string;
  icon: React.ReactNode;
  alt: (p: PageDocument) => string;
  hintRef?: (el: HTMLElement | null) => void;
  /** A line under each thumbnail, e.g. "Same as page 3". */
  caption?: (p: PageDocument) => string | null;
  /** Thumbnails at full strength (duplicates must be readable to compare). */
  clear?: boolean;
}) {
  const edit = useApp((s) => s.edit);
  const [open, setOpen] = useState(false);
  if (!pages.length) return null;
  return (
    <section ref={hintRef} className="glass-card animate-rise overflow-hidden border-dashed">
      <button type="button" aria-expanded={open} className="flex h-10 w-full items-center gap-2 px-3 text-left" onClick={() => setOpen((o) => !o)}>
        {icon}
        <span className="flex-1 text-[13px] text-muted-foreground">{title}</span>
        <span className="rounded-full bg-amber-500/15 px-2 py-px font-mono text-[11px] text-amber-700 tabular-nums dark:text-amber-300">{pages.length}</span>
        <ChevronRight className={cn("size-3.5 text-muted-foreground transition-transform duration-200", open && "rotate-90")} />
      </button>
      {open && (
        <div className="grid gap-2 px-2.5 pb-2.5">
          <p className="text-[11px] leading-snug text-muted-foreground">{note}</p>
          <div className="grid grid-cols-2 gap-2">
            {pages.map((p) => (
              <div key={p.id} className="group/blank relative aspect-[210/297] overflow-hidden rounded-[7px] bg-[var(--viewport)] shadow-[0_0_0_1px_var(--hairline)]">
                <img src={pageUrl(p.id, "thumb", editsKey(p.edits))} alt={alt(p)} className={cn("size-full object-contain", !clear && "opacity-80")} draggable={false} />
                <button
                  type="button"
                  onClick={() => void edit(() => commands.restoreBlank(p.id))}
                  className="absolute inset-x-1 bottom-1 flex h-6 items-center justify-center gap-1 rounded-[5px] bg-black/60 text-[11px] text-white transition-colors hover:bg-black/80"
                >
                  <RotateCcw className="size-3" /> Put back
                </button>
                {caption?.(p) && <span className="absolute inset-x-1 top-1 truncate rounded-[5px] bg-black/60 px-1.5 py-0.5 text-center text-[10.5px] text-white">{caption(p)}</span>}
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}

export function GroupsSidebar() {
  const { session, edit } = useApp();
  const list = useRef<HTMLDivElement>(null);
  const { api, ghost } = useDragPages(list);
  const kept = session?.groups.reduce((n, g) => n + g.pages.length, 0) ?? 0;
  const hint = useHint("drag-pages", "right", kept >= 2);
  const dupHint = useHint("duplicates", "right", !!session?.skippedDuplicates?.length);
  if (!session) return <aside className="w-[230px] shrink-0" />;
  const byId = new Map(session.pages.map((p) => [p.id, p]));
  const pagesOf = (ids: string[]) => ids.map((id) => byId.get(id)).filter((p): p is PageDocument => !!p);
  const firstWithPages = session.groups.find((g) => g.pages.length)?.id;
  /** "3" for the third page of its document, as the thumbnails number them. */
  const pageNumber = (id: string) => {
    for (const g of session.groups) {
      const i = g.pages.indexOf(id);
      if (i >= 0) return session.groups.length > 1 ? `${i + 1} of ${g.name}` : `${i + 1}`;
    }
    return "?";
  };
  return (
    <DragContext.Provider value={api}>
      <aside className="flex w-[230px] shrink-0 flex-col gap-2">
        <div className="flex items-center px-1 pt-1">
          <h2 className="eyebrow">Documents</h2>
        </div>
        <div ref={list} className={cn("-mr-1 flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-1 pb-1", api.dragging && "cursor-grabbing select-none")}>
          {session.groups.map((g, i) => (
            <GroupCard
              key={g.id}
              group={g}
              prev={session.groups[i - 1] ?? null}
              active={g.id === session.activeGroup}
              pages={pagesOf(g.pages)}
              hintRef={g.id === firstWithPages ? hint.ref : undefined}
            />
          ))}
          <SetAside
            pages={pagesOf(session.skippedBlanks)}
            title="Skipped blanks"
            note="Set aside as blank. Put one back if it isn't."
            icon={<SquareDashed className="size-4 text-muted-foreground" />}
            alt={(p) => `Blank ${p.side === "back" ? "back" : "front"} side`}
          />
          <SetAside
            pages={pagesOf(session.skippedDuplicates ?? [])}
            title="Possible duplicates"
            note="These look exactly like an earlier page of the same scan, as if a sheet went through twice. Put one back if it's a real page."
            caption={(p) => (p.duplicateOf ? `Same as page ${pageNumber(p.duplicateOf)}` : null)}
            clear
            icon={<CopyX className="size-4 text-muted-foreground" />}
            alt={(p) => `Possible duplicate${p.duplicateOf ? ` of page ${pageNumber(p.duplicateOf)}` : ""}`}
            hintRef={dupHint.ref}
          />
        </div>
        <button
          type="button"
          onClick={() => void edit(() => commands.createGroup(null))}
          className="glass-card flex h-10 shrink-0 items-center justify-center gap-2 text-[13px] transition-colors hover:border-[color-mix(in_oklch,var(--signal)_45%,transparent)] hover:bg-signal-soft"
          title="New group (Ctrl G)"
        >
          <Plus className="size-4 text-signal" /> New group
        </button>
      </aside>
      {hint.bubble}
      {dupHint.bubble}
      {ghost}
    </DragContext.Provider>
  );
}
